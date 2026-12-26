//! Gambar ringkasan statistik mendengar (PNG, lebar tetap 1080 px, tema gelap
//! Kaset). Dipakai layar Statistik desktop dan Android lewat FFI.
//!
//! Logika pemilihan data (KPI, aktivitas harian, jam sibuk, 10 lagu teratas,
//! nama berkas, tanggal lokal) murni dan diuji di sini. Render memakai font
//! yang sudah tertanam di biner (`assets/fonts`) plus fallback font sistem OS
//! untuk aksara CJK/Korea/aksen, tanpa dependensi atau aset baru.
//!
//! Perilaku glyph yang tidak tersedia: karakter yang tidak punya glyph di font
//! primer maupun font fallback mana pun **dilewati** (maju dengan lebar netral,
//! tanpa menggambar apa pun) sehingga tidak pernah muncul kotak kosong atau
//! glyph `.notdef`. Emoji digambar monokrom bila font fallback outline (mis.
//! Segoe UI Symbol / Microsoft YaHei) menyediakan glyph-nya; font emoji bitmap
//! berwarna seperti Segoe UI Emoji tidak punya outline untuk `ab_glyph` dan
//! glyph-nya dilewati.

use std::collections::HashMap;
use std::io::Cursor;

use ab_glyph::FontRef;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use crate::db::stats::{Rentang, Statistik};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::i18n::{self, Bahasa, Kunci};
use crate::quote_card::{draw_text, load_fallback_fonts, measure_text};

/// Lebar tetap gambar (px).
pub const GAMBAR_LEBAR: u32 = 1080;
/// Maksimum lagu di daftar teratas.
pub const MAKS_LAGU: usize = 10;
/// Maksimum bar hari aktif yang digambar (batas tinggi untuk riwayat panjang).
pub const MAKS_HARI: usize = 30;

const FONT_DISPLAY_BYTES: &[u8] =
    include_bytes!("../../kaset-desktop/assets/fonts/BarlowCondensed-Bold.ttf");
const FONT_BODY_BYTES: &[u8] =
    include_bytes!("../../kaset-desktop/assets/fonts/IBMPlexSans-Variable.ttf");
const FONT_MONO_BYTES: &[u8] =
    include_bytes!("../../kaset-desktop/assets/fonts/IBMPlexMono-Medium.ttf");

const BG: Rgba<u8> = Rgba([0x11, 0x13, 0x17, 0xFF]);
const PANEL: Rgba<u8> = Rgba([0x18, 0x1B, 0x21, 0xFF]);
const PANEL_2: Rgba<u8> = Rgba([0x1F, 0x23, 0x2B, 0xFF]);
const LINE: Rgba<u8> = Rgba([0x2A, 0x2E, 0x36, 0xFF]);
const BAR: Rgba<u8> = Rgba([0x3A, 0x41, 0x4F, 0xFF]);
const ACCENT: Rgba<u8> = Rgba([0xFA, 0xCC, 0x15, 0xFF]);
const INK: Rgba<u8> = Rgba([0xF3, 0xF4, 0xF6, 0xFF]);
const MUTED: Rgba<u8> = Rgba([0x8E, 0x95, 0xA2, 0xFF]);

const X0: i32 = 56;
const X1: i32 = GAMBAR_LEBAR as i32 - 56;
const LEBAR_ISI: i32 = X1 - X0;
const Y_SEKSI_AWAL: i32 = 354;

/// Satu kartu KPI di gambar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KpiGambar {
    pub label: String,
    pub nilai: String,
}

/// Satu bar aktivitas harian.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarHarian {
    pub tanggal: String,
    pub total_ms: i64,
}

/// Satu lagu teratas (teks sudah diformat sesuai bahasa).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaguGambar {
    pub judul: String,
    pub artis: String,
    pub durasi: String,
    pub putaran: String,
}

/// Ringkasan siap-gambar untuk satu rentang waktu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GambarStatistik {
    pub judul: String,
    pub tanggal_label: String,
    pub rentang_label: String,
    pub nama_berkas: String,
    pub kpi: Vec<KpiGambar>,
    pub per_hari: Vec<BarHarian>,
    pub per_jam: Vec<i64>,
    pub lagu_teratas: Vec<LaguGambar>,
    pub kosong: bool,
    pub harian_dibatasi: bool,
    pub putaran_kata: String,
}

const BULAN_ID: [&str; 12] = [
    "JANUARI",
    "FEBRUARI",
    "MARET",
    "APRIL",
    "MEI",
    "JUNI",
    "JULI",
    "AGUSTUS",
    "SEPTEMBER",
    "OKTOBER",
    "NOVEMBER",
    "DESEMBER",
];
const BULAN_EN: [&str; 12] = [
    "JANUARY",
    "FEBRUARY",
    "MARCH",
    "APRIL",
    "MAY",
    "JUNE",
    "JULY",
    "AUGUST",
    "SEPTEMBER",
    "OCTOBER",
    "NOVEMBER",
    "DECEMBER",
];

/// Algoritma civil-from-days (tanpa dependensi tanggal): hari lokal sejak
/// epoch -> `(tahun, bulan, hari)`.
pub fn civil_from_days(hari: i64) -> (i32, u32, u32) {
    let z = hari + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m, d)
}

