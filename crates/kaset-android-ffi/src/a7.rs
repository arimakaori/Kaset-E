//! Permukaan FFI A7: statistik mendengar, bahasa ID/EN, cek update APK,
//! profil/avatar lokal, dan diagnostik.
//!
//! Semua logika tetap di `kaset-core`; modul ini hanya memetakan record dan
//! menjalankan future core lewat runtime handle.

use super::*;

use kaset_core::db::listen::{self, ListenEventSync};
use kaset_core::db::stats::{self, Rentang, Statistik};
use kaset_core::i18n::{self, Bahasa};
use kaset_core::pembaruan_rilis::{self, Platform};

/// Pengaturan nama profil lokal.
const KEY_NAMA_PROFIL: &str = "profil_nama";
/// Nama berkas avatar lokal di direktori data aplikasi.
const AVATAR_FILE: &str = "profil_avatar.jpg";

// ---------------------------------------------------------------- statistik

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidTopTrack {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub total_ms: i64,
    pub putaran: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidTopArtist {
    pub artist: String,
    pub total_ms: i64,
    pub putaran: i64,
    pub jumlah_lagu: i64,
}

/// Satu sel heatmap. `tanggal` = `YYYY-MM-DD` lokal.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidHeatCell {
    pub tanggal: String,
    pub total_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidListeningStats {
    pub range: String,
    pub total_ms: i64,
    pub total_putaran: i64,
    pub lagu_unik: i64,
    pub artis_unik: i64,
    pub streak_hari: i64,
    pub hari_teraktif: Option<String>,
    pub rata_harian_ms: i64,
    pub heatmap: Vec<AndroidHeatCell>,
    /// 24 entri, indeks = jam lokal 0..23.
    pub per_jam: Vec<i64>,
    pub top_lagu: Vec<AndroidTopTrack>,
    pub top_artis: Vec<AndroidTopArtist>,
    pub event_rows: i64,
}

/// Gambar statistik PNG (lebar 1080 px) siap tulis/bagikan.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidStatsPng {
    /// Nama berkas yang disarankan, mis. `Kaset-Stats-semua-2026-12-25.png`.
    pub file_name: String,
    /// Isi berkas PNG.
    pub bytes: Vec<u8>,
}

/// Rekap mendengar untuk satu bulan kalender lokal (`YYYY-MM`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MonthlyRecapDto {
    pub periode: String,
    pub total_ms: i64,
    pub jumlah_putar: i64,
    pub lagu_unik: i64,
    pub artis_unik: i64,
    pub hari_aktif: i64,
    pub hari_teraktif: Option<String>,
    pub hari_teraktif_ms: i64,
    pub jam_puncak: Option<u8>,
    pub distribusi_jam: Vec<i64>,
    pub sedang_berjalan: bool,
    pub kode_pita: String,
    pub tier_pita_kode: String,
    pub tier_pita_label: String,
    pub persona_kode: String,
    pub persona_judul: String,
    pub persona_subjudul: String,
    pub top_lagu: Vec<AndroidTopTrack>,
    pub top_artis: Vec<AndroidTopArtist>,
    pub delta_total_ms_persen: Option<f32>,
}

/// Remote config untuk banner Arsip Pita Bulanan (dibaca dari cache lokal `settings`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecapRemoteConfigDto {
    pub banner_enabled: bool,
    pub featured_month: Option<String>,
    pub banner_title: String,
    pub banner_subtitle: String,
}

/// `today/week/month/year/all` (ID juga diterima).
fn rentang_dari_str(s: &str) -> Rentang {
    match s.trim().to_ascii_lowercase().as_str() {
        "today" | "hari" | "hariini" | "hari_ini" => Rentang::Hari,
        "week" | "minggu" => Rentang::Minggu,
        "month" | "bulan" => Rentang::Bulan,
        "year" | "tahun" => Rentang::Tahun,
        _ => Rentang::Semua,
    }
}

