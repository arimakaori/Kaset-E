//! Audio engine murni (v1.3.0 Batch 2): normalisasi volume, EQ grafis 10-band,
//! soft-limiter, preset, dan persistensi preferensinya.
//!
//! Tidak ada dependensi UI/perangkat audio. Desktop memakai [`Prosesor`]
//! langsung; Android punya port Kotlin 1:1 (`audio/KasetDsp.kt`) karena
//! pemrosesan sampel tidak boleh menyeberang FFI per buffer. **Ubah rumus di
//! sini dan di Kotlin sekaligus**: vektor uji bersama ada di
//! [`tests::vektor_paritas`].
//!
//! Rantai: `normalisasi + auto-preamp` → `10 biquad` → `soft-limiter`.
//! Saat tidak ada yang perlu diubah, sampel dikembalikan apa adanya
//! (*bit-clean*).

use crate::audio_transisi::{jepit_crossfade, ModeTransisi, CROSSFADE_AWAL_DTK};
use crate::db::{get_setting, set_setting, Db};
use crate::error::AppResult;

/// Jumlah band EQ.
pub const BAND: usize = 10;
/// Frekuensi tengah ISO (Hz). Band pertama low-shelf, terakhir high-shelf.
pub const FREKUENSI: [f32; BAND] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];
/// Label frekuensi siap tampil.
pub const LABEL_FREKUENSI: [&str; BAND] = [
    "32", "64", "125", "250", "500", "1K", "2K", "4K", "8K", "16K",
];
/// Batas gain per band (dB), simetris.
pub const GAIN_MAKS_DB: f32 = 12.0;

/// Target loudness. `loudnessDb` InnerTube sudah relatif terhadap angka ini.
pub const TARGET_LUFS: f32 = -14.0;
/// Batas redaman normalisasi.
pub const NORMALISASI_MIN_DB: f32 = -12.0;
/// Batas penguatan normalisasi (lagu pelan).
pub const NORMALISASI_MAKS_DB: f32 = 6.0;

/// Q band peaking (lebar ±1 oktaf).
const Q_PEAK: f64 = 1.41;
/// Ambang soft-limiter (≈ -1 dBFS).
const AMBANG_LIMITER: f32 = 0.89;
/// Koefisien band dihitung ulang tiap sekian frame selama ramp.
const BLOK_RAMP: u32 = 32;
/// Konstanta waktu ramp gain/band (detik).
const TAU_RAMP: f32 = 0.015;

/// Gain normalisasi (dB) dari `loudnessDb` InnerTube. Data kosong/rusak = 0 dB.
pub fn gain_normalisasi_db(loudness_db: Option<f32>) -> f32 {
    match loudness_db {
        Some(l) if l.is_finite() => (-l).clamp(NORMALISASI_MIN_DB, NORMALISASI_MAKS_DB),
        _ => 0.0,
    }
}

/// Satu preset EQ bawaan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqPreset {
    /// Kode stabil yang disimpan di DB.
    pub kode: &'static str,
    /// Label tampil.
    pub label: &'static str,
    pub gain: [f32; BAND],
}

pub const KODE_FLAT: &str = "flat";
pub const KODE_TAPE_WARMTH: &str = "tape_warmth";
pub const KODE_CUSTOM: &str = "custom";