/// Kebalikan [`civil_from_days`]: `(tahun, bulan, hari)` -> hari sejak epoch.
pub fn days_from_civil(tahun: i32, bulan: u32, hari: u32) -> i64 {
    let y = i64::from(tahun) - if bulan <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(bulan);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + u64::from(hari) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Hari lokal sejak epoch untuk waktu tertentu.
fn hari_lokal(sekarang_ms: i64, offset_menit: i32) -> i64 {
    (sekarang_ms + i64::from(offset_menit) * 60_000).div_euclid(86_400_000)
}

/// Ubah epoch ms UTC + offset zona waktu (menit) menjadi `(tahun, bulan, hari)`
/// kalender lokal.
pub fn tanggal_lokal(sekarang_ms: i64, offset_menit: i32) -> (i32, u32, u32) {
    civil_from_days(hari_lokal(sekarang_ms, offset_menit))
}

/// `"YYYY-MM-DD"` -> hari sejak epoch.
fn parse_tanggal_iso(tanggal: &str) -> Option<i64> {
    let mut bagian = tanggal.split('-');
    let y: i32 = bagian.next()?.parse().ok()?;
    let m: u32 = bagian.next()?.parse().ok()?;
    let d: u32 = bagian.next()?.parse().ok()?;
    if bagian.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

/// Hari sejak epoch -> `"YYYY-MM-DD"`.
fn format_tanggal_iso(hari: i64) -> String {
    let (y, m, d) = civil_from_days(hari);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Tanggal lokal yang mudah dibaca sesuai bahasa.
pub fn format_tanggal_lokal(tahun: i32, bulan: u32, hari: u32, bahasa: Bahasa) -> String {
    if !(1..=12).contains(&bulan) {
        return format!("{tahun:04}-{bulan:02}-{hari:02}");
    }
    match bahasa {
        Bahasa::Id => format!("{hari:02} {} {tahun:04}", BULAN_ID[bulan as usize - 1]),
        Bahasa::En => format!("{} {hari:02}, {tahun:04}", BULAN_EN[bulan as usize - 1]),
    }
}

/// Kata kunci rentang untuk nama berkas, mengikuti bahasa aplikasi.
/// ID: `24jam/minggu/bulan/tahun/semua`; EN: `24h/week/month/year/all`.
pub fn slug_rentang(rentang: Rentang, bahasa: Bahasa) -> &'static str {
    match (rentang, bahasa) {
        (Rentang::Hari, Bahasa::Id) => "24jam",
        (Rentang::Minggu, Bahasa::Id) => "minggu",
        (Rentang::Bulan, Bahasa::Id) => "bulan",
        (Rentang::Tahun, Bahasa::Id) => "tahun",
        (Rentang::Semua, Bahasa::Id) => "semua",
        (Rentang::Hari, Bahasa::En) => "24h",
        (Rentang::Minggu, Bahasa::En) => "week",
        (Rentang::Bulan, Bahasa::En) => "month",
        (Rentang::Tahun, Bahasa::En) => "year",
        (Rentang::Semua, Bahasa::En) => "all",
    }
}

/// Nama berkas `Kaset-Stats-<rentang>-<YYYY-MM-DD>.png` (tanggal lokal, slug
/// rentang mengikuti bahasa aplikasi).
pub fn nama_berkas(
    rentang: Rentang,
    bahasa: Bahasa,
    offset_menit: i32,
    sekarang_ms: i64,
) -> String {
    let (y, m, d) = tanggal_lokal(sekarang_ms, offset_menit);
    format!(
        "Kaset-Stats-{}-{y:04}-{m:02}-{d:02}.png",
        slug_rentang(rentang, bahasa)
    )
}

/// Pesan snackbar setelah gambar statistik tersimpan di Galeri Android.
/// Murni supaya format ID/EN dan nama berkas diuji di core, bukan UI.
pub fn pesan_tersimpan_galeri(bahasa: Bahasa, nama_berkas: &str) -> String {
    format!(
        "{}: {nama_berkas}",
        i18n::teks(bahasa, Kunci::StatGambarDisimpanGaleri)
    )
}

/// Pesan galat saat penyimpanan ke Galeri gagal. Alasan kosong/spasi hanya
/// menampilkan pesan dasar; alasan non-kosong ditambahkan setelah titik dua.
pub fn pesan_gagal_simpan_galeri(bahasa: Bahasa, alasan: &str) -> String {
    let dasar = i18n::teks(bahasa, Kunci::StatGambarGagalGaleri);
    let alasan = alasan.trim();
    if alasan.is_empty() {
        dasar.to_string()
    } else {
        format!("{dasar}: {alasan}")
    }
}

fn label_rentang(rentang: Rentang, bahasa: Bahasa) -> &'static str {
    let kunci = match rentang {
        Rentang::Hari => Kunci::StatGambarRentangHari,
        Rentang::Minggu => Kunci::StatGambarRentangMinggu,
        Rentang::Bulan => Kunci::StatGambarRentangBulan,
        Rentang::Tahun => Kunci::StatGambarRentangTahun,
        Rentang::Semua => Kunci::StatGambarRentangSemua,
    };
    i18n::teks(bahasa, kunci)
}

/// Durasi ringkas untuk nilai KPI, mengikuti formatter layar Statistik Android:
/// `12j 34m` / `12h 34m`, `3m 5dtk` / `3m 5s`, dan `0m 31dtk` / `0m 31s`.
/// Detik tidak dipadding nol dan menit pada jam tidak dipadding nol, sama
/// seperti `fmtDur` di `StatsScreen.kt`. Durasi di bawah satu menit tetap
/// menampilkan detik (bukan `0m`).
pub fn format_durasi(ms: i64, bahasa: Bahasa) -> String {
    let detik = ms.max(0) / 1000;
    let jam = detik / 3600;
    let menit = (detik % 3600) / 60;
    let sisa = detik % 60;
    match bahasa {
        Bahasa::Id => {
            if jam > 0 {
                format!("{jam}j {menit}m")
            } else {
                format!("{menit}m {sisa}dtk")
            }
        }
        Bahasa::En => {
            if jam > 0 {
                format!("{jam}h {menit}m")
            } else {
                format!("{menit}m {sisa}s")
            }
        }
    }
}

/// Susun ringkasan gambar dari hasil `stats::hitung`.
pub fn bangun(
    stat: &Statistik,
    rentang: Rentang,
    bahasa: Bahasa,
    offset_menit: i32,
    sekarang_ms: i64,
) -> GambarStatistik {
    let t = |k: Kunci| i18n::teks(bahasa, k);
    let (y, m, d) = tanggal_lokal(sekarang_ms, offset_menit);
    let tanggal_label = format_tanggal_lokal(y, m, d, bahasa);
    let putaran_kata = t(Kunci::StatGambarPutaranKata).to_string();

    let mut kpi = vec![
        KpiGambar {
            label: t(Kunci::StatGambarTotalWaktu).to_string(),
            nilai: format_durasi(stat.total_ms, bahasa),
        },
        KpiGambar {
            label: t(Kunci::StatGambarPutaran).to_string(),
            nilai: stat.total_putaran.to_string(),
        },
        KpiGambar {
            label: t(Kunci::StatGambarLaguUnik).to_string(),
            nilai: stat.total_lagu_unik.to_string(),
        },
        KpiGambar {
            label: t(Kunci::StatGambarArtisUnik).to_string(),
            nilai: stat.total_artis_unik.to_string(),
        },
        KpiGambar {
            label: t(Kunci::StatGambarStreak).to_string(),
            nilai: stat.streak_hari.to_string(),
        },
    ];
    // Jaga label KPI tidak pernah kosong walau terjemahan berubah.
    for item in &mut kpi {
        if item.label.trim().is_empty() {
            item.label = "KPI".to_string();
        }
    }

    // Grafik harian selalu jendela kalender MAKS_HARI hari terakhir (hari tanpa
    // aktivitas ikut sebagai bar nol), lalu hari kosong di kiri dipangkas agar
    // rentang pendek tidak menyisakan ruang kosong. Riwayat panjang otomatis
    // terpotong ke jendela ini.
    let hari_ini = hari_lokal(sekarang_ms, offset_menit);
    let mut peta_hari: HashMap<i64, i64> = HashMap::new();
    for h in &stat.per_hari {
        if h.total_ms > 0 {
            if let Some(hari) = parse_tanggal_iso(&h.tanggal) {
                *peta_hari.entry(hari).or_insert(0) += h.total_ms;
            }
        }
    }
    let mulai_jendela = hari_ini - (MAKS_HARI as i64 - 1);
    let mut per_hari: Vec<BarHarian> = (mulai_jendela..=hari_ini)
        .map(|hari| BarHarian {
            tanggal: format_tanggal_iso(hari),
            total_ms: peta_hari.get(&hari).copied().unwrap_or(0),
        })
        .collect();
    while per_hari.len() > 1 && per_hari.first().is_some_and(|h| h.total_ms <= 0) {
        per_hari.remove(0);
    }
    if per_hari.iter().all(|h| h.total_ms <= 0) {
        per_hari.clear();
    }
    let harian_dibatasi =
        !per_hari.is_empty() && matches!(rentang, Rentang::Bulan | Rentang::Tahun | Rentang::Semua);

    let mut per_jam = vec![0i64; 24];
    for j in &stat.per_jam {
        if (j.jam as usize) < 24 {
            per_jam[j.jam as usize] = j.total_ms;
        }
    }

    let lagu_teratas: Vec<LaguGambar> = stat
        .lagu_teratas
        .iter()
        .take(MAKS_LAGU)
        .map(|l| LaguGambar {
            judul: l.judul.clone(),
            artis: l.artis.clone(),
            durasi: format_durasi(l.total_ms, bahasa),
            putaran: match bahasa {
                Bahasa::En if l.putaran == 1 => "1 play".to_string(),
                _ => format!("{} {putaran_kata}", l.putaran),
            },
        })
        .collect();

    let kosong = stat.total_ms <= 0
        && stat.total_putaran <= 0
        && lagu_teratas.is_empty()
        && per_hari.is_empty();

    GambarStatistik {
        judul: t(Kunci::StatGambarJudul).to_string(),
        tanggal_label,
        rentang_label: label_rentang(rentang, bahasa).to_string(),
        nama_berkas: nama_berkas(rentang, bahasa, offset_menit, sekarang_ms),
        kpi,
        per_hari,
        per_jam,
        lagu_teratas,
        kosong,
        harian_dibatasi,
        putaran_kata,
    }
}

/// Hitung statistik (maks 10 lagu) lalu susun ringkasan gambar.
pub fn siapkan(
    db: &Db,
    rentang: Rentang,
    bahasa: Bahasa,
    offset_menit: i32,
    sekarang_ms: i64,
) -> AppResult<GambarStatistik> {
    let stat = crate::db::stats::hitung(db, rentang, offset_menit, sekarang_ms, MAKS_LAGU)?;
    Ok(bangun(&stat, rentang, bahasa, offset_menit, sekarang_ms))
}

/// Potong teks berbasis lebar piksel dan tambahkan `...` bila perlu.
/// Aman untuk teks tanpa spasi (CJK) dan emoji (dipotong per scalar value).
pub fn potong_teks(
    primary: &FontRef<'_>,
    fallbacks: &[FontRef<'_>],
    px: f32,
    teks: &str,
    maks_w: f32,
) -> String {
    if measure_text(primary, fallbacks, px, teks) <= maks_w {
        return teks.to_string();
    }
    let elipsis = "...";
    let mut hasil = String::new();
    let mut sisa = teks;
    while let Some(ch) = sisa.chars().next() {
        sisa = &sisa[ch.len_utf8()..];
        let mut calon = hasil.clone();
        calon.push(ch);
        let ukur = format!("{calon}{elipsis}");
        if measure_text(primary, fallbacks, px, &ukur) > maks_w {
            break;
        }
        hasil = calon;
    }
    hasil.truncate(hasil.trim_end().len());
    hasil.push_str(elipsis);
    hasil
}

#[derive(Clone, Copy)]
enum JenisFont {
    Display,
    Body,
    Mono,
}

struct Kanvas {
    img: RgbaImage,
    display: FontRef<'static>,
    body: FontRef<'static>,
    mono: FontRef<'static>,
    fallbacks: Vec<FontRef<'static>>,
}

impl Kanvas {
    fn baru(lebar: u32, tinggi: u32) -> AppResult<Self> {
        let display = FontRef::try_from_slice(FONT_DISPLAY_BYTES)
            .map_err(|e| AppError::invalid(format!("gagal memuat font display: {e}")))?;
        let body = FontRef::try_from_slice(FONT_BODY_BYTES)
            .map_err(|e| AppError::invalid(format!("gagal memuat font body: {e}")))?;
        let mono = FontRef::try_from_slice(FONT_MONO_BYTES)
            .map_err(|e| AppError::invalid(format!("gagal memuat font mono: {e}")))?;
        Ok(Self {
            img: RgbaImage::from_pixel(lebar, tinggi, BG),
            display,
            body,
            mono,
            fallbacks: load_fallback_fonts(),
        })
    }

    fn font(&self, jenis: JenisFont) -> &FontRef<'static> {
        match jenis {
            JenisFont::Display => &self.display,
            JenisFont::Body => &self.body,
            JenisFont::Mono => &self.mono,
        }
    }

    fn lebar(&self, jenis: JenisFont, px: f32, teks: &str) -> f32 {
        measure_text(self.font(jenis), &self.fallbacks, px, teks)
    }

    fn potong(&self, jenis: JenisFont, px: f32, teks: &str, maks_w: f32) -> String {
        potong_teks(self.font(jenis), &self.fallbacks, px, teks, maks_w)
    }

    fn teks(&mut self, jenis: JenisFont, px: f32, x: i32, y: i32, teks: &str, warna: Rgba<u8>) {
        if teks.is_empty() {
            return;
        }
        let Self {
            img,
            display,
            body,
            mono,
            fallbacks,
        } = self;
        let font = match jenis {
            JenisFont::Display => &*display,
            JenisFont::Body => &*body,
            JenisFont::Mono => &*mono,
        };
        draw_text(img, font, fallbacks, px, x, y, teks, warna);
    }

    fn teks_kanan(
        &mut self,
        jenis: JenisFont,
        px: f32,
        x_kanan: i32,
        y: i32,
        teks: &str,
        warna: Rgba<u8>,
    ) {
        let w = self.lebar(jenis, px, teks);
        let x = x_kanan - w.round() as i32;
        self.teks(jenis, px, x, y, teks, warna);
    }

    fn teks_tengah(
        &mut self,
        jenis: JenisFont,
        px: f32,
        x_tengah: i32,
        y: i32,
        teks: &str,
        warna: Rgba<u8>,
    ) {
        let w = self.lebar(jenis, px, teks);
        let x = x_tengah - (w / 2.0).round() as i32;
        self.teks(jenis, px, x, y, teks, warna);
    }

    fn isi(&mut self, x: i32, y: i32, w: i32, h: i32, warna: Rgba<u8>) {
        fill_rect(&mut self.img, x, y, w, h, warna);
    }

    fn bingkai(&mut self, x: i32, y: i32, w: i32, h: i32, warna: Rgba<u8>) {
        stroke_rect(&mut self.img, x, y, w, h, warna);
    }

    fn panel(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.isi(x, y, w, h, PANEL);
        self.bingkai(x, y, w, h, LINE);
    }

    fn garis(&mut self, x: i32, y: i32, w: i32, warna: Rgba<u8>) {
        self.isi(x, y, w, 1, warna);
    }
}

fn fill_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, warna: Rgba<u8>) {
    let iw = img.width() as i32;
    let ih = img.height() as i32;
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(iw);
    let y1 = (y + h).min(ih);
    for py in y0..y1 {
        for px in x0..x1 {
            img.put_pixel(px as u32, py as u32, warna);
        }
    }
}