fn kode_rentang(r: Rentang) -> &'static str {
    match r {
        Rentang::Hari => "today",
        Rentang::Minggu => "week",
        Rentang::Bulan => "month",
        Rentang::Tahun => "year",
        Rentang::Semua => "all",
    }
}

fn peta_statistik(rentang: Rentang, st: Statistik) -> AndroidListeningStats {
    let hari_teraktif = st
        .per_hari
        .iter()
        .max_by_key(|h| h.total_ms)
        .map(|h| h.tanggal.clone());
    let rata_harian_ms = if st.per_hari.is_empty() {
        0
    } else {
        st.total_ms / st.per_hari.len() as i64
    };
    AndroidListeningStats {
        range: kode_rentang(rentang).into(),
        total_ms: st.total_ms,
        total_putaran: st.total_putaran,
        lagu_unik: st.total_lagu_unik,
        artis_unik: st.total_artis_unik,
        streak_hari: st.streak_hari,
        hari_teraktif,
        rata_harian_ms,
        heatmap: st
            .per_hari
            .iter()
            .map(|h| AndroidHeatCell {
                tanggal: h.tanggal.clone(),
                total_ms: h.total_ms,
            })
            .collect(),
        per_jam: st.per_jam.iter().map(|j| j.total_ms).collect(),
        top_lagu: st
            .lagu_teratas
            .iter()
            .map(|l| AndroidTopTrack {
                video_id: l.video_id.clone(),
                title: l.judul.clone(),
                artist: l.artis.clone(),
                total_ms: l.total_ms,
                putaran: l.putaran,
            })
            .collect(),
        top_artis: st
            .artis_teratas
            .iter()
            .map(|a| AndroidTopArtist {
                artist: a.artis.clone(),
                total_ms: a.total_ms,
                putaran: a.putaran,
                jumlah_lagu: a.jumlah_lagu,
            })
            .collect(),
        event_rows: st.event_rows,
    }
}

// ------------------------------------------------------------------- bahasa

// -------------------------------------------------------------- cek update

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidReleaseCheck {
    pub current_version: String,
    pub latest_version: String,
    pub available: bool,
    pub notes: String,
    pub release_url: String,
    pub asset_url: Option<String>,
    pub checksum_url: Option<String>,
    pub checksum_available: bool,
    pub asset_size: Option<u64>,
    pub published_at: Option<String>,
}

// ------------------------------------------------------------------- profil

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidProfileInfo {
    pub name: String,
    pub email: Option<String>,
    /// `file://` avatar lokal, atau `None` bila belum ada.
    pub avatar_url: Option<String>,
}

// ------------------------------------------------------------- diagnostik

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidDiagnostics {
    pub playlists: i64,
    pub tracks: i64,
    pub favorites: i64,
    pub history: i64,
    pub core_version: String,
    pub db_path: String,
    pub db_size_bytes: u64,
    pub catalog_live: bool,
    pub last_catalog_error: Option<String>,
    pub last_resolver_error: Option<String>,
}

fn peta_rilis(info: pembaruan_rilis::InfoPembaruan) -> AndroidReleaseCheck {
    let aset = info.aset.clone();
    let checksum = info.checksum.clone();
    AndroidReleaseCheck {
        current_version: info.versi_sekarang,
        latest_version: info.versi_terbaru,
        available: info.tersedia,
        notes: info.catatan,
        release_url: info.halaman_rilis,
        asset_url: aset.as_ref().map(|a| a.browser_download_url.clone()),
        checksum_url: checksum.as_ref().map(|c| c.browser_download_url.clone()),
        checksum_available: checksum.is_some(),
        asset_size: aset.and_then(|a| a.size),
        published_at: info.diterbitkan,
    }
}

fn avatar_path(h: &KasetCoreHandle) -> std::path::PathBuf {
    h.state.data_dir.join(AVATAR_FILE)
}