/// Preset bawaan, urut sesuai tampilan. `custom` bukan bagian daftar ini.
pub const PRESET: [EqPreset; 7] = [
    EqPreset {
        kode: KODE_FLAT,
        label: "FLAT",
        gain: [0.0; BAND],
    },
    // Karakter kaset: low-mid hangat 64–250 Hz, treble 8k–16k sedikit turun.
    EqPreset {
        kode: KODE_TAPE_WARMTH,
        label: "TAPE WARMTH",
        gain: [1.0, 2.5, 3.5, 3.0, 1.0, 0.0, -0.5, -1.0, -2.5, -4.0],
    },
    EqPreset {
        kode: "bass_boost",
        label: "BASS BOOST",
        gain: [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    EqPreset {
        kode: "vocal",
        label: "VOCAL",
        gain: [-3.0, -2.0, -1.0, 1.0, 3.0, 4.0, 3.5, 2.0, 0.0, -1.0],
    },
    EqPreset {
        kode: "acoustic",
        label: "ACOUSTIC",
        gain: [2.0, 2.0, 1.5, 1.0, 1.5, 1.0, 2.0, 2.5, 2.0, 1.0],
    },
    EqPreset {
        kode: "electronic",
        label: "ELECTRONIC",
        gain: [4.0, 3.5, 1.0, 0.0, -1.5, 1.0, 0.5, 1.5, 3.0, 3.5],
    },
    EqPreset {
        kode: "late_night",
        label: "LATE NIGHT",
        gain: [-3.0, -1.5, 0.0, 1.0, 2.0, 2.0, 1.5, 1.0, -1.0, -2.5],
    },
];

/// Preset bawaan berdasarkan kode.
pub fn preset(kode: &str) -> Option<&'static EqPreset> {
    PRESET.iter().find(|p| p.kode == kode)
}

fn jepit_band(db: f32) -> f32 {
    if db.is_finite() {
        db.clamp(-GAIN_MAKS_DB, GAIN_MAKS_DB)
    } else {
        0.0
    }
}

fn jepit_semua(b: [f32; BAND]) -> [f32; BAND] {
    b.map(jepit_band)
}

/// Konfigurasi EQ pengguna.
#[derive(Debug, Clone, PartialEq)]
pub struct EqConfig {
    pub enabled: bool,
    /// Kode preset aktif (`custom` setelah slider digeser).
    pub preset: String,
    /// Gain yang sedang berlaku (dB).
    pub bands: [f32; BAND],
    /// Setelan CUSTOM terakhir, supaya pindah preset tidak menghapusnya.
    pub custom: [f32; BAND],
}

impl Default for EqConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: KODE_FLAT.to_string(),
            bands: [0.0; BAND],
            custom: [0.0; BAND],
        }
    }
}

impl EqConfig {
    /// Pilih preset (atau `custom`) dan nyalakan EQ. Kode tak dikenal diabaikan.
    pub fn pilih_preset(&mut self, kode: &str) {
        if kode == KODE_CUSTOM {
            self.bands = self.custom;
        } else if let Some(p) = preset(kode) {
            self.bands = p.gain;
        } else {
            return;
        }
        self.preset = kode.to_string();
        self.enabled = true;
    }

    /// Geser satu band: preset menjadi `custom` dan EQ menyala.
    pub fn atur_band(&mut self, indeks: usize, db: f32) {
        if indeks >= BAND {
            return;
        }
        self.bands[indeks] = jepit_band(db);
        self.custom = self.bands;
        self.preset = KODE_CUSTOM.to_string();
        self.enabled = true;
    }

    /// Kembali ke Flat. Setelan CUSTOM tersimpan tidak dihapus.
    pub fn reset(&mut self) {
        self.bands = [0.0; BAND];
        self.preset = KODE_FLAT.to_string();
    }

    /// `true` hanya bila EQ aktif DAN ada band yang tidak flat (termasuk
    /// preset Tape Warmth). Dipakai penanda di ikon EQ.
    pub fn mengubah_suara(&self) -> bool {
        self.gain_efektif().iter().any(|g| g.abs() >= 0.05)
    }

    /// Gain yang benar-benar diterapkan (nol semua saat EQ mati).
    pub fn gain_efektif(&self) -> [f32; BAND] {
        if self.enabled {
            jepit_semua(self.bands)
        } else {
            [0.0; BAND]
        }
    }
}

/// Seluruh preferensi audio engine.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioSettings {
    pub normalisasi: bool,
    pub eq: EqConfig,
    /// Suara mekanik dek (opsional, default mati).
    pub deck_sfx: bool,
    /// Cara berpindah lagu (v1.3.0 Batch 3).
    pub transisi: ModeTransisi,
    /// Durasi crossfade `1..=12` detik.
    pub crossfade_dtk: u8,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            normalisasi: true,
            eq: EqConfig::default(),
            deck_sfx: false,
            transisi: ModeTransisi::default(),
            crossfade_dtk: CROSSFADE_AWAL_DTK,
        }
    }
}

const KEY_NORMALISASI: &str = "audio.normalize";
const KEY_EQ_AKTIF: &str = "audio.eq.enabled";
const KEY_EQ_PRESET: &str = "audio.eq.preset";
const KEY_EQ_BANDS: &str = "audio.eq.bands";
const KEY_EQ_CUSTOM: &str = "audio.eq.custom";
const KEY_DECK_SFX: &str = "audio.deck_sfx";
const KEY_TRANSISI: &str = "audio.transition_mode";
const KEY_CROSSFADE: &str = "audio.crossfade_secs";

fn bands_ke_teks(b: &[f32; BAND]) -> String {
    b.iter()
        .map(|v| format!("{:.2}", jepit_band(*v)))
        .collect::<Vec<_>>()
        .join(",")
}

fn teks_ke_bands(s: &str) -> Option<[f32; BAND]> {
    let mut out = [0.0; BAND];
    let mut n = 0;
    for bagian in s.split(',') {
        if n >= BAND {
            return None;
        }
        out[n] = jepit_band(bagian.trim().parse::<f32>().ok()?);
        n += 1;
    }
    (n == BAND).then_some(out)
}