fn stroke_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, warna: Rgba<u8>) {
    fill_rect(img, x, y, w, 1, warna);
    fill_rect(img, x, y + h - 1, w, 1, warna);
    fill_rect(img, x, y, 1, h, warna);
    fill_rect(img, x + w - 1, y, 1, h, warna);
}

fn tinggi_gambar(spek: &GambarStatistik) -> u32 {
    let mut y = Y_SEKSI_AWAL;
    if spek.kosong {
        y += 170 + 32;
    } else {
        y += 36 + 200 + 34;
        y += 36 + 190 + 34;
        let panel_lagu = if spek.lagu_teratas.is_empty() {
            96
        } else {
            20 + spek.lagu_teratas.len() as i32 * 56 + 12
        };
        y += 36 + panel_lagu + 28;
    }
    (y + 62) as u32
}

fn gambar_header(k: &mut Kanvas, spek: &GambarStatistik, bahasa: Bahasa) {
    k.isi(0, 0, GAMBAR_LEBAR as i32, 6, ACCENT);

    // Merek kecil Kaset + nomor bagian.
    k.isi(X0, 46, 6, 18, ACCENT);
    let kepala = format!("KASET // {}", i18n::teks(bahasa, Kunci::Statistik));
    k.teks(JenisFont::Mono, 18.0, X0 + 16, 44, &kepala, ACCENT);

    k.teks_kanan(JenisFont::Mono, 18.0, X1, 44, &spek.tanggal_label, MUTED);

    let judul_w = (LEBAR_ISI - 330) as f32;
    let judul = k.potong(JenisFont::Display, 64.0, &spek.judul, judul_w);
    k.teks(JenisFont::Display, 64.0, X0, 82, &judul, INK);

    // Pill rentang di kanan.
    let pill_w = (k.lebar(JenisFont::Mono, 20.0, &spek.rentang_label) + 34.0).round() as i32;
    let pill_x = X1 - pill_w;
    let pill_y = 92;
    k.isi(pill_x, pill_y, pill_w, 44, PANEL_2);
    k.bingkai(pill_x, pill_y, pill_w, 44, ACCENT);
    k.teks_tengah(
        JenisFont::Mono,
        20.0,
        pill_x + pill_w / 2,
        pill_y + 12,
        &spek.rentang_label,
        ACCENT,
    );

    k.garis(X0, 164, LEBAR_ISI, LINE);
    k.garis(X0, 164, 84, ACCENT);
}