#[uniffi::export]
impl KasetCoreHandle {
    // ---------------------------------------------------------- statistik A7

    /// Statistik mendengar untuk satu rentang. Offset zona waktu dihitung di
    /// Rust (bukan Kotlin) supaya bucket hari/jam konsisten dengan desktop.
    pub fn get_listening_stats(&self, range: String) -> Result<AndroidListeningStats, FfiError> {
        let rentang = rentang_dari_str(&range);
        let ofset = chrono::Local::now().offset().local_minus_utc() / 60;
        let st = stats::hitung(
            &self.state.db,
            rentang,
            ofset,
            kaset_core::clock::trusted_now_ms(&self.state.db),
            10,
        )
        .map_err(FfiError::from)?;
        Ok(peta_statistik(rentang, st))
    }

    /// Render gambar ringkasan statistik (PNG 1080 px, tema gelap Kaset) untuk
    /// satu rentang waktu. Bahasa `id`/`en` menentukan label dan nama berkas.
    pub fn export_stats_png(
        &self,
        range: String,
        lang: String,
    ) -> Result<AndroidStatsPng, FfiError> {
        let rentang = rentang_dari_str(&range);
        let bahasa = Bahasa::dari_str(&lang);
        let ofset = chrono::Local::now().offset().local_minus_utc() / 60;
        let sekarang_ms = kaset_core::clock::trusted_now_ms(&self.state.db);
        let (bytes, file_name) = kaset_core::statistik_gambar::ekspor_png(
            &self.state.db,
            rentang,
            bahasa,
            ofset,
            sekarang_ms,
        )
        .map_err(FfiError::from)?;
        Ok(AndroidStatsPng { file_name, bytes })
    }

    /// Pesan snackbar setelah gambar statistik berhasil disimpan ke Galeri.
    /// Format lengkap (termasuk nama berkas) disusun di `kaset-core`.
    pub fn format_pesan_stats_tersimpan(&self, nama_berkas: String) -> String {
        let bahasa = i18n::muat(&self.state.db);
        kaset_core::statistik_gambar::pesan_tersimpan_galeri(bahasa, &nama_berkas)
    }

    /// Pesan galat saat gambar statistik gagal disimpan ke Galeri.
    pub fn format_pesan_stats_gagal_simpan(&self, alasan: String) -> String {
        let bahasa = i18n::muat(&self.state.db);
        kaset_core::statistik_gambar::pesan_gagal_simpan_galeri(bahasa, &alasan)
    }

    /// Ekspor seluruh event mendengar (maks 2000 terbaru) ke JSON.
    pub fn export_stats_json(&self) -> Result<String, FfiError> {
        let ev = listen::ekspor_event(&self.state.db, 2000).map_err(FfiError::from)?;
        serde_json::to_string_pretty(&ev).map_err(|e| FfiError::baru(e.to_string()))
    }

    /// Impor event JSON; mengembalikan jumlah event yang benar-benar masuk.
    pub fn import_stats_json(&self, json_content: String) -> Result<u32, FfiError> {
        let ev: Vec<ListenEventSync> = serde_json::from_str(&json_content)
            .map_err(|e| FfiError::baru(format!("JSON statistik tidak valid: {e}")))?;
        let n = listen::impor_event(&self.state.db, &ev).map_err(FfiError::from)?;
        Ok(n as u32)
    }

    /// Hapus semua event statistik. Mengembalikan jumlah baris terhapus.
    pub fn reset_listening_stats(&self) -> Result<u32, FfiError> {
        let n = listen::hapus_semua(&self.state.db).map_err(FfiError::from)?;
        Ok(n as u32)
    }

    /// Daftar bulan kalender lokal `"YYYY-MM"` (urut terbaru ke terlama) yang
    /// memiliki data valid di `listen_events`.
    pub fn daftar_bulan_arsip(&self) -> Result<Vec<String>, FfiError> {
        let tz_offset_ms = i64::from(chrono::Local::now().offset().local_minus_utc()) * 1_000;
        let sekarang_ms = kaset_core::clock::trusted_now_ms(&self.state.db);
        stats::daftar_bulan_arsip(&self.state.db, tz_offset_ms, sekarang_ms).map_err(FfiError::from)
    }

