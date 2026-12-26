//! Permukaan FFI v1.3.0 Batch 2: preferensi audio engine, preset EQ, loudness
//! per lagu, dan PCM suara mekanik dek.
//!
//! Aturan (preset, custom, persistensi) tetap di `kaset-core::audio_dsp`.
//! Pemrosesan sampel ada di Kotlin (`audio/KasetDsp.kt`).

use super::*;

use kaset_core::audio_dsp::{self, AudioSettings, PRESET};
use kaset_core::audio_transisi::{self, ModeTransisi};
use kaset_core::deck_sfx::{self, SfxDek};

/// Laju PCM suara mekanik dek (dipakai `DeckSfx.kt`).
const SFX_RATE: u32 = 44_100;

/// Preferensi audio yang sedang berlaku.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AndroidAudioSettings {
    pub normalize: bool,
    pub eq_enabled: bool,
    /// `flat` | `tape_warmth` | … | `custom`.
    pub preset: String,
    /// Posisi slider (10 nilai dB).
    pub bands: Vec<f32>,
    /// Gain yang harus diterapkan (nol semua saat EQ mati).
    pub effective_bands: Vec<f32>,
    pub deck_sfx: bool,
    /// `off` | `gapless` | `crossfade`.
    pub transition_mode: String,
    /// Durasi crossfade `1..=12` detik.
    pub crossfade_secs: u32,
}

/// Satu preset EQ bawaan.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AndroidEqPreset {
    pub code: String,
    pub label: String,
}

fn peta_audio(s: &AudioSettings) -> AndroidAudioSettings {
    AndroidAudioSettings {
        normalize: s.normalisasi,
        eq_enabled: s.eq.enabled,
        preset: s.eq.preset.clone(),
        bands: s.eq.bands.to_vec(),
        effective_bands: s.eq.gain_efektif().to_vec(),
        deck_sfx: s.deck_sfx,
        transition_mode: s.transisi.kode().to_string(),
        crossfade_secs: u32::from(s.crossfade_dtk),
    }
}

impl KasetCoreHandle {
    fn ubah_audio(
        &self,
        f: impl FnOnce(&mut AudioSettings),
    ) -> Result<AndroidAudioSettings, FfiError> {
        let mut s = audio_dsp::muat(&self.state.db);
        f(&mut s);
        audio_dsp::simpan(&self.state.db, &s).map_err(FfiError::from)?;
        Ok(peta_audio(&s))
    }
}

#[uniffi::export]
impl KasetCoreHandle {
    pub fn audio_settings(&self) -> AndroidAudioSettings {
        peta_audio(&audio_dsp::muat(&self.state.db))
    }

    /// Preset bawaan sesuai urutan tampil (`custom` tidak termasuk).
    pub fn audio_eq_presets(&self) -> Vec<AndroidEqPreset> {
        PRESET
            .iter()
            .map(|p| AndroidEqPreset {
                code: p.kode.to_string(),
                label: p.label.to_string(),
            })
            .collect()
    }

    pub fn audio_set_normalize(&self, on: bool) -> Result<AndroidAudioSettings, FfiError> {
        self.ubah_audio(|s| s.normalisasi = on)
    }

    pub fn audio_set_eq_enabled(&self, on: bool) -> Result<AndroidAudioSettings, FfiError> {
        self.ubah_audio(|s| s.eq.enabled = on)
    }

    pub fn audio_select_preset(&self, code: String) -> Result<AndroidAudioSettings, FfiError> {
        self.ubah_audio(|s| s.eq.pilih_preset(&code))
    }

    pub fn audio_set_band(
        &self,
        index: u32,
        gain_db: f32,
    ) -> Result<AndroidAudioSettings, FfiError> {
        self.ubah_audio(|s| s.eq.atur_band(index as usize, gain_db))
    }

    pub fn audio_reset_eq(&self) -> Result<AndroidAudioSettings, FfiError> {
        self.ubah_audio(|s| s.eq.reset())
    }

    pub fn audio_set_deck_sfx(&self, on: bool) -> Result<AndroidAudioSettings, FfiError> {
        self.ubah_audio(|s| s.deck_sfx = on)
    }