/// Baca preferensi; nilai kosong/rusak jatuh ke default.
pub fn muat(db: &Db) -> AudioSettings {
    let baca = |k: &str| get_setting(db, k).ok().flatten();
    let mut s = AudioSettings::default();
    if let Some(v) = baca(KEY_NORMALISASI) {
        s.normalisasi = v == "1";
    }
    if let Some(v) = baca(KEY_EQ_AKTIF) {
        s.eq.enabled = v == "1";
    }
    if let Some(b) = baca(KEY_EQ_CUSTOM).and_then(|v| teks_ke_bands(&v)) {
        s.eq.custom = b;
    }
    if let Some(kode) = baca(KEY_EQ_PRESET) {
        if let Some(p) = preset(&kode) {
            // Preset bawaan selalu memakai tabel terbaru, bukan salinan lama.
            s.eq.preset = kode;
            s.eq.bands = p.gain;
        } else if kode == KODE_CUSTOM {
            s.eq.preset = kode;
            s.eq.bands = baca(KEY_EQ_BANDS)
                .and_then(|v| teks_ke_bands(&v))
                .unwrap_or(s.eq.custom);
        }
    }
    if let Some(v) = baca(KEY_DECK_SFX) {
        s.deck_sfx = v == "1";
    }
    if let Some(m) = baca(KEY_TRANSISI).and_then(|v| ModeTransisi::dari_kode(&v)) {
        s.transisi = m;
    }
    if let Some(d) = baca(KEY_CROSSFADE).and_then(|v| v.trim().parse::<u32>().ok()) {
        s.crossfade_dtk = jepit_crossfade(d);
    }
    s
}

/// Simpan seluruh preferensi audio.
pub fn simpan(db: &Db, s: &AudioSettings) -> AppResult<()> {
    let biner = |b: bool| if b { "1" } else { "0" };
    set_setting(db, KEY_NORMALISASI, biner(s.normalisasi))?;
    set_setting(db, KEY_EQ_AKTIF, biner(s.eq.enabled))?;
    set_setting(db, KEY_EQ_PRESET, &s.eq.preset)?;
    set_setting(db, KEY_EQ_BANDS, &bands_ke_teks(&s.eq.bands))?;
    set_setting(db, KEY_EQ_CUSTOM, &bands_ke_teks(&s.eq.custom))?;
    set_setting(db, KEY_DECK_SFX, biner(s.deck_sfx))?;
    set_setting(db, KEY_TRANSISI, s.transisi.kode())?;
    let detik = jepit_crossfade(u32::from(s.crossfade_dtk));
    set_setting(db, KEY_CROSSFADE, &detik.to_string())?;
    Ok(())
}

// ------------------------------------------------------------------ biquad

/// Koefisien biquad yang sudah dinormalkan (`a0 = 1`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Koef {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

const IDENTITAS: Koef = Koef {
    b0: 1.0,
    b1: 0.0,
    b2: 0.0,
    a1: 0.0,
    a2: 0.0,
};

/// Band di dekat/atas Nyquist tidak bisa direalisasikan: dilewati.
fn band_berlaku(indeks: usize, sample_rate: u32) -> bool {
    f64::from(FREKUENSI[indeks]) < f64::from(sample_rate) * 0.45
}

/// Rumus RBJ Audio EQ Cookbook (shelf slope S = 1).
fn koefisien(indeks: usize, db: f32, sample_rate: u32) -> Koef {
    if db == 0.0 || !band_berlaku(indeks, sample_rate) {
        return IDENTITAS;
    }
    let a = 10f64.powf(f64::from(db) / 40.0);
    let w0 = 2.0 * std::f64::consts::PI * f64::from(FREKUENSI[indeks]) / f64::from(sample_rate);
    let (sin, cos) = w0.sin_cos();
    let (b0, b1, b2, a0, a1, a2) = if indeks == 0 || indeks == BAND - 1 {
        let alpha = sin / 2.0 * std::f64::consts::SQRT_2;
        let dua = 2.0 * a.sqrt() * alpha;
        // `s` = +1 untuk low-shelf, -1 untuk high-shelf.
        let s = if indeks == 0 { 1.0 } else { -1.0 };
        (
            a * ((a + 1.0) - s * (a - 1.0) * cos + dua),
            s * 2.0 * a * ((a - 1.0) - s * (a + 1.0) * cos),
            a * ((a + 1.0) - s * (a - 1.0) * cos - dua),
            (a + 1.0) + s * (a - 1.0) * cos + dua,
            s * -2.0 * ((a - 1.0) + s * (a + 1.0) * cos),
            (a + 1.0) + s * (a - 1.0) * cos - dua,
        )
    } else {
        let alpha = sin / (2.0 * Q_PEAK);
        (
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        )
    };
    Koef {
        b0: b0 / a0,
        b1: b1 / a0,
        b2: b2 / a0,
        a1: a1 / a0,
        a2: a2 / a0,
    }
}