    /// Hitung rekap mendengar untuk satu bulan kalender lokal (`tahun`, `bulan` 1..=12).
    pub fn rekap_bulanan(&self, tahun: i32, bulan: u32) -> Result<MonthlyRecapDto, FfiError> {
        let tz_offset_ms = i64::from(chrono::Local::now().offset().local_minus_utc()) * 1_000;
        let sekarang_ms = kaset_core::clock::trusted_now_ms(&self.state.db);
        let r =
            stats::hitung_rekap_bulanan(&self.state.db, tahun, bulan, tz_offset_ms, sekarang_ms)
                .map_err(FfiError::from)?;
        Ok(MonthlyRecapDto {
            periode: r.periode,
            total_ms: r.total_ms,
            jumlah_putar: r.jumlah_putar,
            lagu_unik: r.lagu_unik,
            artis_unik: r.artis_unik,
            hari_aktif: r.hari_aktif,
            hari_teraktif: r.hari_teraktif,
            hari_teraktif_ms: r.hari_teraktif_ms,
            jam_puncak: r.jam_puncak,
            distribusi_jam: r.distribusi_jam,
            sedang_berjalan: r.sedang_berjalan,
            kode_pita: r.kode_pita,
            tier_pita_kode: r.tier_pita_kode,
            tier_pita_label: r.tier_pita_label,
            persona_kode: r.persona_kode,
            persona_judul: r.persona_judul,
            persona_subjudul: r.persona_subjudul,
            top_lagu: r
                .top_lagu
                .into_iter()
                .map(|l| AndroidTopTrack {
                    video_id: l.video_id,
                    title: l.judul,
                    artist: l.artis,
                    total_ms: l.total_ms,
                    putaran: l.putaran,
                })
                .collect(),
            top_artis: r
                .top_artis
                .into_iter()
                .map(|a| AndroidTopArtist {
                    artist: a.artis,
                    total_ms: a.total_ms,
                    putaran: a.putaran,
                    jumlah_lagu: a.jumlah_lagu,
                })
                .collect(),
            delta_total_ms_persen: r.delta_total_ms_persen,
        })
    }

    /// Baca remote config banner Arsip Pita Bulanan (memadukan cache `settings`
    /// dan aturan auto-banner tanggal 1–5 untuk bulan sebelumnya).
    pub fn get_recap_remote_config(&self) -> RecapRemoteConfigDto {
        let raw = kaset_core::remote_config::muat_recap_config(&self.state.db);
        let tz_offset_ms = i64::from(chrono::Local::now().offset().local_minus_utc()) * 1_000;
        let sekarang_ms = kaset_core::clock::trusted_now_ms(&self.state.db);
        let daftar = stats::daftar_bulan_arsip(&self.state.db, tz_offset_ms, sekarang_ms)
            .unwrap_or_default();
        let cfg = kaset_core::remote_config::resolve_recap_banner(
            &raw,
            &daftar,
            tz_offset_ms,
            sekarang_ms,
        )
        .unwrap_or_default();
        RecapRemoteConfigDto {
            banner_enabled: cfg.banner_enabled,
            featured_month: cfg.featured_month,
            banner_title: cfg.banner_title,
            banner_subtitle: cfg.banner_subtitle,
        }
    }

    // ------------------------------------------------------------- bahasa A7

    pub fn get_language(&self) -> String {
        i18n::muat(&self.state.db).kode().to_string()
    }

    /// Simpan bahasa; kode asing jatuh ke `id`. Mengembalikan kode aktif.
    pub fn set_language(&self, code: String) -> Result<String, FfiError> {
        let b = Bahasa::dari_str(&code);
        i18n::simpan(&self.state.db, b).map_err(FfiError::from)?;
        Ok(b.kode().to_string())
    }