fn gambar_kpi(k: &mut Kanvas, spek: &GambarStatistik) {
    let y = 190;
    let h = 128;
    let celah = 12;
    let kartu_w = (LEBAR_ISI - celah * 4) / 5;
    for (i, item) in spek.kpi.iter().take(5).enumerate() {
        let x = X0 + i as i32 * (kartu_w + celah);
        k.panel(x, y, kartu_w, h);
        k.garis(x, y + h - 1, 46, ACCENT);
        let label = k.potong(JenisFont::Mono, 15.0, &item.label, (kartu_w - 32) as f32);
        k.teks(JenisFont::Mono, 15.0, x + 16, y + 22, &label, MUTED);
        let maks = (kartu_w - 32) as f32;
        let px = if k.lebar(JenisFont::Display, 42.0, &item.nilai) > maks {
            30.0
        } else {
            42.0
        };
        let nilai = k.potong(JenisFont::Display, px, &item.nilai, maks);
        k.teks(JenisFont::Display, px, x + 16, y + 58, &nilai, INK);
    }
}

fn gambar_kepala_seksi(k: &mut Kanvas, y: i32, nomor: &str, label: &str) {
    k.isi(X0, y, 4, 22, ACCENT);
    let teks = format!("{nomor} // {label}");
    k.teks(JenisFont::Mono, 18.0, X0 + 14, y, &teks, ACCENT);
}

fn label_tanggal(tanggal: &str) -> String {
    if tanggal.len() >= 10 {
        format!("{}/{}", &tanggal[8..10], &tanggal[5..7])
    } else {
        tanggal.to_string()
    }
}