/// Magnitudo satu biquad (dB) pada frekuensi `hz`.
fn magnitudo_db(k: &Koef, hz: f64, sample_rate: u32) -> f64 {
    let w = 2.0 * std::f64::consts::PI * hz / f64::from(sample_rate);
    let (s1, c1) = w.sin_cos();
    let (s2, c2) = (2.0 * w).sin_cos();
    let num_re = k.b0 + k.b1 * c1 + k.b2 * c2;
    let num_im = -(k.b1 * s1 + k.b2 * s2);
    let den_re = 1.0 + k.a1 * c1 + k.a2 * c2;
    let den_im = -(k.a1 * s1 + k.a2 * s2);
    let num = num_re * num_re + num_im * num_im;
    let den = den_re * den_re + den_im * den_im;
    10.0 * (num / den).max(1e-12).log10()
}

/// Respons gabungan 10 band (dB) pada frekuensi `hz`.
pub fn respons_db(gain: &[f32; BAND], hz: f32, sample_rate: u32) -> f32 {
    (0..BAND)
        .map(|i| {
            magnitudo_db(
                &koefisien(i, jepit_band(gain[i]), sample_rate),
                f64::from(hz),
                sample_rate,
            )
        })
        .sum::<f64>() as f32
}

/// Puncak penguatan EQ (dB, ≥ 0) di 20 Hz–20 kHz.
fn puncak_db(gain: &[f32; BAND], sample_rate: u32) -> f32 {
    if gain.iter().all(|g| *g == 0.0) {
        return 0.0;
    }
    let batas = sample_rate as f32 * 0.49;
    (0..64)
        .map(|i| 20.0 * 1000f32.powf(i as f32 / 63.0))
        .chain(FREKUENSI)
        .filter(|hz| *hz < batas)
        .map(|hz| respons_db(gain, hz, sample_rate))
        .fold(0.0, f32::max)
}

/// Auto-preamp (dB, ≤ 0): turunkan level sebesar puncak boost, dikurangi ruang
/// yang sudah dibuat oleh redaman normalisasi.
pub fn preamp_db(gain: &[f32; BAND], normalisasi_db: f32, sample_rate: u32) -> f32 {
    let perlu = puncak_db(gain, sample_rate) + normalisasi_db.min(0.0);
    -perlu.max(0.0)
}

/// Gain datar (linear) untuk satu lagu: normalisasi + auto-preamp. Dipakai
/// saat crossfade supaya tiap lagu dinormalisasi **sebelum** dicampur.
pub fn gain_lagu_linear(gain_eq: &[f32; BAND], normalisasi_db: f32, sample_rate: u32) -> f32 {
    let db = normalisasi_db + preamp_db(gain_eq, normalisasi_db, sample_rate);
    if db == 0.0 {
        1.0
    } else {
        db_ke_linear(db)
    }
}

/// Soft-knee tanpa memori: linear sampai [`AMBANG_LIMITER`], lalu melengkung
/// menuju 1.0. Tanpa state, jadi citra stereo tidak bergeser.
pub fn batasi(x: f32) -> f32 {
    let a = x.abs();
    if a <= AMBANG_LIMITER {
        return x;
    }
    let ruang = 1.0 - AMBANG_LIMITER;
    (AMBANG_LIMITER + ruang * ((a - AMBANG_LIMITER) / ruang).tanh()).copysign(x)
}