    /// Seluruh kamus untuk satu bahasa, key = nama varian `Kunci`.
    pub fn get_i18n_strings(&self, code: String) -> std::collections::HashMap<String, String> {
        let b = Bahasa::dari_str(&code);
        i18n::peta(b).into_iter().collect()
    }

    // -------------------------------------------------------- cek update A7

    /// Cek rilis Android terbaru. Jaringan; panggil dari `Dispatchers.IO`.
    pub fn check_android_update(
        &self,
        current_version: String,
    ) -> Result<AndroidReleaseCheck, FfiError> {
        let info = self
            .runtime
            .block_on(pembaruan_rilis::cek_rilis_terbaru(
                current_version.trim(),
                Platform::Android,
            ))
            .map_err(FfiError::from)?;
        Ok(peta_rilis(info))
    }

    // ------------------------------------------------------------ profil A7

    pub fn get_profile_info(&self) -> AndroidProfileInfo {
        let nama_db = kaset_core::db::get_setting(&self.state.db, KEY_NAMA_PROFIL)
            .ok()
            .flatten()
            .unwrap_or_default();
        let auth = self.get_auth_status();
        let nama = if nama_db.trim().is_empty() {
            auth.name.clone().unwrap_or_else(|| "Operator Kaset".into())
        } else {
            nama_db
        };
        let path = avatar_path(self);
        AndroidProfileInfo {
            name: nama,
            email: auth.email,
            avatar_url: path.is_file().then(|| format!("file://{}", path.display())),
        }
    }

    /// Ganti nama tampilan lokal (maks 60 karakter). String kosong ditolak.
    pub fn update_profile_name(&self, name: String) -> Result<(), FfiError> {
        let n = name.trim();
        if n.is_empty() {
            return Err(FfiError::baru("nama profil tidak boleh kosong"));
        }
        if n.chars().count() > 60 {
            return Err(FfiError::baru("nama profil maksimal 60 karakter"));
        }
        kaset_core::db::set_setting(&self.state.db, KEY_NAMA_PROFIL, n).map_err(FfiError::from)
    }