fn gambar_harian(k: &mut Kanvas, py: i32, spek: &GambarStatistik, bahasa: Bahasa) {
    k.panel(X0, py, LEBAR_ISI, 200);
    if spek.harian_dibatasi {
        let catatan = i18n::teks(bahasa, Kunci::StatGambarHariTerakhir);
        k.teks_kanan(JenisFont::Mono, 14.0, X1 - 24, py + 14, catatan, MUTED);
    }
    if spek.per_hari.is_empty() {
        let kunci = if spek.kosong {
            Kunci::StatGambarKosong
        } else {
            Kunci::StatGambarTanpaAktivitas
        };
        let pesan = i18n::teks(bahasa, kunci);
        k.teks_tengah(
            JenisFont::Mono,
            20.0,
            X0 + LEBAR_ISI / 2,
            py + 86,
            pesan,
            MUTED,
        );
        return;
    }

    let kiri = X0 + 24;
    let kanan = X1 - 24;
    let area_w = kanan - kiri;
    let atas = py + 42;
    let bawah = py + 166;
    let area_h = bawah - atas;
    let n = spek.per_hari.len() as i32;
    let celah = 4;
    let bar_w = ((area_w - celah * (n - 1)) / n).clamp(2, 56);
    let total_w = n * bar_w + celah * (n - 1);
    let mulai_x = kiri + (area_w - total_w) / 2;
    let maks = spek.per_hari.iter().map(|h| h.total_ms).max().unwrap_or(0);
    let puncak = spek
        .per_hari
        .iter()
        .enumerate()
        .max_by_key(|(_, h)| h.total_ms)
        .map(|(i, _)| i)
        .unwrap_or(0);

    k.garis(kiri, bawah, area_w, LINE);
    let langkah_label = ((n as f32 / 6.0).ceil() as i32).max(1);
    for (i, hari) in spek.per_hari.iter().enumerate() {
        let x = mulai_x + i as i32 * (bar_w + celah);
        let tinggi = if maks > 0 {
            (((hari.total_ms.max(0) as f32 / maks as f32) * area_h as f32).round() as i32)
                .max(if hari.total_ms > 0 { 4 } else { 0 })
        } else {
            0
        };
        if tinggi > 0 {
            let warna = if i == puncak { ACCENT } else { BAR };
            k.isi(x, bawah - tinggi, bar_w, tinggi, warna);
        }
        let label_i = i as i32;
        if label_i % langkah_label == 0 || i + 1 == spek.per_hari.len() {
            let teks = label_tanggal(&hari.tanggal);
            let lw = k.lebar(JenisFont::Mono, 12.0, &teks).round() as i32;
            let lx = (x + (bar_w - lw) / 2).clamp(kiri, kanan - lw);
            k.teks(JenisFont::Mono, 12.0, lx, py + 172, &teks, MUTED);
        }
    }
}

fn gambar_jam(k: &mut Kanvas, py: i32, spek: &GambarStatistik, bahasa: Bahasa) {
    k.panel(X0, py, LEBAR_ISI, 190);
    let kiri = X0 + 24;
    let kanan = X1 - 24;
    let area_w = kanan - kiri;
    let atas = py + 28;
    let bawah = py + 146;
    let area_h = bawah - atas;
    let maks = spek.per_jam.iter().copied().max().unwrap_or(0);
    if maks <= 0 {
        let kunci = if spek.kosong {
            Kunci::StatGambarKosong
        } else {
            Kunci::StatGambarTanpaAktivitas
        };
        let pesan = i18n::teks(bahasa, kunci);
        k.teks_tengah(
            JenisFont::Mono,
            20.0,
            X0 + LEBAR_ISI / 2,
            py + 82,
            pesan,
            MUTED,
        );
        return;
    }

    let n: usize = 24;
    let celah = 4;
    let bar_w = ((area_w - celah * (n as i32 - 1)) / n as i32).max(2);
    let total_w = n as i32 * bar_w + celah * (n as i32 - 1);
    let mulai_x = kiri + (area_w - total_w) / 2;
    let puncak = spek
        .per_jam
        .iter()
        .enumerate()
        .max_by_key(|(i, v)| (**v, std::cmp::Reverse(*i)))
        .map(|(i, _)| i)
        .unwrap_or(0);

    k.garis(kiri, bawah, area_w, LINE);
    for i in 0..n {
        let nilai = spek.per_jam.get(i).copied().unwrap_or(0).max(0);
        let x = mulai_x + i as i32 * (bar_w + celah);
        let tinggi = (((nilai as f32 / maks as f32) * area_h as f32).round() as i32)
            .max(if nilai > 0 { 4 } else { 2 });
        let warna = if i == puncak {
            ACCENT
        } else if nilai > 0 {
            BAR
        } else {
            PANEL_2
        };
        k.isi(x, bawah - tinggi, bar_w, tinggi, warna);
    }
    for jam in [0usize, 6, 12, 18, 23] {
        let teks = format!("{jam:02}");
        let lw = k.lebar(JenisFont::Mono, 12.0, &teks).round() as i32;
        let cx = mulai_x + jam as i32 * (bar_w + celah) + bar_w / 2;
        let lx = (cx - lw / 2).clamp(kiri, kanan - lw);
        k.teks(JenisFont::Mono, 12.0, lx, py + 154, &teks, MUTED);
    }
}

fn gambar_lagu(k: &mut Kanvas, py: i32, spek: &GambarStatistik, bahasa: Bahasa) -> i32 {
    let panel_h = if spek.lagu_teratas.is_empty() {
        96
    } else {
        20 + spek.lagu_teratas.len() as i32 * 56 + 12
    };
    k.panel(X0, py, LEBAR_ISI, panel_h);
    if spek.lagu_teratas.is_empty() {
        let pesan = i18n::teks(bahasa, Kunci::StatGambarKosong);
        k.teks_tengah(
            JenisFont::Mono,
            20.0,
            X0 + LEBAR_ISI / 2,
            py + 36,
            pesan,
            MUTED,
        );
        return panel_h;
    }

    let kiri_teks = X0 + 76;
    let kanan_info = X1 - 24;
    let maks_w = (kanan_info - 108 - kiri_teks) as f32;
    for (i, lagu) in spek.lagu_teratas.iter().enumerate() {
        let row_y = py + 12 + i as i32 * 56;
        if i > 0 {
            k.garis(X0 + 20, row_y, LEBAR_ISI - 40, LINE);
        }
        let rank = format!("{:02}", i + 1);
        k.teks(JenisFont::Mono, 20.0, X0 + 24, row_y + 17, &rank, ACCENT);
        let judul = k.potong(JenisFont::Body, 24.0, &lagu.judul, maks_w);
        k.teks(JenisFont::Body, 24.0, kiri_teks, row_y + 6, &judul, INK);
        let artis = k.potong(JenisFont::Body, 17.0, &lagu.artis, maks_w);
        k.teks(JenisFont::Body, 17.0, kiri_teks, row_y + 31, &artis, MUTED);
        k.teks_kanan(
            JenisFont::Mono,
            20.0,
            kanan_info,
            row_y + 8,
            &lagu.durasi,
            INK,
        );
        k.teks_kanan(
            JenisFont::Mono,
            14.0,
            kanan_info,
            row_y + 33,
            &lagu.putaran,
            MUTED,
        );
    }
    panel_h
}

fn gambar_footer(k: &mut Kanvas, y: i32, bahasa: Bahasa) {
    k.garis(X0, y, LEBAR_ISI, LINE);
    k.isi(X0, y + 20, 6, 14, ACCENT);
    let teks = format!("KASET // {}", i18n::teks(bahasa, Kunci::Statistik));
    k.teks(JenisFont::Mono, 14.0, X0 + 16, y + 20, &teks, MUTED);
}