    /// `off` | `gapless` | `crossfade`; kode lain diabaikan.
    pub fn audio_set_transition_mode(
        &self,
        mode: String,
    ) -> Result<AndroidAudioSettings, FfiError> {
        self.ubah_audio(|s| {
            if let Some(m) = ModeTransisi::dari_kode(&mode) {
                s.transisi = m;
            }
        })
    }

    /// Dijepit ke `1..=12` detik.
    pub fn audio_set_crossfade_secs(&self, secs: u32) -> Result<AndroidAudioSettings, FfiError> {
        self.ubah_audio(|s| s.crossfade_dtk = audio_transisi::jepit_crossfade(secs))
    }

    /// Durasi transisi (ms) yang boleh dipakai untuk `lagu aktif → berikutnya`
    /// menurut setelan tersimpan; `0` = tanpa fade (mode lain / lagu pendek).
    pub fn audio_fade_ms(&self, current_duration_ms: u64, next_duration_ms: u64) -> u64 {
        let s = audio_dsp::muat(&self.state.db);
        audio_transisi::fade_ms(
            s.transisi,
            s.crossfade_dtk,
            current_duration_ms,
            next_duration_ms,
        )
    }

    /// `loudnessDb` tersimpan untuk satu lagu (dipakai file offline).
    pub fn audio_loudness_db(&self, video_id: String) -> Option<f32> {
        kaset_core::db::loudness::ambil(&self.state.db, video_id.trim())
            .ok()
            .flatten()
    }

    /// PCM 16-bit mono 44.1 kHz; `kind` = `play` | `skip` | `open` | `close`.
    /// Kode tak dikenal menghasilkan data kosong.
    pub fn deck_sfx_pcm(&self, kind: String) -> Vec<u8> {
        SfxDek::dari_kode(&kind)
            .map(|j| deck_sfx::sintesis_pcm16(j, SFX_RATE))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_slider_dan_sfx_lewat_ffi() {
        let _kunci = crate::uji::kunci_data();
        let dir = std::env::temp_dir().join(format!("kaset-ffi-audio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let h = KasetCoreHandle::init(dir.to_string_lossy().into_owned()).unwrap();

        let awal = h.audio_settings();
        assert!(awal.normalize && !awal.eq_enabled && !awal.deck_sfx);
        assert_eq!(awal.preset, "flat");
        assert_eq!(h.audio_eq_presets().len(), PRESET.len());

        let tape = h.audio_select_preset("tape_warmth".into()).unwrap();
        assert!(tape.eq_enabled);
        assert_eq!(tape.bands, tape.effective_bands);
        let mati = h.audio_set_eq_enabled(false).unwrap();
        assert_eq!(mati.effective_bands, vec![0.0; 10]);

        let custom = h.audio_set_band(3, 40.0).unwrap();
        assert_eq!((custom.preset.as_str(), custom.bands[3]), ("custom", 12.0));
        assert_eq!(h.audio_reset_eq().unwrap().preset, "flat");
        assert!(h.audio_set_deck_sfx(true).unwrap().deck_sfx);
        assert!(!h.audio_set_normalize(false).unwrap().normalize);
        assert_eq!(h.audio_settings().preset, "flat");

        let awal = h.audio_settings();
        assert_eq!(
            (awal.transition_mode.as_str(), awal.crossfade_secs),
            ("gapless", 4)
        );
        assert_eq!(h.audio_fade_ms(200_000, 200_000), 0);
        h.audio_set_transition_mode("crossfade".into()).unwrap();
        assert_eq!(h.audio_set_crossfade_secs(50).unwrap().crossfade_secs, 12);
        assert_eq!(h.audio_fade_ms(200_000, 200_000), 12_000);
        assert_eq!(h.audio_fade_ms(200_000, 20_000), 0);
        let tetap = h.audio_set_transition_mode("aneh".into()).unwrap();
        assert_eq!(tetap.transition_mode, "crossfade");

        assert_eq!(h.audio_loudness_db("tidak-ada".into()), None);
        assert!(!h.deck_sfx_pcm("play".into()).is_empty());
        assert!(h.deck_sfx_pcm("x".into()).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