    /// Simpan avatar: byte gambar diproses (crop + JPEG 512) di Rust, lalu
    /// ditulis ke direktori data internal. Avatar lama otomatis tertimpa.
    pub fn set_profile_avatar(
        &self,
        image_bytes: Vec<u8>,
        ext: String,
    ) -> Result<String, FfiError> {
        let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            return Err(FfiError::baru("format gambar harus PNG, JPG, atau WebP"));
        }
        let jpeg = kaset_core::playlist_cover::process(&image_bytes).map_err(FfiError::from)?;
        let path = avatar_path(self);
        std::fs::write(&path, jpeg)
            .map_err(|e| FfiError::baru(format!("gagal menulis avatar: {e}")))?;
        let _ = kaset_core::db::set_setting(&self.state.db, "profil_avatar_pending_upload", "1");
        let _ = kaset_core::db::set_setting(&self.state.db, "profil_avatar_reset_google", "0");
        Ok(format!("file://{}", path.display()))
    }

    /// Hapus avatar lokal. Tidak error bila memang belum ada.
    pub fn clear_profile_avatar(&self) -> Result<(), FfiError> {
        let path = avatar_path(self);
        if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|e| FfiError::baru(format!("gagal menghapus avatar: {e}")))?;
        }
        let _ = kaset_core::db::set_setting(&self.state.db, "profil_avatar_pending_upload", "0");
        let _ = kaset_core::db::set_setting(&self.state.db, "profil_avatar_reset_google", "1");
        let _ = kaset_core::db::set_setting(&self.state.db, "profil_avatar_cached_url", "");
        Ok(())
    }

    // -------------------------------------------------------- diagnostik A7

    pub fn get_diagnostics(&self) -> AndroidDiagnostics {
        let db = &self.state.db;
        let db_path = self.state.data_dir.join("kaset.db");
        let db_size_bytes = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);
        AndroidDiagnostics {
            playlists: playlist::list(db).map(|v| v.len() as i64).unwrap_or(-1),
            tracks: kaset_core::db::tracks::track_count(db).unwrap_or(-1),
            favorites: kaset_core::db::library::list_favorites(db)
                .map(|v| v.len() as i64)
                .unwrap_or(-1),
            history: kaset_core::db::library::history_count(db).unwrap_or(-1),
            core_version: env!("CARGO_PKG_VERSION").to_string(),
            db_path: db_path.display().to_string(),
            db_size_bytes,
            catalog_live: self.state.catalog_is_live(),
            last_catalog_error: self.state.last_catalog_error.read().clone(),
            last_resolver_error: self.state.last_resolver_error.read().clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handle() -> (tempfile::TempDir, Arc<KasetCoreHandle>) {
        let dir = tempfile::tempdir().expect("tempdir");
        let h =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");
        (dir, h)
    }

    #[test]
    fn statistik_agregasi_ekspor_impor_reset() {
        let (_d, h) = handle();
        let now = kaset_core::db::now_ms();
        for id in ["vidA", "vidB"] {
            kaset_core::db::tracks::ensure_track(
                &h.state.db,
                &kaset_core::models::Track {
                    video_id: id.into(),
                    title: format!("Lagu {id}"),
                    artist: "Artis".into(),
                    album: None,
                    duration_ms: Some(180_000),
                    cover_key: kaset_core::models::Track::cover_key_for(id),
                },
            )
            .unwrap();
        }
        // Dua sesi lagu sama (satu putaran) + satu lagu lain.
        for (i, delta) in [(0i64, 40_000i64), (45_000, 40_000), (90_000, 50_000)] {
            listen::catat_delta(&h.state.db, "vidA", delta, now - 200_000 + i).unwrap();
        }
        listen::catat_delta(&h.state.db, "vidB", 20_000, now - 10_000).unwrap();

        let st = h.get_listening_stats("all".into()).unwrap();
        assert_eq!(st.total_ms, 150_000);
        assert_eq!(st.lagu_unik, 2);
        assert_eq!(st.event_rows, 4);
        assert_eq!(st.per_jam.len(), 24);
        assert!(!st.heatmap.is_empty());

        let json = h.export_stats_json().unwrap();
        assert!(json.contains("vidA"));

        h.reset_listening_stats().unwrap();
        assert_eq!(h.get_listening_stats("week".into()).unwrap().total_ms, 0);

        let n = h.import_stats_json(json).unwrap();
        assert!(n >= 2, "minimal dua event kembali, dapat {n}");
        assert_eq!(h.get_listening_stats("today".into()).unwrap().event_rows, 4);
    }

    #[test]
    fn import_statistik_json_rusak_ditolak() {
        let (_d, h) = handle();
        let err = h.import_stats_json("{bukan json".into()).unwrap_err();
        assert!(err.to_string().contains("JSON"));
    }

    #[test]
    fn ekspor_gambar_statistik_png() {
        let (_d, h) = handle();
        let png = h.export_stats_png("all".into(), "id".into()).unwrap();
        assert!(png.file_name.starts_with("Kaset-Stats-semua-"));
        assert!(png.file_name.ends_with(".png"));
        assert_eq!(&png.bytes[..8], b"\x89PNG\r\n\x1a\n");
        let lebar =
            u32::from_be_bytes([png.bytes[16], png.bytes[17], png.bytes[18], png.bytes[19]]);
        assert_eq!(lebar, 1080);
        assert!(png.bytes.len() > 5_000);

        let en = h.export_stats_png("week".into(), "en".into()).unwrap();
        assert!(en.file_name.starts_with("Kaset-Stats-week-"));
        assert_eq!(&en.bytes[..4], b"\x89PNG");
    }

    #[test]
    fn pesan_galeri_statistik_mengikuti_bahasa() {
        let (_d, h) = handle();
        h.set_language("id".into()).unwrap();
        assert_eq!(
            h.format_pesan_stats_tersimpan("Kaset-Stats-semua-2026-12-25.png".into()),
            "Disimpan ke Galeri: Kaset-Stats-semua-2026-12-25.png"
        );
        assert_eq!(
            h.format_pesan_stats_gagal_simpan("".into()),
            "Gagal menyimpan ke Galeri"
        );
        assert_eq!(
            h.format_pesan_stats_gagal_simpan("penyimpanan penuh".into()),
            "Gagal menyimpan ke Galeri: penyimpanan penuh"
        );

        h.set_language("en".into()).unwrap();
        assert_eq!(
            h.format_pesan_stats_tersimpan("Kaset-Stats-all-2026-12-25.png".into()),
            "Saved to Gallery: Kaset-Stats-all-2026-12-25.png"
        );
        assert_eq!(
            h.format_pesan_stats_gagal_simpan("".into()),
            "Failed to save to Gallery"
        );
        let kamus = h.get_i18n_strings("en".into());
        assert_eq!(
            kamus.get("StatGambarBagikanAksi").map(String::as_str),
            Some("SHARE")
        );
    }

    #[test]
    fn bahasa_persist_dan_kamus_lengkap() {
        let (_d, h) = handle();
        assert_eq!(h.get_language(), "id");
        assert_eq!(h.set_language("en".into()).unwrap(), "en");
        assert_eq!(h.get_language(), "en");
        assert_eq!(h.set_language("klingon".into()).unwrap(), "id");

        let id = h.get_i18n_strings("id".into());
        let en = h.get_i18n_strings("en".into());
        assert_eq!(id.len(), en.len());
        assert!(id.len() > 80, "kamus terlalu kecil: {}", id.len());
        assert_eq!(id.get("Beranda").map(String::as_str), Some("BERANDA"));
        assert_eq!(en.get("Beranda").map(String::as_str), Some("HOME"));
        assert_eq!(id.get("Statistik").map(String::as_str), Some("STATISTIK"));
    }

    #[test]
    fn profil_nama_dan_avatar() {
        let (_d, h) = handle();
        let awal = h.get_profile_info();
        assert!(!awal.name.trim().is_empty());
        assert!(awal.avatar_url.is_none());

        h.update_profile_name("  Chelo  ".into()).unwrap();
        assert_eq!(h.get_profile_info().name, "Chelo");
        assert!(h.update_profile_name("   ".into()).is_err());

        // PNG 1x1 valid, diproses jadi JPEG 512 di Rust.
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
            .unwrap();
        let url = h.set_profile_avatar(png, "png".into()).unwrap();
        assert!(url.starts_with("file://"));
        assert!(h.get_profile_info().avatar_url.is_some());
        h.clear_profile_avatar().unwrap();
        assert!(h.get_profile_info().avatar_url.is_none());

        assert!(h.set_profile_avatar(vec![1, 2, 3], "gif".into()).is_err());
    }

    #[test]
    fn diagnostik_terisi() {
        let (_d, h) = handle();
        let d = h.get_diagnostics();
        assert!(d.tracks >= 0);
        assert!(d.playlists >= 0);
        assert!(!d.core_version.is_empty());
        assert!(d.db_path.ends_with("kaset.db"));
        assert!(!d.catalog_live, "start selalu mock");
    }

    #[test]
    fn validasi_rilis_android_offline_tidak_panic() {
        // Tanpa jaringan test tidak boleh panic; hasil boleh Ok atau Err.
        let (_d, h) = handle();
        match h.check_android_update("0.1.0".into()) {
            Ok(r) => assert!(!r.latest_version.is_empty()),
            Err(e) => assert!(!e.to_string().is_empty()),
        }
    }
}