/// Render ringkasan menjadi PNG (lebar tetap 1080 px, tinggi mengikuti isi).
pub fn render_gambar_png(spek: &GambarStatistik, bahasa: Bahasa) -> AppResult<Vec<u8>> {
    let tinggi = tinggi_gambar(spek).max(620);
    let mut k = Kanvas::baru(GAMBAR_LEBAR, tinggi)?;

    gambar_header(&mut k, spek, bahasa);
    gambar_kpi(&mut k, spek);

    let mut y = Y_SEKSI_AWAL;
    if spek.kosong {
        k.panel(X0, y, LEBAR_ISI, 170);
        let pesan = i18n::teks(bahasa, Kunci::StatGambarKosong);
        k.teks_tengah(
            JenisFont::Mono,
            22.0,
            X0 + LEBAR_ISI / 2,
            y + 74,
            pesan,
            MUTED,
        );
        y += 170 + 32;
    } else {
        gambar_kepala_seksi(
            &mut k,
            y,
            "01",
            i18n::teks(bahasa, Kunci::StatGambarAktivitasHarian),
        );
        gambar_harian(&mut k, y + 36, spek, bahasa);
        y += 36 + 200 + 34;

        gambar_kepala_seksi(
            &mut k,
            y,
            "02",
            i18n::teks(bahasa, Kunci::StatGambarJamSibuk),
        );
        gambar_jam(&mut k, y + 36, spek, bahasa);
        y += 36 + 190 + 34;

        gambar_kepala_seksi(
            &mut k,
            y,
            "03",
            i18n::teks(bahasa, Kunci::StatGambarLaguTeratas),
        );
        let panel_h = gambar_lagu(&mut k, y + 36, spek, bahasa);
        y += 36 + panel_h + 28;
    }
    gambar_footer(&mut k, y, bahasa);

    let mut out = Vec::new();
    DynamicImage::ImageRgba8(k.img)
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| AppError::invalid(format!("gagal encode PNG statistik: {e}")))?;
    Ok(out)
}