fn db_ke_linear(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

// ---------------------------------------------------------------- prosesor

/// Prosesor streaming: perubahan parameter di-ramp supaya tidak klik/pop.
///
/// Pemakaian per frame: [`Prosesor::maju_frame`] sekali, lalu
/// [`Prosesor::proses_sampel`] untuk tiap channel.
pub struct Prosesor {
    sample_rate: u32,
    channels: usize,
    target_eq: [f32; BAND],
    normalisasi_db: f32,
    kini_eq: [f32; BAND],
    koef: [Koef; BAND],
    /// `[channel][band] = [z1, z2]` (Transposed Direct Form II).
    state: Vec<[[f64; 2]; BAND]>,
    target_gain: f32,
    kini_gain: f32,
    alfa_gain: f32,
    alfa_blok: f32,
    hitung_blok: u32,
    eq_aktif: bool,
    /// Limiter selalu aktif (dua lagu dicampur bisa melewati 0 dBFS).
    jaga_puncak: bool,
}

impl Prosesor {
    pub fn baru(sample_rate: u32, channels: u16) -> Self {
        let mut p = Self {
            sample_rate: 0,
            channels: 0,
            target_eq: [0.0; BAND],
            normalisasi_db: 0.0,
            kini_eq: [0.0; BAND],
            koef: [IDENTITAS; BAND],
            state: Vec::new(),
            target_gain: 1.0,
            kini_gain: 1.0,
            alfa_gain: 1.0,
            alfa_blok: 1.0,
            hitung_blok: 0,
            eq_aktif: false,
            jaga_puncak: false,
        };
        p.atur_format(sample_rate, channels);
        p
    }

    pub fn format(&self) -> (u32, u16) {
        (self.sample_rate, self.channels as u16)
    }

    /// Sesuaikan sample rate / jumlah channel; state filter di-reset bila berubah.
    pub fn atur_format(&mut self, sample_rate: u32, channels: u16) {
        let sr = sample_rate.clamp(8_000, 384_000);
        let ch = usize::from(channels.max(1));
        if sr == self.sample_rate && ch == self.channels {
            return;
        }
        self.sample_rate = sr;
        self.channels = ch;
        self.state = vec![[[0.0; 2]; BAND]; ch];
        self.alfa_gain = 1.0 - (-1.0 / (sr as f32 * TAU_RAMP)).exp();
        self.alfa_blok = 1.0 - (-(BLOK_RAMP as f32) / (sr as f32 * TAU_RAMP)).exp();
        self.hitung_koefisien();
        self.hitung_target_gain();
    }

    /// Parameter baru. `gain_eq` = gain efektif (nol bila EQ mati),
    /// `normalisasi_db` = gain normalisasi lagu (nol bila mati).
    pub fn atur(&mut self, gain_eq: [f32; BAND], normalisasi_db: f32) {
        self.target_eq = jepit_semua(gain_eq);
        self.normalisasi_db = if normalisasi_db.is_finite() {
            normalisasi_db.clamp(NORMALISASI_MIN_DB, NORMALISASI_MAKS_DB)
        } else {
            0.0
        };
        self.hitung_target_gain();
    }

    /// Lompat langsung ke target (lagu baru), tanpa ramp.
    pub fn langsung(&mut self) {
        self.kini_eq = self.target_eq;
        self.kini_gain = self.target_gain;
        self.hitung_koefisien();
    }

    /// Bersihkan ekor filter (setelah seek).
    pub fn reset_state(&mut self) {
        self.state.fill([[0.0; 2]; BAND]);
    }

    /// Paksa soft-limiter aktif selama sinyal masukan adalah hasil campuran.
    pub fn jaga_puncak(&mut self, aktif: bool) {
        self.jaga_puncak = aktif;
    }

    /// `true` bila keluaran identik dengan masukan.
    pub fn bypass(&self) -> bool {
        !self.jaga_puncak && !self.eq_aktif && self.kini_gain == 1.0 && self.target_gain == 1.0
    }

    fn hitung_target_gain(&mut self) {
        let db =
            self.normalisasi_db + preamp_db(&self.target_eq, self.normalisasi_db, self.sample_rate);
        self.target_gain = if db == 0.0 { 1.0 } else { db_ke_linear(db) };
        self.eq_aktif = self
            .target_eq
            .iter()
            .chain(self.kini_eq.iter())
            .any(|g| *g != 0.0);
    }

    fn hitung_koefisien(&mut self) {
        for i in 0..BAND {
            self.koef[i] = koefisien(i, self.kini_eq[i], self.sample_rate);
        }
        self.eq_aktif = self
            .target_eq
            .iter()
            .chain(self.kini_eq.iter())
            .any(|g| *g != 0.0);
    }

    /// Majukan ramp satu frame.
    pub fn maju_frame(&mut self) {
        if self.kini_gain != self.target_gain {
            self.kini_gain += (self.target_gain - self.kini_gain) * self.alfa_gain;
            if (self.target_gain - self.kini_gain).abs() < 1e-4 {
                self.kini_gain = self.target_gain;
            }
        }
        if self.kini_eq == self.target_eq {
            self.hitung_blok = 0;
            return;
        }
        if self.hitung_blok == 0 {
            for i in 0..BAND {
                let beda = self.target_eq[i] - self.kini_eq[i];
                if beda == 0.0 {
                    continue;
                }
                self.kini_eq[i] += beda * self.alfa_blok;
                if (self.target_eq[i] - self.kini_eq[i]).abs() < 0.02 {
                    self.kini_eq[i] = self.target_eq[i];
                }
            }
            self.hitung_koefisien();
            if !self.eq_aktif {
                self.reset_state();
            }
        }
        self.hitung_blok = (self.hitung_blok + 1) % BLOK_RAMP;
    }

    /// Proses satu sampel milik `channel`.
    pub fn proses_sampel(&mut self, channel: usize, x: f32) -> f32 {
        if self.bypass() {
            return x;
        }
        let x = if x.is_finite() { x } else { 0.0 };
        let mut y = f64::from(x * self.kini_gain);
        if self.eq_aktif {
            if let Some(z) = self.state.get_mut(channel) {
                for (k, z) in self.koef.iter().zip(z.iter_mut()) {
                    let masuk = y;
                    y = k.b0 * masuk + z[0];
                    z[0] = k.b1 * masuk - k.a1 * y + z[1];
                    z[1] = k.b2 * masuk - k.a2 * y;
                    // Buang denormal (CPU x86 melambat tajam pada ekor hening).
                    if z[0].abs() < 1e-20 {
                        z[0] = 0.0;
                    }
                    if z[1].abs() < 1e-20 {
                        z[1] = 0.0;
                    }
                }
            }
        }
        let out = y as f32;
        if !out.is_finite() {
            self.reset_state();
            return 0.0;
        }
        // Redaman murni tidak mungkin clipping: jangan sentuh bentuk gelombang.
        if self.eq_aktif || self.kini_gain > 1.0 || self.jaga_puncak {
            batasi(out)
        } else {
            out
        }
    }

    /// Proses buffer interleaved di tempat.
    pub fn proses(&mut self, buf: &mut [f32]) {
        let ch = self.channels;
        for frame in buf.chunks_mut(ch) {
            self.maju_frame();
            for (c, s) in frame.iter_mut().enumerate() {
                *s = self.proses_sampel(c, *s);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn penanda_eq_hanya_saat_suara_benar_benar_diubah() {
        let mut eq = EqConfig::default();
        assert!(!eq.mengubah_suara());
        // Memilih preset FLAT menyalakan EQ, tapi suaranya tetap sama.
        eq.pilih_preset(KODE_FLAT);
        assert!(eq.enabled);
        assert!(!eq.mengubah_suara());
        eq.pilih_preset(KODE_TAPE_WARMTH);
        assert!(eq.mengubah_suara());
        eq.enabled = false;
        assert!(!eq.mengubah_suara());
        eq.enabled = true;
        eq.reset();
        assert!(!eq.mengubah_suara());
    }

    fn sinus(hz: f32, sr: u32, n: usize, amp: f32) -> Vec<f32> {
        (0..n)
            .flat_map(|i| {
                let v = amp * (2.0 * std::f32::consts::PI * hz * i as f32 / sr as f32).sin();
                [v, v]
            })
            .collect()
    }

    fn rms(b: &[f32]) -> f32 {
        (b.iter().map(|v| v * v).sum::<f32>() / b.len() as f32).sqrt()
    }

    fn jalankan(gain: [f32; BAND], norm: f32, sr: u32, mut buf: Vec<f32>) -> Vec<f32> {
        let mut p = Prosesor::baru(sr, 2);
        p.atur(gain, norm);
        p.langsung();
        p.proses(&mut buf);
        buf
    }

    #[test]
    fn gain_normalisasi_dibalik_dan_dijepit() {
        assert_eq!(gain_normalisasi_db(None), 0.0);
        assert_eq!(gain_normalisasi_db(Some(f32::NAN)), 0.0);
        assert_eq!(gain_normalisasi_db(Some(f32::INFINITY)), 0.0);
        assert_eq!(gain_normalisasi_db(Some(2.8)), -2.8);
        assert_eq!(gain_normalisasi_db(Some(-3.0)), 3.0);
        assert_eq!(gain_normalisasi_db(Some(30.0)), NORMALISASI_MIN_DB);
        assert_eq!(gain_normalisasi_db(Some(-30.0)), NORMALISASI_MAKS_DB);
    }

    #[test]
    fn normalisasi_meredam_sesuai_db() {
        let asal = sinus(440.0, 48_000, 4_800, 0.5);
        let hasil = jalankan([0.0; BAND], -6.0, 48_000, asal.clone());
        let db = 20.0 * (rms(&hasil) / rms(&asal)).log10();
        assert!((db + 6.0).abs() < 0.05, "{db}");
    }

    #[test]
    fn boost_tidak_pernah_clipping() {
        let hasil = jalankan([0.0; BAND], 6.0, 44_100, sinus(1_000.0, 44_100, 4_410, 1.0));
        assert!(hasil.iter().all(|v| v.abs() <= 1.0));
        assert!(hasil.iter().any(|v| v.abs() > AMBANG_LIMITER));
    }

    #[test]
    fn limiter_kontinu_dan_monoton() {
        assert_eq!(batasi(0.5), 0.5);
        assert_eq!(batasi(-0.89), -0.89);
        let mut lalu = 0.0;
        for i in 0..400 {
            let y = batasi(i as f32 * 0.01);
            assert!(y >= lalu && y <= 1.0);
            assert_eq!(batasi(-(i as f32) * 0.01), -y);
            lalu = y;
        }
    }

    #[test]
    fn bypass_bit_clean() {
        let asal: Vec<f32> = (0..2_000)
            .map(|i| ((i * 37) % 1999) as f32 / 999.0 - 1.0)
            .collect();
        let hasil = jalankan([0.0; BAND], 0.0, 44_100, asal.clone());
        assert!(asal
            .iter()
            .zip(&hasil)
            .all(|(a, b)| a.to_bits() == b.to_bits()));
        // EQ mati walau band tersimpan bukan nol.
        let mut eq = EqConfig::default();
        eq.atur_band(2, 9.0);
        eq.enabled = false;
        assert_eq!(eq.gain_efektif(), [0.0; BAND]);
    }

    #[test]
    fn mematikan_eq_kembali_bit_clean_setelah_ramp() {
        let mut p = Prosesor::baru(48_000, 2);
        p.atur(preset("bass_boost").unwrap().gain, -3.0);
        p.langsung();
        let mut buf = sinus(100.0, 48_000, 4_800, 0.3);
        p.proses(&mut buf);
        assert!(!p.bypass());
        p.atur([0.0; BAND], 0.0);
        let mut ekor = sinus(100.0, 48_000, 48_000, 0.3);
        p.proses(&mut ekor);
        assert!(p.bypass());
        let mut s = [0.123_456_7, -0.5];
        p.proses(&mut s);
        assert_eq!(s, [0.123_456_7, -0.5]);
    }

    #[test]
    fn respons_tape_warmth_hangat_bawah_turun_atas() {
        let g = preset(KODE_TAPE_WARMTH).unwrap().gain;
        for hz in [64.0, 125.0, 250.0] {
            assert!(respons_db(&g, hz, 48_000) > 2.0, "{hz}");
        }
        assert!(respons_db(&g, 1_000.0, 48_000).abs() < 1.0);
        assert!(respons_db(&g, 8_000.0, 48_000) < -1.5);
        assert!(respons_db(&g, 16_000.0, 48_000) < -2.0);
    }

    #[test]
    fn respons_tiap_band_tepat_di_frekuensi_tengah() {
        for i in 1..BAND - 1 {
            let mut g = [0.0; BAND];
            g[i] = 6.0;
            let db = respons_db(&g, FREKUENSI[i], 48_000);
            assert!((db - 6.0).abs() < 0.1, "band {i}: {db}");
        }
        // Shelf: penuh jauh di luar sudut, setengah tepat di sudut.
        let mut g = [0.0; BAND];
        g[0] = 8.0;
        assert!((respons_db(&g, 5.0, 48_000) - 8.0).abs() < 0.3);
        assert!((respons_db(&g, 32.0, 48_000) - 4.0).abs() < 0.3);
    }

    #[test]
    fn flat_datar_dan_preamp_menutup_puncak() {
        assert_eq!(preamp_db(&[0.0; BAND], 0.0, 48_000), 0.0);
        for p in PRESET {
            let pre = preamp_db(&p.gain, 0.0, 48_000);
            assert!(pre <= 0.0);
            for hz in FREKUENSI {
                assert!(respons_db(&p.gain, hz, 48_000) + pre <= 0.05, "{}", p.kode);
            }
        }
        // Redaman normalisasi dihitung sebagai headroom.
        let g = preset("bass_boost").unwrap().gain;
        assert!(preamp_db(&g, -6.0, 48_000) > preamp_db(&g, 0.0, 48_000));
    }

    #[test]
    fn ganti_sample_rate_tetap_stabil() {
        let mut p = Prosesor::baru(44_100, 2);
        p.atur(preset("electronic").unwrap().gain, 0.0);
        p.langsung();
        for sr in [48_000, 22_050, 96_000, 8_000, 44_100] {
            p.atur_format(sr, 2);
            assert_eq!(p.format(), (sr, 2));
            let mut buf = sinus(200.0, sr, 2_000, 0.8);
            p.proses(&mut buf);
            assert!(buf.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "{sr}");
        }
        // Band di atas Nyquist dilewati, bukan meledak.
        let mut g = [0.0; BAND];
        g[9] = 12.0;
        assert_eq!(respons_db(&g, 3_000.0, 8_000), 0.0);
    }

    #[test]
    fn angka_ekstrem_aman() {
        let mut p = Prosesor::baru(48_000, 2);
        p.atur([f32::INFINITY; BAND], f32::NAN);
        p.atur([99.0; BAND], 99.0);
        p.langsung();
        let mut buf = vec![f32::NAN, f32::INFINITY, -f32::INFINITY, 1e30, -1e30, 1e-40];
        buf.extend(std::iter::repeat_n(0.0, 96_000));
        p.proses(&mut buf);
        assert!(buf.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
        assert!(buf[buf.len() - 100..].iter().all(|v| v.abs() < 1e-3));
    }

    #[test]
    fn geser_slider_tidak_melompat() {
        let mut p = Prosesor::baru(48_000, 1);
        let mut buf = vec![0.25_f32; 9_600];
        p.proses(&mut buf[..1]);
        p.atur([0.0; BAND], -12.0);
        p.proses(&mut buf[1..]);
        let lompat = buf
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(lompat < 0.001, "{lompat}");
    }

    #[test]
    fn preset_dan_custom() {
        let mut eq = EqConfig::default();
        eq.pilih_preset(KODE_TAPE_WARMTH);
        assert!(eq.enabled);
        eq.atur_band(0, 20.0);
        assert_eq!(eq.preset, KODE_CUSTOM);
        assert_eq!(eq.bands[0], GAIN_MAKS_DB);
        eq.pilih_preset("vocal");
        eq.pilih_preset(KODE_CUSTOM);
        assert_eq!(eq.bands[0], GAIN_MAKS_DB);
        eq.pilih_preset("tidak-ada");
        assert_eq!(eq.preset, KODE_CUSTOM);
        eq.reset();
        assert_eq!((eq.preset.as_str(), eq.bands), (KODE_FLAT, [0.0; BAND]));
        assert_eq!(eq.custom[0], GAIN_MAKS_DB);
    }

    #[test]
    fn pengaturan_bolak_balik_db() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(muat(&db), AudioSettings::default());
        assert!(!muat(&db).deck_sfx);
        let mut s = AudioSettings {
            normalisasi: false,
            deck_sfx: true,
            transisi: ModeTransisi::Crossfade,
            crossfade_dtk: 9,
            ..Default::default()
        };
        s.eq.atur_band(3, -4.5);
        simpan(&db, &s).unwrap();
        assert_eq!(muat(&db), s);
        s.eq.pilih_preset(KODE_TAPE_WARMTH);
        simpan(&db, &s).unwrap();
        assert_eq!(muat(&db), s);
        set_setting(&db, KEY_CROSSFADE, "400").unwrap();
        assert_eq!(muat(&db).crossfade_dtk, 12);
        set_setting(&db, KEY_CROSSFADE, "x").unwrap();
        set_setting(&db, KEY_TRANSISI, "aneh").unwrap();
        let rusak = muat(&db);
        assert_eq!(
            (rusak.transisi, rusak.crossfade_dtk),
            (ModeTransisi::Gapless, CROSSFADE_AWAL_DTK)
        );
        set_setting(&db, KEY_EQ_BANDS, "rusak,,").unwrap();
        set_setting(&db, KEY_EQ_PRESET, KODE_CUSTOM).unwrap();
        assert_eq!(muat(&db).eq.bands, s.eq.custom);
    }

    /// Vektor bersama dengan port Kotlin (`KasetDsp.kt`): sinyal deterministik,
    /// TAPE WARMTH, normalisasi -2.8 dB. Jalankan dengan `--nocapture` untuk
    /// mencetak keluaran pembanding.
    #[test]
    fn vektor_paritas() {
        let mut buf: Vec<f32> = (0..512)
            .map(|i| (((i * 73 + 11) % 257) as f32 - 128.0) / 120.0)
            .collect();
        let mut p = Prosesor::baru(44_100, 2);
        p.atur(preset(KODE_TAPE_WARMTH).unwrap().gain, -2.8);
        p.langsung();
        p.proses(&mut buf[..256]);
        // Separuh kedua: ramp menuju preset lain.
        p.atur(preset("bass_boost").unwrap().gain, 1.5);
        p.proses(&mut buf[256..]);
        for v in buf.iter().step_by(17) {
            println!("PARITAS {v:.6}");
        }
        assert!(buf.iter().all(|v| v.abs() <= 1.0));
    }
}