/// Hitung + render PNG beserta nama berkas yang disarankan.
pub fn ekspor_png(
    db: &Db,
    rentang: Rentang,
    bahasa: Bahasa,
    offset_menit: i32,
    sekarang_ms: i64,
) -> AppResult<(Vec<u8>, String)> {
    let spek = siapkan(db, rentang, bahasa, offset_menit, sekarang_ms)?;
    let png = render_gambar_png(&spek, bahasa)?;
    Ok((png, spek.nama_berkas))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::stats::{HariSibuk, JamSibuk, LaguTeratas};

    const SEKARANG: i64 = 1_798_156_800_000; // 2026-12-25T00:00:00Z

    fn statistik_contoh() -> Statistik {
        // 40 hari beruntun yang berakhir di hari "sekarang" (2026-12-25).
        let hari_ini = days_from_civil(2026, 12, 25);
        let per_hari: Vec<HariSibuk> = (0..40)
            .map(|i| HariSibuk {
                tanggal: format_tanggal_iso(hari_ini - i),
                total_ms: (40 - i) * 60_000,
            })
            .collect();
        let per_jam: Vec<JamSibuk> = (0..24)
            .map(|jam| JamSibuk {
                jam,
                total_ms: if jam == 20 {
                    900_000
                } else {
                    i64::from(jam) * 1_000
                },
            })
            .collect();
        let lagu_teratas: Vec<LaguTeratas> = (1..=15)
            .map(|i| LaguTeratas {
                video_id: format!("vid{i}"),
                judul: format!("Judul Lagu {i}"),
                artis: format!("Artis {i}"),
                total_ms: i64::from(i) * 120_000,
                putaran: i64::from(i),
            })
            .collect();
        Statistik {
            total_ms: 12 * 3_600_000 + 34 * 60_000,
            total_putaran: 87,
            total_lagu_unik: 45,
            total_artis_unik: 23,
            streak_hari: 6,
            lagu_teratas,
            artis_teratas: Vec::new(),
            per_jam,
            per_hari,
            event_rows: 1234,
        }
    }

    fn statistik_kosong() -> Statistik {
        Statistik {
            total_ms: 0,
            total_putaran: 0,
            total_lagu_unik: 0,
            total_artis_unik: 0,
            streak_hari: 0,
            lagu_teratas: Vec::new(),
            artis_teratas: Vec::new(),
            per_jam: Vec::new(),
            per_hari: Vec::new(),
            event_rows: 0,
        }
    }

    #[test]
    fn tanggal_lokal_dan_nama_berkas() {
        assert_eq!(tanggal_lokal(SEKARANG, 0), (2026, 12, 25));
        assert_eq!(tanggal_lokal(SEKARANG, 7 * 60), (2026, 12, 25));
        assert_eq!(tanggal_lokal(SEKARANG, -8 * 60), (2026, 12, 24));
        assert_eq!(tanggal_lokal(0, 0), (1970, 1, 1));
        for (y, m, d) in [(2024, 2, 29), (2026, 12, 25), (2000, 1, 1), (1999, 12, 31)] {
            assert_eq!(
                civil_from_days(days_from_civil(y, m, d)),
                (y, m, d),
                "roundtrip {y}-{m}-{d}"
            );
        }
        assert_eq!(
            parse_tanggal_iso("2026-12-25"),
            Some(days_from_civil(2026, 12, 25))
        );
        assert_eq!(parse_tanggal_iso("2026-13-01"), None);
        assert_eq!(parse_tanggal_iso("2026-12"), None);
        assert_eq!(
            format_tanggal_iso(days_from_civil(2026, 1, 5)),
            "2026-01-05"
        );
        assert_eq!(
            format_tanggal_lokal(2026, 12, 25, Bahasa::Id),
            "25 DESEMBER 2026"
        );
        assert_eq!(
            format_tanggal_lokal(2026, 12, 25, Bahasa::En),
            "DECEMBER 25, 2026"
        );
        // Nama berkas mengikuti bahasa aplikasi (ID vs EN) dan dikunci tes.
        for (rentang, slug) in [
            (Rentang::Hari, "24jam"),
            (Rentang::Minggu, "minggu"),
            (Rentang::Bulan, "bulan"),
            (Rentang::Tahun, "tahun"),
            (Rentang::Semua, "semua"),
        ] {
            assert_eq!(
                nama_berkas(rentang, Bahasa::Id, 0, SEKARANG),
                format!("Kaset-Stats-{slug}-2026-12-25.png")
            );
        }
        for (rentang, slug) in [
            (Rentang::Hari, "24h"),
            (Rentang::Minggu, "week"),
            (Rentang::Bulan, "month"),
            (Rentang::Tahun, "year"),
            (Rentang::Semua, "all"),
        ] {
            assert_eq!(
                nama_berkas(rentang, Bahasa::En, 0, SEKARANG),
                format!("Kaset-Stats-{slug}-2026-12-25.png")
            );
        }
        // Tanggal tetap mengikuti zona waktu lokal, bukan bahasa.
        assert_eq!(
            nama_berkas(Rentang::Hari, Bahasa::En, 7 * 60, SEKARANG),
            "Kaset-Stats-24h-2026-12-25.png"
        );
        assert_eq!(
            nama_berkas(Rentang::Semua, Bahasa::Id, -8 * 60, SEKARANG),
            "Kaset-Stats-semua-2026-12-24.png"
        );
    }

    #[test]
    fn bangun_kpi_dan_batas_data() {
        let st = statistik_contoh();
        let id = bangun(&st, Rentang::Semua, Bahasa::Id, 7 * 60, SEKARANG);
        assert!(!id.kosong);
        assert_eq!(id.judul, "JEJAK MENDENGAR");
        assert_eq!(id.rentang_label, "SEMUA WAKTU");
        assert_eq!(id.tanggal_label, "25 DESEMBER 2026");
        assert_eq!(id.kpi.len(), 5);
        assert_eq!(id.kpi[0].label, "TOTAL WAKTU");
        assert_eq!(id.kpi[0].nilai, "12j 34m");
        assert_eq!(id.kpi[1].nilai, "87");
        // Riwayat panjang dibatasi 30 hari kalender terakhir, lagu dibatasi 10.
        assert_eq!(id.per_hari.len(), MAKS_HARI);
        assert_eq!(id.per_hari[0].tanggal, "2026-11-26");
        assert_eq!(id.per_hari[MAKS_HARI - 1].tanggal, "2026-12-25");
        assert_eq!(id.per_hari[MAKS_HARI - 1].total_ms, 40 * 60_000);
        assert!(id.harian_dibatasi);
        assert_eq!(id.lagu_teratas.len(), MAKS_LAGU);
        assert_eq!(id.lagu_teratas[0].judul, "Judul Lagu 1");
        assert_eq!(id.lagu_teratas[0].putaran, "1 putaran");
        assert_eq!(id.per_jam.len(), 24);
        assert_eq!(id.per_jam[20], 900_000);

        let en = bangun(&st, Rentang::Minggu, Bahasa::En, 0, SEKARANG);
        assert_eq!(en.judul, "LISTENING TRAIL");
        assert_eq!(en.rentang_label, "7 DAYS");
        assert_eq!(en.tanggal_label, "DECEMBER 25, 2026");
        assert_eq!(en.kpi[0].label, "TOTAL TIME");
        assert_eq!(en.kpi[0].nilai, "12h 34m");
        assert_eq!(en.lagu_teratas[0].putaran, "1 play");

        let hari = bangun(&st, Rentang::Hari, Bahasa::Id, 0, SEKARANG);
        assert_eq!(hari.nama_berkas, "Kaset-Stats-24jam-2026-12-25.png");
    }

    #[test]
    fn bangun_kosong_termasuk_rekaman_mati() {
        let kosong = statistik_kosong();
        let spek = bangun(&kosong, Rentang::Bulan, Bahasa::Id, 0, SEKARANG);
        assert!(spek.kosong);
        assert!(spek.per_hari.is_empty());
        assert!(spek.lagu_teratas.is_empty());
        assert_eq!(spek.per_jam.len(), 24);
        assert!(spek
            .kpi
            .iter()
            .all(|k| k.nilai == "0" || k.nilai == "0m 0dtk"));
    }

    #[test]
    fn jendela_harian_isi_hari_kosong_dan_pangkas_kiri() {
        let base = days_from_civil(2026, 12, 25);
        let mut st = statistik_contoh();
        st.per_hari = vec![
            HariSibuk {
                tanggal: format_tanggal_iso(base - 5),
                total_ms: 300_000,
            },
            HariSibuk {
                tanggal: format_tanggal_iso(base - 2),
                total_ms: 900_000,
            },
            HariSibuk {
                tanggal: format_tanggal_iso(base),
                total_ms: 600_000,
            },
        ];
        // Tanggal rusak diabaikan, bukan membuat panic.
        st.per_hari.push(HariSibuk {
            tanggal: "bukan-tanggal".into(),
            total_ms: 123,
        });
        let spek = bangun(&st, Rentang::Minggu, Bahasa::Id, 0, SEKARANG);
        assert_eq!(spek.per_hari.len(), 6);
        assert_eq!(spek.per_hari[0].tanggal, "2026-12-20");
        assert_eq!(spek.per_hari[0].total_ms, 300_000);
        assert_eq!(spek.per_hari[1].total_ms, 0);
        assert_eq!(spek.per_hari[3].total_ms, 900_000);
        assert_eq!(spek.per_hari[4].total_ms, 0);
        assert_eq!(spek.per_hari[5].total_ms, 600_000);
        assert!(!spek.harian_dibatasi);
    }

    #[test]
    fn riwayat_lama_di_luar_30_hari_tetap_bergambar() {
        let base = days_from_civil(2026, 12, 25);
        let mut st = statistik_contoh();
        st.per_hari = vec![HariSibuk {
            tanggal: format_tanggal_iso(base - 45),
            total_ms: 1_200_000,
        }];
        st.per_jam = Vec::new();
        let spek = bangun(&st, Rentang::Semua, Bahasa::Id, 0, SEKARANG);
        assert!(!spek.kosong);
        assert!(spek.per_hari.is_empty());
        assert!(!spek.harian_dibatasi);
        assert!(spek.per_jam.iter().all(|v| *v == 0));
        let png = render_gambar_png(&spek, Bahasa::Id).unwrap();
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!(img.width(), GAMBAR_LEBAR);
        // KPI tetap terisi walau grafik kosong.
        assert_eq!(spek.kpi[0].nilai, "12j 34m");
    }

    #[test]
    fn potong_teks_panjang_dan_aksara_campur() {
        let display = FontRef::try_from_slice(FONT_DISPLAY_BYTES).unwrap();
        let body = FontRef::try_from_slice(FONT_BODY_BYTES).unwrap();
        let fallbacks = load_fallback_fonts();
        let panjang =
            "Ini adalah judul lagu yang benar-benar sangat panjang sekali sampai tidak muat";
        let out = potong_teks(&display, &fallbacks, 30.0, panjang, 260.0);
        assert!(out.ends_with("..."));
        assert!(measure_text(&display, &fallbacks, 30.0, &out) <= 260.5);
        assert!(out.chars().count() < panjang.chars().count());

        let pendek = "Pendek";
        assert_eq!(
            potong_teks(&display, &fallbacks, 30.0, pendek, 260.0),
            pendek
        );

        // Teks aksara campur tanpa spasi tidak boleh merusak batas lebar.
        let campur = "日本語のタイトル한국어제목Café🎵🌙🔥".repeat(4);
        let out2 = potong_teks(&body, &fallbacks, 24.0, &campur, 240.0);
        assert!(out2.ends_with("..."));
        assert!(!out2.is_empty());
    }

    #[test]
    fn render_png_lebar_1080_dan_isi() {
        let st = statistik_contoh();
        let spek = bangun(&st, Rentang::Semua, Bahasa::Id, 0, SEKARANG);
        let png = render_gambar_png(&spek, Bahasa::Id).unwrap();
        assert!(png.len() > 10_000);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!(img.width(), GAMBAR_LEBAR);
        assert!(img.height() > 1000 && img.height() < 2000);

        let kosong = bangun(&statistik_kosong(), Rentang::Hari, Bahasa::En, 0, SEKARANG);
        let png_kosong = render_gambar_png(&kosong, Bahasa::En).unwrap();
        assert!(!png_kosong.is_empty());
        let img_kosong = image::load_from_memory(&png_kosong).unwrap();
        assert_eq!(img_kosong.width(), GAMBAR_LEBAR);
        assert!(img_kosong.height() < img.height());
        assert!(img_kosong.height() >= 620);
    }

    #[test]
    fn render_png_judul_panjang_cjk_korea_aksen_emoji() {
        let mut st = statistik_contoh();
        let judul = "日本語の曲名 한글 제목 Café naïve résumé 🎵🌙🔥 ".repeat(8);
        st.lagu_teratas[0].judul = judul.clone();
        st.lagu_teratas[0].artis = "アーティスト 아티스트 İstanbul 🎧".repeat(4);
        st.lagu_teratas[1].judul = "Lagu pendek".into();
        let spek = bangun(&st, Rentang::Tahun, Bahasa::Id, 0, SEKARANG);
        let png = render_gambar_png(&spek, Bahasa::Id).unwrap();
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!(img.width(), GAMBAR_LEBAR);
        assert!(png.len() > 10_000);
    }

    #[test]
    fn glyph_tidak_dikenal_dilewati_tanpa_kotak() {
        // U+10FFFF tidak ada di font mana pun: tidak boleh menggambar apa pun
        // (bukan kotak `.notdef`), hanya maju ruang kosong.
        let mut polos = Kanvas::baru(240, 80).unwrap();
        polos.teks(JenisFont::Body, 36.0, 12, 12, "A", INK);
        let mut asing = Kanvas::baru(240, 80).unwrap();
        asing.teks(JenisFont::Body, 36.0, 12, 12, "A\u{10FFFF}", INK);
        assert_eq!(polos.img.as_raw(), asing.img.as_raw());

        let mut kosong = Kanvas::baru(240, 80).unwrap();
        kosong.teks(JenisFont::Body, 36.0, 12, 12, "\u{10FFFF}", INK);
        let latar = Kanvas::baru(240, 80).unwrap();
        assert_eq!(kosong.img.as_raw(), latar.img.as_raw());
    }

    #[test]
    fn format_durasi_id_dan_en_mengikuti_layar() {
        let kasus = [
            (0_i64, "0m 0dtk", "0m 0s"),
            (25_000, "0m 25dtk", "0m 25s"),
            (59_000, "0m 59dtk", "0m 59s"),
            (60_000, "1m 0dtk", "1m 0s"),
            (61_000, "1m 1dtk", "1m 1s"),
            // 3 menit 5 detik: tanpa padding nol, sama seperti layar aplikasi.
            (185_000, "3m 5dtk", "3m 5s"),
            (3_599_000, "59m 59dtk", "59m 59s"),
            (3_600_000, "1j 0m", "1h 0m"),
            // Lebih dari satu jam: detik dilepas, menit tanpa padding nol.
            (3_725_000, "1j 2m", "1h 2m"),
            (7_325_000, "2j 2m", "2h 2m"),
        ];
        for (ms, id, en) in kasus {
            assert_eq!(format_durasi(ms, Bahasa::Id), id, "ID {ms} ms");
            assert_eq!(format_durasi(ms, Bahasa::En), en, "EN {ms} ms");
        }
        // Nilai negatif dijepit ke nol, tetap menampilkan detik.
        assert_eq!(format_durasi(-5_000, Bahasa::Id), "0m 0dtk");
        assert_eq!(format_durasi(-5_000, Bahasa::En), "0m 0s");
    }

    #[test]
    fn nama_berkas_bangun_mengikuti_bahasa() {
        let st = statistik_contoh();
        let id = bangun(&st, Rentang::Minggu, Bahasa::Id, 0, SEKARANG);
        let en = bangun(&st, Rentang::Minggu, Bahasa::En, 0, SEKARANG);
        assert_eq!(id.nama_berkas, "Kaset-Stats-minggu-2026-12-25.png");
        assert_eq!(en.nama_berkas, "Kaset-Stats-week-2026-12-25.png");
    }

    #[test]
    fn pesan_galeri_statistik_id_dan_en() {
        assert_eq!(
            pesan_tersimpan_galeri(Bahasa::Id, "Kaset-Stats-semua-2026-12-25.png"),
            "Disimpan ke Galeri: Kaset-Stats-semua-2026-12-25.png"
        );
        assert_eq!(
            pesan_tersimpan_galeri(Bahasa::En, "Kaset-Stats-all-2026-12-25.png"),
            "Saved to Gallery: Kaset-Stats-all-2026-12-25.png"
        );
        assert_eq!(
            pesan_gagal_simpan_galeri(Bahasa::Id, "   "),
            "Gagal menyimpan ke Galeri"
        );
        assert_eq!(
            pesan_gagal_simpan_galeri(Bahasa::Id, " penyimpanan penuh "),
            "Gagal menyimpan ke Galeri: penyimpanan penuh"
        );
        assert_eq!(
            pesan_gagal_simpan_galeri(Bahasa::En, ""),
            "Failed to save to Gallery"
        );
        assert_eq!(
            pesan_gagal_simpan_galeri(Bahasa::En, "provider menolak"),
            "Failed to save to Gallery: provider menolak"
        );
        // Nama berkas dari core tidak pernah diberi awalan tambahan.
        let st = statistik_contoh();
        let spek = bangun(&st, Rentang::Hari, Bahasa::Id, 0, SEKARANG);
        assert_eq!(spek.nama_berkas, "Kaset-Stats-24jam-2026-12-25.png");
        assert!(pesan_tersimpan_galeri(Bahasa::Id, &spek.nama_berkas)
            .ends_with(": Kaset-Stats-24jam-2026-12-25.png"));
    }
}
