//! Jembatan UniFFI antara `kaset-core` dan UI native Android (Kotlin/Compose).
//!
//! Aturan yang sama seperti crate UI lain: TIDAK ada logika bisnis di sini.
//! Setiap fungsi hanya memvalidasi input, memanggil `kaset-core`, lalu memetakan
//! tipe Rust ke record UniFFI. Kalau sebuah perilaku perlu diubah, ubah di
//! `kaset-core` supaya desktop dan Android tidak menyimpang.
//!
//! Semua method bersifat blocking dari sisi Kotlin. Pemanggil WAJIB menjalankan
//! di `Dispatchers.IO`; jembatan ini punya runtime tokio sendiri untuk
//! menyelesaikan future `kaset-core`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use reqwest::Method;
use serde::{Deserialize, Serialize};

use kaset_core::catalog::StreamResolver;
use kaset_core::db::playlist::{self, Playlist};
use kaset_core::error::AppError;
use kaset_core::lyrics::lrclib;
use kaset_core::models::{Quality, Track};
use kaset_core::resolver::{InnerTubeResolver, ResilientResolver};
use kaset_core::state::AppState;

uniffi::setup_scaffolding!();

pub mod a6;
pub mod a7;
pub mod audio;
pub mod seasonal;
pub mod v130;

/// Bantuan test: semua handle berbagi `paths::data_dir()` global.
#[cfg(test)]
pub(crate) mod uji {
    use std::sync::{Mutex, MutexGuard, OnceLock};

    static KUNCI: Mutex<()> = Mutex::new(());
    static DATA_ROOT: OnceLock<tempfile::TempDir> = OnceLock::new();

    /// Serialkan test yang menyentuh state global dan pasang folder data sekali.
    ///
    /// `paths::set_data_dir` memakai OnceLock, jadi folder pertama harus hidup
    /// sampai proses selesai; folder per-test tetap dipakai untuk DB masing-masing.
    pub(crate) fn kunci_data() -> MutexGuard<'static, ()> {
        let kunci = KUNCI.lock().unwrap_or_else(|e| e.into_inner());
        DATA_ROOT.get_or_init(|| {
            let dir = tempfile::tempdir().expect("root data uji");
            kaset_core::paths::set_data_dir(dir.path().to_path_buf());
            dir
        });
        kunci
    }
}

/// Batas panjang kata kunci, sama dengan jalur Tauri (`commands/search.rs`).
const MAX_QUERY_LEN: usize = 256;

/// Error yang dilempar ke Kotlin sebagai exception.
///
/// Field sengaja bernama `detail`, bukan `message`: UniFFI memetakan field enum
/// menjadi properti Kotlin, dan `message` bentrok dengan `Throwable.message`
/// (Kotlin menolak deklarasi yang menutupi member supertype tanpa `override`).
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("{detail}")]
    Core { detail: String },
}

impl FfiError {
    fn baru(detail: impl Into<String>) -> Self {
        Self::Core {
            detail: detail.into(),
        }
    }
}

impl From<AppError> for FfiError {
    fn from(e: AppError) -> Self {
        Self::baru(e.to_string())
    }
}

/// Satu lagu untuk UI Android. Nama field di Kotlin menjadi camelCase.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidTrack {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
    pub cover_key: String,
    /// URL thumbnail YouTube siap pakai Coil/MediaSession.
    pub cover_url: String,
}

/// URL audio hasil resolve. Jangan disimpan ke disk: berisi token sesi.
#[derive(Debug, Clone, uniffi::Record)]
pub struct AndroidStream {
    pub url: String,
    pub mime_type: String,
    pub user_agent: Option<String>,
    pub client: Option<String>,
    /// Header yang wajib dikirim saat streaming (mis. `User-Agent`).
    pub headers: std::collections::HashMap<String, String>,
    pub expires_at_ms: i64,
    pub duration_ms: Option<i64>,
    pub bitrate_kbps: Option<i64>,
    /// `loudnessDb` untuk normalisasi volume (`None` = tidak diketahui).
    pub loudness_db: Option<f32>,
}

/// Posisi putar terakhir (lanjut sesi).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidPosition {
    pub video_id: String,
    pub position_ms: i64,
}

/// Satu lagu yang tersedia offline (Phase 4B-1).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OfflineTrackInfo {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: i64,
    pub cover_url: String,
    /// Path absolut file audio di disk.
    pub file_path: String,
    pub mime_type: String,
    pub file_size_bytes: i64,
    pub downloaded_at: i64,
}

/// Ringkasan pemakaian penyimpanan offline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct OfflineStorageStats {
    pub track_count: i64,
    pub total_bytes: i64,
}

/// Ringkasan playlist untuk daftar di UI.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidPlaylist {
    pub id: String,
    pub name: String,
    pub track_count: i64,
    pub description: Option<String>,
    pub cover_mode: String,
    pub cover_keys: Vec<String>,
    /// URL siap render (Coil): mosaik 4 cover pertama, atau `file://` untuk
    /// cover kustom. Dihitung di Rust supaya UI tidak memanggil FFI per lagu.
    pub cover_urls: Vec<String>,
    /// Spesifikasi cover generatif deterministik (A6). Compose menggambar
    /// langsung dari record ini; tidak ada rumus pola di Kotlin.
    pub generative_spec: a6::AndroidGenerativeCover,
}

/// Satu baris lirik siap render. `time_ms` = 0 untuk lirik non-sinkron.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidLyricLine {
    pub time_ms: i64,
    pub text: String,
    pub romanized: Option<String>,
}

/// Lirik siap tampil. `synced` menandakan teks memuat timestamp LRC.
/// `lines` sudah diparsing supaya Compose bisa auto-scroll tanpa parser LRC lagi.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidLyrics {
    pub video_id: String,
    pub text: String,
    pub synced: bool,
    pub source: String,
    /// Offset pengguna (ms). Positif = lirik tampil lebih awal.
    pub offset_ms: i64,
    pub lines: Vec<AndroidLyricLine>,
}

/// Satu kandidat dari pencarian LRCLIB manual (panel "Cari Lirik").
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AndroidLrclibCandidate {
    pub id: Option<i64>,
    pub track_name: String,
    pub artist_name: String,
    pub album_name: Option<String>,
    pub duration_secs: Option<f64>,
    pub instrumental: bool,
    /// `true` kalau kandidat punya timestamp LRC.
    pub synced: bool,
    /// Isi lirik sudah siap simpan (LRC atau teks polos).
    pub lrc: String,
}

/// Antrean tersimpan, dipakai service saat aplikasi dibuka lagi.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidQueue {
    pub tracks: Vec<AndroidTrack>,
    pub current_index: i64,
    pub shuffle: bool,
    pub repeat: String,
}

fn cover_url(video_id: &str) -> String {
    format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg")
}

#[allow(clippy::too_many_arguments)]
fn jalankan_unduhan(
    state: &AppState,
    resolver_dyn: &Arc<dyn StreamResolver>,
    runtime: &tokio::runtime::Runtime,
    id: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: i64,
    cover_url: &str,
    dir: &std::path::Path,
    token: &Arc<AtomicBool>,
) -> Result<OfflineTrackInfo, FfiError> {
    let resolver = Arc::clone(resolver_dyn);
    let id_owned = id.to_string();
    let dir_owned = dir.to_path_buf();
    let token_owned = Arc::clone(token);
    let (nama, ukuran, stream) = runtime
        .block_on(async move {
            kaset_core::offline::unduh_lagu_offline_dengan_fallback(
                resolver.as_ref(),
                &id_owned,
                Quality::High,
                &dir_owned,
                token_owned.as_ref(),
                &|_, _| {},
            )
            .await
        })
        .map_err(FfiError::from)?;

    // Disimpan agar normalisasi tetap bekerja saat diputar offline.
    kaset_core::db::loudness::selesaikan(&state.db, id, stream.loudness_db);

    if token.load(Ordering::Relaxed) {
        let _ = std::fs::remove_file(dir.join(&nama));
        return Err(FfiError::baru("unduhan dibatalkan"));
    }

    kaset_core::offline::catat_unduhan(
        &state.db,
        id,
        title,
        artist,
        album,
        duration_secs.max(0),
        cover_url,
        &nama,
        &stream.mime,
        ukuran,
    )
    .map_err(FfiError::from)?;

    simpan_lirik_offline_best_effort(state, runtime, id, title, artist, duration_secs);

    let row = kaset_core::db::offline::ambil_unduhan_offline(&state.db, id)
        .map_err(FfiError::from)?
        .ok_or_else(|| FfiError::baru("baris unduhan hilang setelah disimpan"))?;
    Ok(peta_offline(&row, dir))
}

fn simpan_lirik_offline_best_effort(
    state: &AppState,
    runtime: &tokio::runtime::Runtime,
    id: &str,
    title: &str,
    artist: &str,
    durasi: i64,
) {
    match kaset_core::db::lyrics::get_lyrics(&state.db, id) {
        Ok(Some(_)) => return,
        Ok(None) => {}
        Err(e) => {
            tracing::warn!(error = %e, "cek cache lirik gagal (offline)");
            return;
        }
    }
    let durasi = (durasi > 0).then_some(durasi as f64);
    let (judul, artis) = (title.to_string(), artist.to_string());
    let hasil = runtime.block_on(async move { lrclib::fetch_lrclib(&judul, &artis, durasi).await });
    match hasil {
        Ok(Some(teks)) => {
            if let Err(e) =
                kaset_core::db::lyrics::set_lyrics_text(&state.db, id, &teks, "lrclib", None)
            {
                tracing::warn!(error = %e, "gagal menyimpan lirik offline");
            }
        }
        Ok(None) => {}
        Err(e) => tracing::debug!(error = %e, "lirik offline tidak tersedia"),
    }
}

fn peta_offline(
    row: &kaset_core::db::offline::OfflineDownload,
    dir: &std::path::Path,
) -> OfflineTrackInfo {
    OfflineTrackInfo {
        video_id: row.video_id.clone(),
        title: row.title.clone(),
        artist: row.artist.clone(),
        album: row.album.clone(),
        duration_secs: row.duration_secs,
        cover_url: row.cover_url.clone(),
        file_path: dir.join(&row.file_name).to_string_lossy().to_string(),
        mime_type: row.mime_type.clone(),
        file_size_bytes: row.file_size_bytes,
        downloaded_at: row.downloaded_at,
    }
}

fn peta_track(t: &Track) -> AndroidTrack {
    AndroidTrack {
        video_id: t.video_id.clone(),
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        duration_ms: t.duration_ms.map(|d| d as i64),
        cover_key: t.cover_key.clone(),
        cover_url: cover_url(&t.video_id),
    }
}

fn peta_ke_track(a: &AndroidTrack) -> Track {
    Track {
        video_id: a.video_id.clone(),
        title: a.title.clone(),
        artist: a.artist.clone(),
        album: a.album.clone(),
        duration_ms: a.duration_ms.map(|d| d.max(0) as u64),
        cover_key: Track::cover_key_for(&a.video_id),
    }
}

fn repeat_dari_str(s: &str) -> kaset_core::models::RepeatMode {
    use kaset_core::models::RepeatMode;
    match s.trim().to_ascii_lowercase().as_str() {
        "one" => RepeatMode::One,
        "all" => RepeatMode::All,
        _ => RepeatMode::Off,
    }
}

fn repeat_ke_str(m: kaset_core::models::RepeatMode) -> &'static str {
    use kaset_core::models::RepeatMode;
    match m {
        RepeatMode::One => "one",
        RepeatMode::All => "all",
        RepeatMode::Off => "off",
    }
}

fn peta_playlist(p: &Playlist) -> AndroidPlaylist {
    AndroidPlaylist {
        id: p.id.to_string(),
        name: p.name.clone(),
        track_count: p.track_count,
        description: p.description.clone(),
        cover_mode: p.cover_mode.clone(),
        cover_keys: p.cover_keys.clone(),
        cover_urls: url_cover_playlist(p),
        generative_spec: a6::spec_generatif(p),
    }
}

/// Thumbnail YouTube cukup `hqdefault` (480×360): mosaik 2×2 paling besar
/// ~200dp, jadi `maxres` hanya menambah ~150 KB per playlist.
const THUMB: &str = "https://i.ytimg.com/vi";

/// Terjemahkan cover playlist jadi URL yang bisa langsung dimuat Coil.
fn url_cover_playlist(p: &Playlist) -> Vec<String> {
    if p.cover_mode == "custom" {
        if let (Some(path), Some(dir)) = (p.cover_path.as_deref(), kaset_core::paths::data_dir()) {
            let berkas = dir.join("playlist_covers").join(path);
            return vec![format!("file://{}", berkas.display())];
        }
    }
    if p.cover_mode == "generative" {
        return Vec::new();
    }
    p.cover_keys
        .iter()
        .take(4)
        .filter_map(|k| {
            let id = k.strip_prefix("v:")?;
            if id.is_empty() {
                return None;
            }
            Some(format!("{THUMB}/{id}/hqdefault.jpg"))
        })
        .collect()
}

#[cfg(test)]
fn terlihat_tersinkron(teks: &str) -> bool {
    teks.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with('[') && l.contains(':')
    })
}

/// Handle tunggal yang dipegang UI Android.
///
/// Dibuat sekali lewat [`KasetCoreHandle::init`], lalu dipakai ulang. Semua
/// method mengambil `&self`; UniFFI membungkusnya dalam `Arc` sehingga aman
/// dipanggil dari beberapa coroutine.
#[derive(uniffi::Object)]
pub struct KasetCoreHandle {
    state: Arc<AppState>,
    resolver: Arc<dyn StreamResolver>,
    runtime: tokio::runtime::Runtime,
    /// Token pembatalan unduhan offline per `video_id`.
    batal_unduhan: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

#[uniffi::export]
impl KasetCoreHandle {
    /// Inisialisasi database, katalog, dan resolver.
    ///
    /// Sengaja TIDAK memanggil jaringan: aplikasi harus bisa dibuka offline.
    /// Katalog nyata di-upgrade malas saat pencarian pertama.
    #[uniffi::constructor]
    pub fn init(data_dir: String) -> Result<Arc<Self>, FfiError> {
        let dir = PathBuf::from(data_dir.trim());
        if dir.as_os_str().is_empty() {
            return Err(FfiError::baru("data_dir kosong"));
        }

        // Sama seperti GPUI: pilih provider rustls secara eksplisit supaya
        // tidak bergantung pada auto-detect yang rapuh di workspace ini.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

        kaset_core::paths::set_data_dir(dir.clone());
        let state = AppState::new(dir)
            .map_err(|e| FfiError::baru(format!("gagal membuka state kaset: {e}")))?;

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| FfiError::baru(format!("gagal membuat runtime tokio: {e}")))?;

        let inner = InnerTubeResolver::new().map_err(FfiError::from)?;
        let resolver: Arc<dyn StreamResolver> = Arc::new(ResilientResolver::new(Box::new(inner)));

        let state = Arc::new(state);
        if let Some((base, key)) = supabase() {
            let db_bg = Arc::clone(&state.db);
            runtime.spawn(async move {
                if let Ok(client) = kaset_core::http_client::new_client() {
                    let _ = kaset_core::remote_config::fetch_dan_simpan_recap_config(
                        &db_bg, &client, &base, &key,
                    )
                    .await;
                }
            });
        }

        Ok(Arc::new(Self {
            state,
            resolver,
            runtime,
            batal_unduhan: Mutex::new(HashMap::new()),
        }))
    }

    /// Smoke test A1: versi core + jumlah track/playlist + status katalog.
    pub fn ping(&self) -> String {
        let tracks = kaset_core::db::tracks::track_count(&self.state.db).unwrap_or(-1);
        let playlists = playlist::list(&self.state.db)
            .map(|p| p.len() as i64)
            .unwrap_or(-1);
        let katalog = if self.state.catalog_is_live() {
            "live"
        } else {
            "mock"
        };
        format!(
            "kaset-core {} | tracks={tracks} | playlists={playlists} | katalog={katalog}",
            env!("CARGO_PKG_VERSION")
        )
    }

    /// Cari lagu di YouTube Music. Hasil ikut ditulis ke tabel `tracks` supaya
    /// bisa diputar/difavoritkan tanpa langkah tambahan.
    pub fn search_tracks(&self, query: String) -> Result<Vec<AndroidTrack>, FfiError> {
        let q = query.trim().to_string();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        if q.chars().count() > MAX_QUERY_LEN {
            return Err(FfiError::baru("kata kunci terlalu panjang"));
        }

        self.pastikan_katalog();

        let katalog = self.state.catalog();
        let hasil = self
            .runtime
            .block_on(async move { katalog.search(&q).await })
            .map_err(FfiError::from)?;

        if let Err(e) = kaset_core::db::tracks::ensure_tracks(&self.state.db, &hasil.tracks) {
            tracing::warn!(error = %e, "gagal menyimpan metadata hasil pencarian (Android)");
        }

        Ok(hasil.tracks.iter().map(peta_track).collect())
    }

    /// Resolve URL audio untuk satu video.
    ///
    /// Metadata lagu diambil bersamaan agar durasi bisa dikembalikan ke
    /// ExoPlayer; kegagalan atau keterlambatan metadata tidak menggagalkan
    /// atau menunda resolve.
    pub fn resolve_stream(&self, video_id: String) -> Result<AndroidStream, FfiError> {
        let id = video_id.trim().to_string();
        if id.is_empty() {
            return Err(FfiError::baru("video_id kosong"));
        }

        let katalog = self.state.catalog();
        let resolver = Arc::clone(&self.resolver);
        // Metadata dan resolve berjalan bersamaan: metadata hanya pelengkap
        // (durasi), jadi tidak boleh menahan resolve. Sebelumnya `katalog.track`
        // berjalan lebih dulu tanpa batas waktu; pada soket mati setelah Doze ia
        // bisa menggantung dan menghabiskan jatah resolve.
        let id_metadata = id.clone();
        let id_loudness = id.clone();
        let metadata = self.runtime.spawn(async move {
            match tokio::time::timeout(Duration::from_secs(8), katalog.track(&id_metadata)).await {
                Ok(Ok(t)) => Some(t),
                _ => None,
            }
        });
        // Batas keras: jaringan lambat tidak boleh menggantung UI/notification
        // selamanya. Resolver punya anggaran retry sendiri (~22 dtk).
        let stream = self.runtime.block_on(async move {
            match tokio::time::timeout(
                Duration::from_secs(25),
                resolver.resolve(&id, Quality::High),
            )
            .await
            {
                Ok(hasil) => hasil,
                Err(_) => Err(AppError::stream("resolve stream timeout (25 dtk)", true)),
            }
        });
        let stream = match stream {
            Ok(s) => s,
            Err(e) => {
                // Resolve gagal: metadata tidak berguna lagi, jangan ditunggu.
                metadata.abort();
                return Err(FfiError::from(e));
            }
        };
        let track = self.runtime.block_on(metadata).ok().flatten();
        if let Some(t) = &track {
            if let Err(e) = kaset_core::db::tracks::ensure_track(&self.state.db, t) {
                tracing::warn!(error = %e, "gagal menyimpan metadata lagu (Android)");
            }
        }

        let loudness_db =
            kaset_core::db::loudness::selesaikan(&self.state.db, &id_loudness, stream.loudness_db);

        // Metadata tanpa durasi: pakai durasi dari resolver dan simpan.
        let durasi = track
            .and_then(|t| t.duration_ms)
            .filter(|&d| d > 0)
            .or(stream.duration_ms);
        if let Some(d) = durasi {
            if let Err(e) = kaset_core::db::tracks::isi_durasi(&self.state.db, &id_loudness, d) {
                tracing::warn!(error = %e, "gagal menyimpan durasi lagu (Android)");
            }
        }

        let mut headers = std::collections::HashMap::new();
        if let Some(ua) = &stream.user_agent {
            headers.insert("User-Agent".to_string(), ua.clone());
        }

        Ok(AndroidStream {
            url: stream.url,
            mime_type: stream.mime,
            user_agent: stream.user_agent,
            client: stream.client,
            headers,
            expires_at_ms: stream.expires_at_ms,
            duration_ms: durasi.map(|d| d as i64),
            bitrate_kbps: stream.bitrate_kbps.map(|b| b as i64),
            loudness_db,
        })
    }

    /// Bersihkan keadaan gagal resolver: cooldown per-client, circuit breaker,
    /// cache `visitor_data`, dan koneksi HTTP yang mungkin sudah mati.
    ///
    /// Dipanggil Kotlin pada tindakan **manual** pengguna (COBA LAGI, memilih
    /// lagu baru), bukan pada auto-advance/prefetch. Murah dan aman dipanggil
    /// berulang: tidak melakukan apa-apa bila resolver sedang sehat atau baru
    /// saja gagal beberapa detik lalu.
    pub fn pulihkan_resolver(&self) {
        self.resolver.pulihkan();
    }

    pub fn list_playlists(&self) -> Result<Vec<AndroidPlaylist>, FfiError> {
        let daftar = playlist::list(&self.state.db).map_err(FfiError::from)?;
        Ok(daftar.iter().map(peta_playlist).collect())
    }

    pub fn get_playlist_tracks(&self, playlist_id: String) -> Result<Vec<AndroidTrack>, FfiError> {
        let id: i64 = playlist_id
            .trim()
            .parse()
            .map_err(|_| FfiError::baru("playlist_id bukan angka"))?;
        let lagu = playlist::tracks(&self.state.db, id).map_err(FfiError::from)?;
        Ok(lagu.iter().map(peta_track).collect())
    }

    /// Simpan antrean lewat `kaset-core` supaya skema DB tetap satu.
    pub fn save_queue(
        &self,
        tracks: Vec<AndroidTrack>,
        current_index: i64,
        shuffle: bool,
        repeat: String,
    ) -> Result<(), FfiError> {
        let lagu: Vec<Track> = tracks.iter().map(peta_ke_track).collect();
        kaset_core::db::tracks::ensure_tracks(&self.state.db, &lagu).map_err(FfiError::from)?;

        let mut q = kaset_core::queue::QueueManager::new(0);
        q.replace(lagu, current_index.max(0) as usize);
        q.set_shuffle(shuffle);
        q.set_repeat(repeat_dari_str(&repeat));
        kaset_core::db::queue::save(&self.state.db, &q).map_err(FfiError::from)?;
        Ok(())
    }

    /// Muat antrean terakhir. `None` kalau belum ada yang tersimpan.
    pub fn load_queue(&self) -> Result<Option<AndroidQueue>, FfiError> {
        let Some(q) = kaset_core::db::queue::load(&self.state.db).map_err(FfiError::from)? else {
            return Ok(None);
        };
        Ok(Some(AndroidQueue {
            tracks: q.items().iter().map(|i| peta_track(&i.track)).collect(),
            current_index: q.active_item_index() as i64,
            shuffle: q.shuffle_enabled(),
            repeat: repeat_ke_str(q.repeat()).to_string(),
        }))
    }

    /// Catat lagu aktif + posisinya supaya sesi berikutnya bisa dilanjutkan.
    pub fn save_position(&self, video_id: String, position_ms: i64) -> Result<(), FfiError> {
        kaset_core::db::posisi::simpan(&self.state.db, &video_id, position_ms.max(0) as u64)
            .map_err(FfiError::from)
    }

    /// Posisi terakhir. Kembali `0` bila sudah mepet/melewati akhir lagu.
    pub fn load_position(&self) -> Result<Option<AndroidPosition>, FfiError> {
        let Some((video_id, ms)) =
            kaset_core::db::posisi::muat(&self.state.db).map_err(FfiError::from)?
        else {
            return Ok(None);
        };
        let durasi = kaset_core::db::tracks::get_track(&self.state.db, &video_id)
            .map_err(FfiError::from)?
            .and_then(|t| t.duration_ms);
        Ok(Some(AndroidPosition {
            position_ms: kaset_core::db::posisi::posisi_aman(ms, durasi) as i64,
            video_id,
        }))
    }

    /// Simpan durasi yang baru diketahui player untuk lagu yang metadatanya `0`.
    pub fn save_track_duration(&self, track: AndroidTrack) -> Result<(), FfiError> {
        let t = peta_ke_track(&track);
        // `ensure_track` memakai durasi baru bila > 0.
        kaset_core::db::tracks::ensure_track(&self.state.db, &t).map_err(FfiError::from)
    }

    /// Catat satu putaran ke riwayat (`history` lewat core).
    pub fn record_play(&self, track: AndroidTrack) -> Result<(), FfiError> {
        let t = peta_ke_track(&track);
        kaset_core::db::tracks::ensure_track(&self.state.db, &t).map_err(FfiError::from)?;
        kaset_core::db::library::record_play(&self.state.db, &t).map_err(FfiError::from)?;
        Ok(())
    }

    /// Catat potongan waktu dengar (`listen_events`) ke database lokal.
    pub fn record_listen_delta(
        &self,
        track: AndroidTrack,
        delta_ms: i64,
        started_at_ms: i64,
    ) -> Result<(), FfiError> {
        let t = peta_ke_track(&track);
        if t.video_id.trim().is_empty() || delta_ms <= 0 {
            return Ok(());
        }
        kaset_core::db::tracks::ensure_track(&self.state.db, &t).map_err(FfiError::from)?;
        let trusted_started_at =
            kaset_core::clock::trusted_now_ms(&self.state.db).saturating_sub(delta_ms);
        let _ = started_at_ms;
        kaset_core::db::listen::catat_delta(
            &self.state.db,
            &t.video_id,
            delta_ms,
            trusted_started_at,
        )
        .map_err(FfiError::from)
    }

    /// Ambil lirik dari cache SQLite; kalau kosong, ambil dari LRCLIB lalu simpan.
    pub fn get_or_fetch_lyrics(
        &self,
        video_id: String,
        title: String,
        artist: String,
        duration_secs: Option<f64>,
    ) -> Result<Option<AndroidLyrics>, FfiError> {
        let id = video_id.trim().to_string();
        if id.is_empty() {
            return Err(FfiError::baru("video_id kosong"));
        }

        if let Some(cache) =
            kaset_core::db::lyrics::get_lyrics(&self.state.db, &id).map_err(FfiError::from)?
        {
            return Ok(Some(peta_lirik(
                cache.video_id,
                &cache.lrc,
                &cache.sumber,
                cache.offset_ms,
            )));
        }

        let hasil = self
            .runtime
            .block_on(async move { lrclib::fetch_lrclib(&title, &artist, duration_secs).await })
            .map_err(FfiError::baru)?;

        let Some(teks) = hasil else {
            return Ok(None);
        };

        if let Err(e) =
            kaset_core::db::lyrics::set_lyrics_text(&self.state.db, &id, &teks, "lrclib", None)
        {
            tracing::warn!(error = %e, "gagal menyimpan lirik (Android)");
        }

        Ok(Some(peta_lirik(id, &teks, "lrclib", 0)))
    }

    // ------------------------------------------------------ offline 4B-1

    /// Unduh audio asli ke storage lokal. Blokir: panggil dari `Dispatchers.IO`.
    /// Pembatalan lewat [`Self::batal_unduh_offline`] dari thread lain.
    pub fn unduh_lagu_offline(
        &self,
        video_id: String,
        title: String,
        artist: String,
        album: String,
        duration_secs: i64,
        cover_url: String,
    ) -> Result<OfflineTrackInfo, FfiError> {
        let id = video_id.trim().to_string();
        if !kaset_core::offline::video_id_aman(&id) {
            return Err(FfiError::baru("video_id tidak valid untuk unduhan"));
        }
        let dir = kaset_core::paths::downloads_dir()
            .ok_or_else(|| FfiError::baru("folder data belum di-set"))?;

        let token = Arc::new(AtomicBool::new(false));
        {
            let mut map = self
                .batal_unduhan
                .lock()
                .map_err(|_| FfiError::baru("registry pembatalan terkunci"))?;
            map.insert(id.clone(), Arc::clone(&token));
        }

        let hasil = jalankan_unduhan(
            &self.state,
            &self.resolver,
            &self.runtime,
            &id,
            &title,
            &artist,
            &album,
            duration_secs,
            &cover_url,
            &dir,
            &token,
        );

        if let Ok(mut map) = self.batal_unduhan.lock() {
            map.remove(&id);
        }
        hasil
    }

    /// Tandai unduhan berjalan untuk dibatalkan. `true` = token ditemukan.
    pub fn batal_unduh_offline(&self, video_id: String) -> bool {
        match self.batal_unduhan.lock() {
            Ok(map) => map
                .get(video_id.trim())
                .map(|t| {
                    t.store(true, Ordering::Relaxed);
                    true
                })
                .unwrap_or(false),
            Err(_) => false,
        }
    }

    /// Local-first: file fisik + baris DB valid, atau `None` (self-healing).
    pub fn cek_file_offline(&self, video_id: String) -> Option<OfflineTrackInfo> {
        let id = video_id.trim();
        let dir = kaset_core::paths::downloads_dir()?;
        let file = kaset_core::offline::resolusi_file_offline(&self.state.db, &dir, id)?;
        let row = kaset_core::db::offline::ambil_unduhan_offline(&self.state.db, id).ok()??;
        let mut info = peta_offline(&row, &dir);
        info.file_path = file.path.to_string_lossy().to_string();
        info.file_size_bytes = file.file_size_bytes as i64;
        Some(info)
    }

    pub fn daftar_unduhan_offline(&self) -> Vec<OfflineTrackInfo> {
        let Some(dir) = kaset_core::paths::downloads_dir() else {
            return Vec::new();
        };
        kaset_core::offline::daftar_unduhan(&self.state.db)
            .map(|rows| rows.iter().map(|r| peta_offline(r, &dir)).collect())
            .unwrap_or_default()
    }

    pub fn daftar_id_unduhan_offline(&self) -> Vec<String> {
        kaset_core::db::offline::daftar_id_unduhan_offline(&self.state.db).unwrap_or_default()
    }

    /// Hapus file + baris. Diam bila file sudah hilang.
    pub fn hapus_unduhan_offline(&self, video_id: String) -> Result<(), FfiError> {
        let id = video_id.trim().to_string();
        if id.is_empty() {
            return Err(FfiError::baru("video_id kosong"));
        }
        let dir = kaset_core::paths::downloads_dir()
            .ok_or_else(|| FfiError::baru("folder data belum di-set"))?;
        if let Ok(map) = self.batal_unduhan.lock() {
            if let Some(t) = map.get(&id) {
                t.store(true, Ordering::Relaxed);
            }
        }
        kaset_core::offline::hapus_unduhan(&self.state.db, &dir, &id).map_err(FfiError::from)
    }

    pub fn hapus_semua_unduhan_offline(&self) -> Result<i64, FfiError> {
        let dir = kaset_core::paths::downloads_dir()
            .ok_or_else(|| FfiError::baru("folder data belum di-set"))?;
        kaset_core::offline::hapus_semua_unduhan(&self.state.db, &dir)
            .map(|n| n as i64)
            .map_err(FfiError::from)
    }

    pub fn statistik_unduhan_offline(&self) -> OfflineStorageStats {
        let (track_count, total_bytes) =
            kaset_core::db::offline::statistik_unduhan_offline(&self.state.db).unwrap_or((0, 0));
        OfflineStorageStats {
            track_count,
            total_bytes,
        }
    }

    /// Sapu `.part` yatim saat startup. Mengembalikan jumlah file dihapus.
    pub fn bersihkan_part_unduhan_offline(&self) -> i64 {
        let Some(dir) = kaset_core::paths::downloads_dir() else {
            return 0;
        };
        kaset_core::offline::bersihkan_file_part_yatim(&dir) as i64
    }

    // ------------------------------------------------------------ pustaka A3

    /// Riwayat putar terbaru (paling baru dulu), maksimal `limit` lagu.
    pub fn get_recent_tracks(&self, limit: u32) -> Result<Vec<AndroidTrack>, FfiError> {
        let n = (limit as usize).clamp(1, 200);
        let lagu =
            kaset_core::db::library::list_history(&self.state.db, n).map_err(FfiError::from)?;
        Ok(lagu.iter().map(peta_track).collect())
    }

    /// Semua lagu yang difavoritkan.
    pub fn list_liked_tracks(&self) -> Result<Vec<AndroidTrack>, FfiError> {
        let lagu =
            kaset_core::db::library::list_favorites(&self.state.db).map_err(FfiError::from)?;
        Ok(lagu.iter().map(peta_track).collect())
    }

    /// Hapus seluruh riwayat putar. Mengembalikan jumlah baris terhapus.
    pub fn clear_history(&self) -> Result<u64, FfiError> {
        kaset_core::db::library::clear_history(&self.state.db)
            .map(|n| n as u64)
            .map_err(FfiError::from)
    }

    pub fn is_liked(&self, video_id: String) -> Result<bool, FfiError> {
        kaset_core::db::library::is_favorite(&self.state.db, video_id.trim())
            .map_err(FfiError::from)
    }

    /// Balik status favorit. Mengembalikan status baru (`true` = disukai).
    pub fn toggle_like(&self, track: AndroidTrack) -> Result<bool, FfiError> {
        let t = peta_ke_track(&track);
        let sudah = kaset_core::db::library::is_favorite(&self.state.db, &t.video_id)
            .map_err(FfiError::from)?;
        if sudah {
            kaset_core::db::library::remove_favorite(&self.state.db, &t.video_id)
                .map_err(FfiError::from)?;
            Ok(false)
        } else {
            kaset_core::db::library::add_favorite(&self.state.db, &t).map_err(FfiError::from)?;
            Ok(true)
        }
    }

    pub fn create_playlist(&self, name: String) -> Result<AndroidPlaylist, FfiError> {
        let nama = name.trim();
        if nama.is_empty() {
            return Err(FfiError::baru("nama playlist kosong"));
        }
        let pl = playlist::create(&self.state.db, nama).map_err(FfiError::from)?;
        Ok(peta_playlist(&pl))
    }

    pub fn rename_playlist(
        &self,
        playlist_id: String,
        name: String,
    ) -> Result<AndroidPlaylist, FfiError> {
        let id = parse_id(&playlist_id)?;
        let nama = name.trim();
        if nama.is_empty() {
            return Err(FfiError::baru("nama playlist kosong"));
        }
        let pl = playlist::rename(&self.state.db, id, nama).map_err(FfiError::from)?;
        Ok(peta_playlist(&pl))
    }

    pub fn delete_playlist(&self, playlist_id: String) -> Result<(), FfiError> {
        let id = parse_id(&playlist_id)?;
        playlist::delete(&self.state.db, id).map_err(FfiError::from)
    }

    pub fn add_track_to_playlist(
        &self,
        playlist_id: String,
        track: AndroidTrack,
    ) -> Result<(), FfiError> {
        let id = parse_id(&playlist_id)?;
        let t = peta_ke_track(&track);
        playlist::add_track(&self.state.db, id, &t).map_err(FfiError::from)
    }

    pub fn remove_track_from_playlist(
        &self,
        playlist_id: String,
        video_id: String,
    ) -> Result<bool, FfiError> {
        let id = parse_id(&playlist_id)?;
        playlist::remove_track(&self.state.db, id, video_id.trim()).map_err(FfiError::from)
    }
}

fn parse_id(raw: &str) -> Result<i64, FfiError> {
    raw.trim()
        .parse()
        .map_err(|_| FfiError::baru("playlist_id bukan angka"))
}

/// Kandidat LRCLIB → record Android.
fn peta_kandidat_lrclib(k: lrclib::KandidatLirik) -> AndroidLrclibCandidate {
    AndroidLrclibCandidate {
        id: k.id,
        track_name: k.track_name,
        artist_name: k.artist_name,
        album_name: k.album_name,
        duration_secs: k.duration,
        instrumental: k.instrumental,
        synced: k.synced,
        lrc: k.lrc,
    }
}

// ============================================== lirik lengkap & pencarian A5
//
// Semua aturan (offset, cache terjemahan, riwayat cari, bobot smart shuffle)
// hidup di `kaset-core`. Blok ini hanya memetakan tipe dan menjalankan future
// di runtime bersama.

#[uniffi::export]
impl KasetCoreHandle {
    /// Simpan offset lirik. Positif = lirik tampil lebih awal.
    ///
    /// Batas ±60 dtk cukup untuk kasus nyata (video YouTube yang dipercepat /
    /// diperlambat jarang lebih dari itu) dan mencegah salah ketik merusak
    /// sinkronisasi total.
    pub fn set_lyrics_offset(
        &self,
        video_id: String,
        offset_ms: i64,
    ) -> Result<AndroidLyrics, FfiError> {
        let id = video_id.trim();
        if id.is_empty() {
            return Err(FfiError::baru("video_id kosong"));
        }
        let Some(l) =
            kaset_core::db::lyrics::get_lyrics(&self.state.db, id).map_err(FfiError::from)?
        else {
            return Err(FfiError::baru("lirik lagu ini belum tersedia"));
        };
        let offset = offset_ms.clamp(-60_000, 60_000);
        kaset_core::db::lyrics::set_lyrics_offset(&self.state.db, id, offset)
            .map_err(FfiError::from)?;
        Ok(peta_lirik(l.video_id, &l.lrc, &l.sumber, offset))
    }

    /// Hapus lirik tersimpan supaya `getOrFetchLyrics` mengambil ulang.
    pub fn delete_lyrics(&self, video_id: String) -> Result<(), FfiError> {
        let id = video_id.trim();
        if id.is_empty() {
            return Err(FfiError::baru("video_id kosong"));
        }
        kaset_core::db::lyrics::delete_lyrics(&self.state.db, id).map_err(FfiError::from)?;
        Ok(())
    }

    /// Cari kandidat lirik di LRCLIB (panel manual).
    pub fn search_lrclib(&self, query: String) -> Result<Vec<AndroidLrclibCandidate>, FfiError> {
        let q = query.trim().to_string();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        if q.chars().count() > MAX_QUERY_LEN {
            return Err(FfiError::baru("kata kunci terlalu panjang"));
        }
        let hasil = self
            .runtime
            .block_on(lrclib::cari_lrclib(&q, None))
            .map_err(FfiError::baru)?;
        Ok(hasil.into_iter().map(peta_kandidat_lrclib).collect())
    }

    /// Simpan kandidat LRCLIB terpilih. `synced` diutamakan; `plain` dipakai
    /// kalau kandidat hanya punya teks polos. Offset lama dipertahankan.
    pub fn apply_lrclib_lyrics(
        &self,
        video_id: String,
        synced: Option<String>,
        plain: Option<String>,
    ) -> Result<AndroidLyrics, FfiError> {
        let id = video_id.trim();
        if id.is_empty() {
            return Err(FfiError::baru("video_id kosong"));
        }
        if !kaset_core::db::tracks::track_exists(&self.state.db, id).map_err(FfiError::from)? {
            return Err(FfiError::baru("lagu belum ada di pustaka lokal"));
        }
        let teks = synced
            .filter(|s| !s.trim().is_empty())
            .or_else(|| plain.filter(|s| !s.trim().is_empty()))
            .ok_or_else(|| FfiError::baru("kandidat tidak berisi lirik"))?;
        let offset = kaset_core::db::lyrics::get_lyrics(&self.state.db, id)
            .map_err(FfiError::from)?
            .map(|l| l.offset_ms)
            .unwrap_or(0);
        kaset_core::db::lyrics::set_lyrics_text(&self.state.db, id, &teks, "lrclib", Some(offset))
            .map_err(FfiError::from)?;
        Ok(peta_lirik(id.to_string(), &teks, "lrclib", offset))
    }

    /// Terjemahkan baris lirik; hasil sejajar indeks dengan `lines` lirik.
    /// Cache `lyrics_translations` dipakai lebih dulu supaya tidak memanggil
    /// jaringan dua kali untuk lagu yang sama.
    pub fn translate_lyrics(
        &self,
        video_id: String,
        target_lang: String,
    ) -> Result<Vec<String>, FfiError> {
        use kaset_core::lyrics::translate;
        let id = video_id.trim();
        if id.is_empty() {
            return Err(FfiError::baru("video_id kosong"));
        }
        let Some(l) =
            kaset_core::db::lyrics::get_lyrics(&self.state.db, id).map_err(FfiError::from)?
        else {
            return Err(FfiError::baru("lirik lagu ini belum tersedia"));
        };
        let lines: Vec<String> = kaset_core::lyrics::lrc::parse_lrc(&l.lrc)
            .lines
            .into_iter()
            .map(|b| b.text)
            .collect();
        if lines.is_empty() {
            return Ok(Vec::new());
        }
        let target = target_lang.trim().to_string();
        let hash = translate::calculate_lyrics_hash(&lines);
        if let Some(cache) = translate::get_cached_translation(&self.state.db, id, &target, &hash)
            .map_err(FfiError::from)?
        {
            return Ok(cache
                .lines
                .into_iter()
                .map(|o| o.unwrap_or_default())
                .collect());
        }
        let hasil = self
            .runtime
            .block_on(translate::translate_lyrics_lines(lines, &target))
            .map_err(FfiError::from)?;
        if let Err(e) =
            translate::save_cached_translation(&self.state.db, id, &target, &hash, &hasil)
        {
            tracing::warn!(error = %e, "gagal menyimpan cache terjemahan");
        }
        Ok(hasil
            .lines
            .into_iter()
            .map(|o| o.unwrap_or_default())
            .collect())
    }

    // ---------------------------------------------------------- riwayat cari

    /// Riwayat pencarian terbaru (maks 10), sudah diurutkan.
    pub fn list_search_history(&self) -> Result<Vec<String>, FfiError> {
        Ok(kaset_core::db::search_history::daftar(&self.state.db, 10)
            .map_err(FfiError::from)?
            .into_iter()
            .map(|i| i.query)
            .collect())
    }

    pub fn add_search_history(&self, query: String) -> Result<(), FfiError> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(());
        }
        kaset_core::db::search_history::catat(&self.state.db, q).map_err(FfiError::from)?;
        // Jaga tabel tetap kecil; UI hanya menampilkan 10.
        let _ = kaset_core::db::search_history::pangkas(&self.state.db, 50);
        Ok(())
    }

    pub fn remove_search_history(&self, query: String) -> Result<(), FfiError> {
        kaset_core::db::search_history::hapus(&self.state.db, &query)
            .map(|_| ())
            .map_err(FfiError::from)
    }

    pub fn clear_search_history(&self) -> Result<u64, FfiError> {
        kaset_core::db::search_history::kosongkan(&self.state.db)
            .map(|n| n as u64)
            .map_err(FfiError::from)
    }

    /// Saran katalog untuk dropdown pencarian (dipanggil setelah debounce UI).
    pub fn search_suggestions(&self, query: String) -> Result<Vec<String>, FfiError> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        if q.chars().count() > MAX_QUERY_LEN {
            return Err(FfiError::baru("kata kunci terlalu panjang"));
        }
        self.pastikan_katalog();
        let katalog = self.state.catalog();
        let hasil = self
            .runtime
            .block_on(katalog.suggestions(q))
            .map_err(FfiError::from)?;
        Ok(hasil.into_iter().take(8).collect())
    }

    /// Lagu lain dari artis yang sama (menu ⋮ → Lagu Terkait).
    pub fn fetch_related_tracks(&self, video_id: String) -> Result<Vec<AndroidTrack>, FfiError> {
        let id = video_id.trim();
        if id.is_empty() {
            return Err(FfiError::baru("video_id kosong"));
        }
        self.pastikan_katalog();
        let katalog = self.state.catalog();
        let hasil = self
            .runtime
            .block_on(kaset_core::rekomendasi::lagu_terkait(
                katalog.as_ref(),
                &self.state.db,
                id,
                12,
            ))
            .map_err(FfiError::from)?;
        Ok(hasil.iter().map(peta_track).collect())
    }

    /// Saran Beranda berbasis artis yang sering diputar.
    pub fn get_home_recommendations(&self) -> Result<Vec<AndroidTrack>, FfiError> {
        let kecualikan: HashSet<String> = kaset_core::db::library::list_favorites(&self.state.db)
            .map_err(FfiError::from)?
            .into_iter()
            .map(|t| t.video_id)
            .collect();
        self.pastikan_katalog();
        let katalog = self.state.catalog();
        let hasil = self
            .runtime
            .block_on(kaset_core::rekomendasi::saran_home(
                katalog.as_ref(),
                &self.state.db,
                &kecualikan,
                10,
            ))
            .map_err(FfiError::from)?;
        Ok(hasil.iter().map(peta_track).collect())
    }

    /// Susun ulang antrean dengan SMART shuffle (bobot riwayat).
    ///
    /// Lagu aktif selalu jadi hasil pertama, jadi service hanya perlu
    /// mengganti daftar dan mengembalikan `currentIndex` ke 0.
    pub fn smart_shuffle_tracks(
        &self,
        tracks: Vec<AndroidTrack>,
        aktif: i64,
    ) -> Result<Vec<AndroidTrack>, FfiError> {
        if tracks.len() < 2 {
            return Ok(tracks);
        }
        let ids: Vec<String> = tracks.iter().map(|t| t.video_id.clone()).collect();
        let artis: Vec<String> = tracks.iter().map(|t| t.artist.clone()).collect();
        let riwayat = kaset_core::db::listen::riwayat_untuk_shuffle(&self.state.db)
            .map_err(FfiError::from)?;
        let sekarang = kaset_core::db::now_ms();
        let urutan = kaset_core::queue::smart::susun(&kaset_core::queue::smart::Masukan {
            ids: &ids,
            artis: &artis,
            aktif: (aktif.max(0) as usize).min(tracks.len() - 1),
            riwayat: &riwayat,
            sekarang_ms: sekarang,
            seed: sekarang as u64 ^ 0x9E37_79B9_7F4A_7C15,
        });
        Ok(urutan
            .into_iter()
            .filter_map(|i| tracks.get(i).cloned())
            .collect())
    }
}

// ============================================================ akun & cloud A4
//
// Alur OAuth meniru `crates/kaset-desktop/src/auth_sync.rs` (Supabase PKCE),
// tetapi callback-nya deep link `kaset://auth/callback` — bukan loopback HTTP.
// Sesi disimpan sebagai `auth.json` di folder data aplikasi supaya proses yang
// dibunuh Android saat browser terbuka tetap bisa melanjutkan login.

/// Batas umur tombstone yang masih perlu dikirim ke cloud (kontrak sync §2).
const UMUR_TOMBSTONE_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const BERKAS_SESI: &str = "auth.json";
const BERKAS_PKCE: &str = "auth_pkce.json";
/// Baris CSV yang dicocokkan ke YouTube per impor. Pencarian berjalan per baris,
/// jadi daftar 500 lagu akan terasa seperti menggantung tanpa batas ini.
const BATAS_IMPOR_CSV: usize = 60;

/// Status akun Google + kesiapan cloud pada build yang sedang berjalan.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidAuthStatus {
    pub logged_in: bool,
    /// `false` kalau `KASET_SUPABASE_URL`/`KASET_SUPABASE_ANON_KEY` tidak
    /// disuntikkan saat build. UI wajib menampilkan pesan, bukan tombol mati.
    pub supabase_configured: bool,
    pub user_id: Option<String>,
    pub email: Option<String>,
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    /// Epoch milidetik; 0 kalau belum login.
    pub expires_at_ms: i64,
    /// Epoch milidetik sync terakhir yang berhasil; 0 kalau belum pernah.
    pub last_sync_ms: i64,
}

/// Ringkasan satu putaran sync dua arah.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidSyncResult {
    pub playlists_pulled: u32,
    pub playlists_pushed: u32,
    pub tracks_pulled: u32,
    pub tracks_pushed: u32,
    pub favorites_pulled: u32,
    pub favorites_pushed: u32,
    pub history_pulled: u32,
    pub history_pushed: u32,
    /// Potongan waktu dengar (`cloud_listen_events`) yang ikut tersinkron.
    pub listen_pulled: u32,
    pub listen_pushed: u32,
    pub synced_at_ms: i64,
    /// Bagian yang gagal tapi tidak menggagalkan seluruh sync.
    pub warnings: Vec<String>,
}

impl AndroidSyncResult {
    fn kosong() -> Self {
        Self {
            playlists_pulled: 0,
            playlists_pushed: 0,
            tracks_pulled: 0,
            tracks_pushed: 0,
            favorites_pulled: 0,
            favorites_pushed: 0,
            history_pulled: 0,
            history_pushed: 0,
            listen_pulled: 0,
            listen_pushed: 0,
            synced_at_ms: 0,
            warnings: Vec::new(),
        }
    }
}

/// Hasil impor CSV dari berkas yang dipilih lewat `ContentResolver`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidImportResult {
    pub playlist_id: String,
    pub playlist_name: String,
    /// Baris lagu yang terbaca dari CSV.
    pub total: u32,
    /// Baris yang berhasil dicocokkan ke YouTube dan disimpan.
    pub matched: u32,
    /// Baris yang dilewati (tidak ketemu / melewati batas waktu).
    pub skipped: u32,
    pub warnings: Vec<String>,
}

/// Ringkasan hasil sync playlist YouTube Liked (`youtube:LL`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiYouTubeLikedSyncReport {
    pub playlist_id: i64,
    pub total_scanned: u32,
    pub added: u32,
    pub already_present: u32,
    pub skipped_filtered: u32,
    pub synced_at: i64,
}

type Sesi = kaset_core::auth::Session;

#[derive(Debug, Serialize, Deserialize)]
struct PkceTersimpan {
    verifier: String,
    created_ms: i64,
}

/// Parameter yang dibaca dari URL callback, baik `?code=` (PKCE) maupun
/// `#access_token=` (implicit).
#[derive(Debug, Default, PartialEq, Eq)]
struct Callback {
    kode: Option<String>,
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    galat: Option<String>,
}

fn sekarang_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn iso_ke_ms(iso: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(iso)
        .map(|t| t.timestamp_millis())
        .unwrap_or(0)
}

fn ms_ke_iso(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Konfigurasi Supabase disuntikkan saat compile (CI: `env:` pada step
/// `cargo ndk`). Tanpa nilai itu aplikasi tetap jalan — hanya cloud yang mati.
fn supabase() -> Option<(String, String)> {
    let url = option_env!("KASET_SUPABASE_URL").or(option_env!("SUPABASE_URL"))?;
    let key = option_env!("KASET_SUPABASE_ANON_KEY").or(option_env!("SUPABASE_ANON_KEY"))?;
    let url = url.trim().trim_end_matches('/');
    let key = key.trim();
    if url.is_empty() || key.is_empty() {
        return None;
    }
    Some((url.to_string(), key.to_string()))
}

fn folder_data() -> Result<PathBuf, FfiError> {
    kaset_core::paths::data_dir().ok_or_else(|| FfiError::baru("folder data belum diinisialisasi"))
}

fn muat_sesi() -> Option<Sesi> {
    let path = folder_data().ok()?.join(BERKAS_SESI);
    let teks = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<Sesi>(&teks).ok()
}

fn simpan_sesi(sesi: &Sesi) -> Result<(), FfiError> {
    let path = folder_data()?.join(BERKAS_SESI);
    let json = serde_json::to_string_pretty(sesi)
        .map_err(|e| FfiError::baru(format!("sesi tidak bisa diserialisasi: {e}")))?;
    std::fs::write(&path, json).map_err(|e| FfiError::baru(format!("sesi tidak bisa ditulis: {e}")))
}

fn hapus_sesi() {
    if let Ok(dir) = folder_data() {
        let _ = std::fs::remove_file(dir.join(BERKAS_SESI));
        let _ = std::fs::remove_file(dir.join(BERKAS_PKCE));
    }
}

fn simpan_pkce(verifier: &str) -> Result<(), FfiError> {
    let path = folder_data()?.join(BERKAS_PKCE);
    let data = PkceTersimpan {
        verifier: verifier.to_string(),
        created_ms: sekarang_ms(),
    };
    let json = serde_json::to_string(&data)
        .map_err(|e| FfiError::baru(format!("pkce tidak bisa diserialisasi: {e}")))?;
    std::fs::write(&path, json).map_err(|e| FfiError::baru(format!("pkce tidak bisa ditulis: {e}")))
}

fn ambil_pkce() -> Option<String> {
    let path = folder_data().ok()?.join(BERKAS_PKCE);
    let teks = std::fs::read_to_string(&path).ok()?;
    // Single-use: hapus segera saat dibaca agar tidak bisa dipakai ulang.
    let _ = std::fs::remove_file(&path);
    let data = serde_json::from_str::<PkceTersimpan>(&teks).ok()?;
    // Verifier lebih tua dari 15 menit hampir pasti sisa login yang batal.
    if sekarang_ms() - data.created_ms > 15 * 60 * 1000 {
        return None;
    }
    Some(data.verifier)
}

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn pkce() -> Result<(String, String), FfiError> {
    let mut raw = [0u8; 32];
    getrandom::getrandom(&mut raw)
        .map_err(|e| FfiError::baru(format!("gagal membuat PKCE: {e}")))?;
    let verifier = b64url(&raw);
    use sha2::Digest;
    let challenge = b64url(&sha2::Sha256::digest(verifier.as_bytes()));
    Ok((verifier, challenge))
}

fn klien_http() -> Result<reqwest::Client, FfiError> {
    kaset_core::http_client::new_client_builder()
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| FfiError::baru(format!("gagal membuat HTTP client: {e}")))
}

/// Baca `?code=` dari deep link callback OAuth PKCE.
///
/// Menolak ketat scheme/host/path selain `kaset://auth/callback`, dan menolak
/// total `access_token` / `refresh_token` (implicit flow) baik di query maupun
/// fragment untuk mencegah session injection.
fn baca_callback(url: &str) -> Result<Callback, String> {
    let parsed =
        url::Url::parse(url.trim()).map_err(|e| format!("callback bukan URL valid: {e}"))?;
    if parsed.scheme() != "kaset"
        || parsed.host_str() != Some("auth")
        || parsed.path() != "/callback"
    {
        return Err("callback OAuth bukan kaset://auth/callback".to_string());
    }

    if let Some(frag) = parsed.fragment() {
        for (k, _) in url::form_urlencoded::parse(frag.as_bytes()) {
            if k == "access_token" || k == "refresh_token" {
                return Err("implicit token di fragment ditolak".to_string());
            }
        }
    }

    let mut out = Callback::default();
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "access_token" | "refresh_token" => {
                return Err("implicit token di query ditolak".to_string());
            }
            "code" => out.kode = Some(v.into_owned()),
            "error_description" | "error" => out.galat = Some(v.into_owned()),
            _ => {}
        }
    }
    Ok(out)
}

fn parse_session(text: &str) -> Result<Sesi, String> {
    kaset_core::auth::parse_session_payload(text).map_err(|e| e.to_string())
}

fn buat_url_oauth_google(
    redirect_uri: &str,
    scopes: Option<&str>,
    prompt_consent: bool,
) -> Result<String, FfiError> {
    let (base, _) = supabase().ok_or_else(|| {
        FfiError::baru("Supabase belum dikonfigurasi pada build ini (KASET_SUPABASE_URL/ANON_KEY)")
    })?;
    let redir = redirect_uri.trim();
    if redir.is_empty() {
        return Err(FfiError::baru("redirect_uri kosong"));
    }
    let (verifier, challenge) = pkce()?;
    simpan_pkce(&verifier)?;
    Ok(kaset_core::auth::build_google_oauth_url(
        &base,
        redir,
        &challenge,
        scopes,
        prompt_consent,
    ))
}

async fn tukar_code(
    client: &reqwest::Client,
    base: &str,
    key: &str,
    kode: &str,
    verifier: &str,
) -> Result<Sesi, String> {
    let body = serde_json::json!({ "auth_code": kode, "code_verifier": verifier }).to_string();
    let resp = client
        .post(format!("{base}/auth/v1/token?grant_type=pkce"))
        .header("apikey", key)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("token: {e}"))?;
    kaset_core::clock::sync_from_headers(resp.headers());
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("token {status}: {text}"));
    }
    parse_session(&text)
}

/// Profil dari access token — dipakai jalur implicit (`#access_token=`) yang
/// tidak membawa objek `user` seperti respons PKCE.
#[allow(dead_code)]
async fn profil(
    client: &reqwest::Client,
    base: &str,
    key: &str,
    token: &str,
) -> Result<(String, Option<String>, String, Option<String>), String> {
    let resp = client
        .get(format!("{base}/auth/v1/user"))
        .header("apikey", key)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("profil: {e}"))?;
    kaset_core::clock::sync_from_headers(resp.headers());
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("profil {status}: {text}"));
    }
    #[derive(Deserialize)]
    struct Meta {
        avatar_url: Option<String>,
        full_name: Option<String>,
        name: Option<String>,
    }
    #[derive(Deserialize)]
    struct User {
        id: String,
        email: Option<String>,
        user_metadata: Option<Meta>,
    }
    let u: User = serde_json::from_str(&text).map_err(|e| format!("profil tidak valid: {e}"))?;
    let meta = u.user_metadata.unwrap_or(Meta {
        avatar_url: None,
        full_name: None,
        name: None,
    });
    let name = meta
        .full_name
        .or(meta.name)
        .or_else(|| u.email.clone())
        .unwrap_or_else(|| "Pengguna Kaset".into());
    Ok((u.id, u.email, name, meta.avatar_url))
}

async fn segarkan(
    client: &reqwest::Client,
    base: &str,
    key: &str,
    sesi: &mut Sesi,
) -> Result<(), String> {
    if !sesi.kedaluwarsa() {
        return Ok(());
    }
    let body = serde_json::json!({ "refresh_token": sesi.refresh_token }).to_string();
    let resp = client
        .post(format!("{base}/auth/v1/token?grant_type=refresh_token"))
        .header("apikey", key)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("refresh: {e}"))?;
    kaset_core::clock::sync_from_headers(resp.headers());
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("refresh {status}: {text}"));
    }
    let mut baru = parse_session(&text)?;
    baru.merge_provider_token_from(sesi);
    *sesi = baru;
    let _ = simpan_sesi(sesi);
    Ok(())
}

/// Jumlah baris per halaman GET / batch POST saat sync ke Supabase PostgREST.
/// PostgREST membatasi 1000 baris per request secara default; tanpa paginasi
/// playlist besar (terutama bila ada tombstone lama) terpotong diam-diam.
const SYNC_PAGE_SIZE: usize = 500;
const SYNC_MAX_PAGES: usize = 50;

async fn panggil_semua<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    base: &str,
    key: &str,
    path: &str,
    token: &str,
) -> Result<Vec<T>, String> {
    let mut semua = Vec::new();
    let sep = if path.contains('?') { '&' } else { '?' };
    for page in 0..SYNC_MAX_PAGES {
        let offset = page * SYNC_PAGE_SIZE;
        let paged = format!("{path}{sep}limit={SYNC_PAGE_SIZE}&offset={offset}");
        let v = panggil(client, Method::GET, base, key, &paged, token, None, None).await?;
        let batch: Vec<T> = serde_json::from_value(v)
            .map_err(|e| format!("respons halaman sync tidak valid: {e}"))?;
        let count = batch.len();
        semua.extend(batch);
        if count < SYNC_PAGE_SIZE {
            break;
        }
    }
    Ok(semua)
}

async fn kirim_bertahap(
    client: &reqwest::Client,
    base: &str,
    key: &str,
    path: &str,
    token: &str,
    rows: Vec<serde_json::Value>,
    prefer: &str,
) -> Result<u32, String> {
    let mut terkirim = 0u32;
    for chunk in rows.chunks(SYNC_PAGE_SIZE) {
        panggil(
            client,
            Method::POST,
            base,
            key,
            path,
            token,
            Some(serde_json::Value::Array(chunk.to_vec())),
            Some(prefer),
        )
        .await?;
        terkirim = terkirim.saturating_add(chunk.len() as u32);
    }
    Ok(terkirim)
}

async fn panggil(
    client: &reqwest::Client,
    method: Method,
    base: &str,
    key: &str,
    path: &str,
    token: &str,
    body: Option<serde_json::Value>,
    prefer: Option<&str>,
) -> Result<serde_json::Value, String> {
    let mut req = client
        .request(method, format!("{base}/rest/v1/{path}"))
        .header("apikey", key)
        .header("Authorization", format!("Bearer {token}"));
    if let Some(p) = prefer {
        req = req.header("Prefer", p);
    }
    if let Some(b) = body {
        req = req
            .header("Content-Type", "application/json")
            .body(b.to_string());
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    kaset_core::clock::sync_from_headers(resp.headers());
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("{status}: {text}"));
    }
    if text.trim().is_empty() {
        return Ok(serde_json::Value::Null);
    }
    serde_json::from_str(&text).map_err(|e| format!("respons cloud tidak valid: {e}"))
}

#[derive(Debug, Clone, Deserialize)]
struct CloudPlaylist {
    client_uuid: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    cover_mode: Option<String>,
    #[serde(default)]
    cover_url: Option<String>,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct CloudTrack {
    playlist_client_uuid: String,
    video_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    duration_ms: Option<i64>,
    #[serde(default)]
    position: Option<i64>,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct CloudFavorite {
    video_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    duration_ms: Option<i64>,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct CloudHistory {
    video_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    duration_ms: Option<i64>,
    #[serde(default)]
    played_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct CloudListen {
    video_id: String,
    started_at: i64,
    delta_ms: i64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    duration_ms: Option<i64>,
}

/// Sync dua arah: playlist, lagu playlist, favorit, riwayat. Urutannya penting —
/// tombstone cloud diterapkan lebih dulu supaya push tidak menghidupkan baris
/// yang sudah dihapus perangkat lain (kontrak sync §2).
async fn sinkron(
    db: &kaset_core::db::Db,
    client: &reqwest::Client,
    base: &str,
    key: &str,
    sesi: &mut Sesi,
) -> Result<AndroidSyncResult, String> {
    segarkan(client, base, key, sesi).await?;
    let token = sesi.access_token.clone();
    let uid = sesi.user_id.clone();
    let mut r = AndroidSyncResult::kosong();
    // Tombstone yang dibuat sesudah sync sukses terakhir selalu dikirim, berapa
    // pun umurnya (offline > 30 hari tidak boleh membuat penghapusan hilang).
    let sync_terakhir = kaset_core::db::sync::last_sync(db).unwrap_or(0);
    let batas =
        kaset_core::db::sync::batas_tombstone_ms(sekarang_ms(), UMUR_TOMBSTONE_MS, sync_terakhir);
    // Turun ke `false` bila ada tarikan/pengiriman entitas utama yang gagal.
    // Hanya sync yang lengkap yang boleh memajukan `last_sync`.
    let mut lengkap = true;
    // Tarikan yang gagal berarti kita belum tahu keadaan cloud: mengirim data
    // lokal saat itu bisa menimpa baris cloud yang lebih baru (atau menghidupkan
    // kembali yang sudah dihapus perangkat lain), jadi push entitas itu dilewati.
    let mut tarik_playlist_ok = true;
    let mut tarik_lagu_ok = true;
    let mut tarik_favorit_ok = true;
    let select_pl = "client_uuid,name,description,cover_mode,cover_url,updated_at,deleted_at";

    // 1. Tombstone playlist dari cloud (berhalaman agar tidak terpotong batas 1000 PostgREST).
    match panggil_semua::<CloudPlaylist>(
        client,
        base,
        key,
        &format!(
            "cloud_playlists?user_id=eq.{uid}&deleted_at=not.is.null&select={select_pl}&order=client_uuid.asc"
        ),
        &token,
    )
    .await
    {
        Ok(rows) => {
            let mut gagal = 0_u32;
            for row in rows {
                let Some(del) = row.deleted_at else { continue };
                // LWW + penghapusan permanen yang benar-benar menghapus baris
                // lokal yang masih hidup (`hard_delete_by_uuid` saja hanya
                // menyentuh baris yang sudah soft-delete, sehingga playlist
                // yang dihapus di perangkat lain dihidupkan lagi oleh push).
                if kaset_core::db::sync::terapkan_tombstone_playlist(
                    db,
                    &row.client_uuid,
                    iso_ke_ms(&del),
                )
                .is_err()
                {
                    gagal += 1;
                }
            }
            if gagal > 0 {
                tarik_playlist_ok = false;
                r.warnings
                    .push(format!("playlist terhapus: {gagal} gagal diterapkan"));
            }
        }
        Err(e) => {
            tarik_playlist_ok = false;
            r.warnings.push(format!("tarik playlist terhapus: {e}"));
        }
    }

    // 2. Playlist hidup: tarik (LWW), lalu kirim yang lokal lebih baru.
    let cloud_pl = match panggil_semua::<CloudPlaylist>(
        client,
        base,
        key,
        &format!(
            "cloud_playlists?user_id=eq.{uid}&deleted_at=is.null&select={select_pl}&order=client_uuid.asc"
        ),
        &token,
    )
    .await
    {
        Ok(v) => v,
        Err(e) => {
            tarik_playlist_ok = false;
            r.warnings.push(format!("tarik playlist: {e}"));
            Vec::new()
        }
    };

    for c in &cloud_pl {
        let diterapkan = kaset_core::db::sync::apply_playlist(
            db,
            &c.client_uuid,
            &c.name,
            c.description.as_deref(),
            c.cover_mode.as_deref().unwrap_or("auto"),
            iso_ke_ms(&c.updated_at),
        )
        .unwrap_or(false);
        if diterapkan {
            r.playlists_pulled += 1;
        }
    }

    // Unduh cover kustom dari cloud bila cover_mode == "custom" & cover_url berubah/file belum ada.
    if let Some(cover_dir) = kaset_core::paths::playlist_covers_dir() {
        for c in &cloud_pl {
            if c.cover_mode.as_deref() != Some("custom") {
                continue;
            }
            let Some(url) = c.cover_url.as_deref().filter(|s| s.starts_with("https://")) else {
                continue;
            };
            let Ok(Some(id)) = playlist::id_by_uuid(db, &c.client_uuid) else {
                continue;
            };
            let Ok(lokal) = playlist::get(db, id) else {
                continue;
            };
            let file_ada = lokal
                .cover_path
                .as_deref()
                .is_some_and(|f| cover_dir.join(f).is_file());
            if lokal.cover_url.as_deref() == Some(url) && file_ada {
                continue;
            }
            if let Ok(bytes) = kaset_core::playlist_cover::download_image_bytes(client, url).await {
                let fname = kaset_core::playlist_cover::file_name_for(id);
                if std::fs::create_dir_all(&cover_dir).is_ok()
                    && std::fs::write(cover_dir.join(&fname), &bytes).is_ok()
                {
                    let _ = playlist::set_downloaded_cover(db, id, &fname, url);
                }
            }
        }
    }

    // Upload cover kustom lokal yang belum punya `cover_url` ke Supabase Storage.
    if let Some(cover_dir) = kaset_core::paths::playlist_covers_dir() {
        for p in playlist::list(db).unwrap_or_default() {
            if p.cover_mode != "custom" || p.cover_url.is_some() {
                continue;
            }
            let (Some(uuid), Some(cpath)) = (p.uuid.as_deref(), p.cover_path.as_deref()) else {
                continue;
            };
            let Ok(raw) = std::fs::read(cover_dir.join(cpath)) else {
                continue;
            };
            let jpeg = kaset_core::playlist_cover::process(&raw).unwrap_or(raw);
            let obj = format!("{uid}/playlists/{uuid}.jpg");
            if let Ok(url) = kaset_core::playlist_cover::upload_user_media(
                client,
                base,
                key,
                &token,
                &obj,
                jpeg,
                sekarang_ms(),
            )
            .await
            {
                let _ = playlist::set_cover_url(db, p.id, Some(&url));
            }
        }
    }

    let mut push_pl = Vec::new();
    for p in playlist::list(db).unwrap_or_default() {
        let Some(uuid) = p.uuid.clone() else { continue };
        push_pl.push(serde_json::json!({
            "user_id": uid,
            "client_uuid": uuid,
            "name": p.name,
            "description": p.description.clone().filter(|s| !s.is_empty()),
            "cover_mode": p.cover_mode,
            "cover_url": p.cover_url,
            "updated_at": ms_ke_iso(p.updated_at),
            "deleted_at": null,
        }));
    }
    if let Ok(tomb) = playlist::list_tombstones(db) {
        for t in tomb.into_iter().filter(|t| t.deleted_at >= batas) {
            push_pl.push(serde_json::json!({
                "user_id": uid,
                "client_uuid": t.uuid,
                "name": t.name,
                "description": t.description,
                "cover_mode": t.cover_mode,
                "updated_at": ms_ke_iso(t.deleted_at),
                "deleted_at": ms_ke_iso(t.deleted_at),
            }));
        }
    }
    if !tarik_playlist_ok {
        lengkap = false;
    } else if !push_pl.is_empty() {
        match kirim_bertahap(
            client,
            base,
            key,
            "cloud_playlists?on_conflict=user_id,client_uuid",
            &token,
            push_pl,
            "resolution=merge-duplicates,return=minimal",
        )
        .await
        {
            Ok(n) => r.playlists_pushed = n,
            Err(e) => {
                lengkap = false;
                r.warnings.push(format!("playlist: {e}"));
            }
        }
    }

    // 3. Lagu playlist (berhalaman + urut deterministik agar tidak terpotong di 1000 baris).
    let cloud_tr = match panggil_semua::<CloudTrack>(
        client,
        base,
        key,
        &format!(
            "cloud_playlist_tracks?user_id=eq.{uid}&select=playlist_client_uuid,video_id,title,artist,album,duration_ms,position,updated_at,deleted_at&order=playlist_client_uuid.asc,video_id.asc"
        ),
        &token,
    )
    .await
    {
        Ok(v) => v,
        Err(e) => {
            tarik_lagu_ok = false;
            r.warnings.push(format!("tarik lagu playlist: {e}"));
            Vec::new()
        }
    };

    let mut gagal_lagu = 0_u32;
    for ct in &cloud_tr {
        if let Some(del) = &ct.deleted_at {
            // Tombstone lagu: LWW (lagu yang ditambahkan lagi sesudah dihapus di
            // perangkat lain tidak ikut terhapus) dan benar-benar dibuang.
            if kaset_core::db::sync::terapkan_tombstone_track(
                db,
                &ct.playlist_client_uuid,
                &ct.video_id,
                iso_ke_ms(del),
            )
            .is_err()
            {
                gagal_lagu += 1;
            }
            continue;
        }
        let diterapkan = kaset_core::db::sync::apply_track(
            db,
            &kaset_core::db::sync::BarisTrackSync {
                playlist_uuid: &ct.playlist_client_uuid,
                video_id: &ct.video_id,
                title: &ct.title,
                artist: &ct.artist,
                album: ct.album.as_deref(),
                duration_ms: ct.duration_ms.unwrap_or(-1),
                position: ct.position.unwrap_or(-1),
                updated_at: iso_ke_ms(&ct.updated_at),
            },
        )
        .unwrap_or(false);
        if diterapkan {
            r.tracks_pulled += 1;
        }
    }
    if gagal_lagu > 0 {
        tarik_lagu_ok = false;
        r.warnings.push(format!(
            "lagu playlist terhapus: {gagal_lagu} gagal diterapkan"
        ));
    }

    let mut push_tr = Vec::new();
    for t in kaset_core::db::sync::tracks(db).unwrap_or_default() {
        push_tr.push(serde_json::json!({
            "user_id": uid,
            "playlist_client_uuid": t.playlist_uuid,
            "video_id": t.video_id,
            "title": t.title,
            "artist": t.artist,
            "album": t.album,
            "duration_ms": t.duration_ms,
            "position": t.position,
            "updated_at": ms_ke_iso(t.updated_at),
            "deleted_at": null,
        }));
    }
    if let Ok(tomb) = playlist::list_track_tombstones(db) {
        for t in tomb.into_iter().filter(|t| t.deleted_at >= batas) {
            push_tr.push(serde_json::json!({
                "user_id": uid,
                "playlist_client_uuid": t.playlist_uuid,
                "video_id": t.video_id,
                "title": t.title,
                "artist": t.artist,
                "album": t.album,
                "duration_ms": t.duration_ms,
                "position": t.position,
                "updated_at": ms_ke_iso(t.deleted_at),
                "deleted_at": ms_ke_iso(t.deleted_at),
            }));
        }
    }
    if !tarik_lagu_ok {
        lengkap = false;
    } else if !push_tr.is_empty() {
        match kirim_bertahap(
            client,
            base,
            key,
            "cloud_playlist_tracks?on_conflict=user_id,playlist_client_uuid,video_id",
            &token,
            push_tr,
            "resolution=merge-duplicates,return=minimal",
        )
        .await
        {
            Ok(n) => r.tracks_pushed = n,
            Err(e) => {
                lengkap = false;
                r.warnings.push(format!("lagu playlist: {e}"));
            }
        }
    }

    // 4. Favorit (berhalaman).
    let cloud_fav = match panggil_semua::<CloudFavorite>(
        client,
        base,
        key,
        &format!(
            "cloud_favorites?user_id=eq.{uid}&select=video_id,title,artist,album,duration_ms,updated_at,deleted_at&order=video_id.asc"
        ),
        &token,
    )
    .await
    {
        Ok(v) => v,
        Err(e) => {
            tarik_favorit_ok = false;
            r.warnings.push(format!("tarik favorit: {e}"));
            Vec::new()
        }
    };

    let mut gagal_favorit = 0_u32;
    for cf in &cloud_fav {
        if let Some(del) = &cf.deleted_at {
            if kaset_core::db::sync::terapkan_tombstone_favorit(db, &cf.video_id, iso_ke_ms(del))
                .is_err()
            {
                gagal_favorit += 1;
            }
            continue;
        }
        let diterapkan = kaset_core::db::sync::apply_favorite(
            db,
            &cf.video_id,
            &cf.title,
            &cf.artist,
            cf.album.as_deref(),
            cf.duration_ms,
            iso_ke_ms(&cf.updated_at),
        )
        .unwrap_or(false);
        if diterapkan {
            r.favorites_pulled += 1;
        }
    }
    if gagal_favorit > 0 {
        tarik_favorit_ok = false;
        r.warnings.push(format!(
            "favorit terhapus: {gagal_favorit} gagal diterapkan"
        ));
    }

    let mut push_fav = Vec::new();
    for f in kaset_core::db::sync::favorites(db).unwrap_or_default() {
        push_fav.push(serde_json::json!({
            "user_id": uid,
            "video_id": f.video_id,
            "title": f.title,
            "artist": f.artist,
            "album": f.album,
            "duration_ms": f.duration_ms,
            "updated_at": ms_ke_iso(f.updated_at),
            "deleted_at": null,
        }));
    }
    if let Ok(tomb) = kaset_core::db::library::list_tombstones(db) {
        for t in tomb.into_iter().filter(|t| t.deleted_at >= batas) {
            push_fav.push(serde_json::json!({
                "user_id": uid,
                "video_id": t.video_id,
                "title": t.title,
                "artist": t.artist,
                "album": t.album,
                "duration_ms": t.duration_ms,
                "updated_at": ms_ke_iso(t.deleted_at),
                "deleted_at": ms_ke_iso(t.deleted_at),
            }));
        }
    }
    if !tarik_favorit_ok {
        lengkap = false;
    } else if !push_fav.is_empty() {
        match kirim_bertahap(
            client,
            base,
            key,
            "cloud_favorites?on_conflict=user_id,video_id",
            &token,
            push_fav,
            "resolution=merge-duplicates,return=minimal",
        )
        .await
        {
            Ok(n) => r.favorites_pushed = n,
            Err(e) => {
                lengkap = false;
                r.warnings.push(format!("favorit: {e}"));
            }
        }
    }

    // 5. Riwayat: `played_at` asli, tidak pernah diganti `now()`.
    if let Ok(entries) = kaset_core::db::library::history_entries(db, 1000) {
        let rows: Vec<_> = entries
            .iter()
            .map(|h| {
                serde_json::json!({
                    "user_id": uid,
                    "video_id": h.video_id,
                    "title": h.title,
                    "artist": h.artist,
                    "album": h.album,
                    "duration_ms": h.duration_ms.unwrap_or(0) as i64,
                    "played_at": h.played_at,
                })
            })
            .collect();
        if !rows.is_empty() {
            match kirim_bertahap(
                client,
                base,
                key,
                "cloud_play_history?on_conflict=user_id,video_id,played_at",
                &token,
                rows,
                "resolution=ignore-duplicates,return=minimal",
            )
            .await
            {
                Ok(n) => r.history_pushed = n,
                Err(e) => r.warnings.push(format!("riwayat: {e}")),
            }
        }
    }

    if let Ok(v) = panggil(
        client,
        Method::GET,
        base,
        key,
        &format!(
            "cloud_play_history?user_id=eq.{uid}&select=video_id,title,artist,album,duration_ms,played_at&order=played_at.desc&limit=1000"
        ),
        &token,
        None,
        None,
    )
    .await
    {
        if let Ok(rows) = serde_json::from_value::<Vec<CloudHistory>>(v) {
            for h in rows {
                let entry = kaset_core::models::HistoryEntry {
                    video_id: h.video_id,
                    title: h.title,
                    artist: h.artist,
                    album: h.album,
                    duration_ms: h.duration_ms.filter(|d| *d >= 0).map(|d| d as u64),
                    played_at: h.played_at,
                };
                if kaset_core::db::library::import_history(db, &entry).unwrap_or(false) {
                    r.history_pulled += 1;
                }
            }
        }
    }

    // 6. Peristiwa dengar (stats): push lalu pull.
    // Idempoten dua arah — server punya UNIQUE(user_id, video_id, started_at)
    // dan `resolution=ignore-duplicates`, sedangkan `impor_event` menolak
    // pasangan yang sudah ada. Aman dipanggil berulang tanpa menggandakan
    // angka durasi dengar.
    if let Ok(events) = kaset_core::db::listen::ekspor_event(db, 0) {
        let rows: Vec<_> = events
            .iter()
            .map(|e| {
                serde_json::json!({
                    "user_id": uid,
                    "video_id": e.video_id,
                    "started_at": e.started_at,
                    "delta_ms": e.delta_ms,
                    "title": e.title,
                    "artist": e.artist,
                    "album": e.album,
                    "duration_ms": e.duration_ms,
                })
            })
            .collect();
        if !rows.is_empty() {
            match kirim_bertahap(
                client,
                base,
                key,
                "cloud_listen_events?on_conflict=user_id,video_id,started_at",
                &token,
                rows,
                "resolution=ignore-duplicates,return=minimal",
            )
            .await
            {
                Ok(n) => r.listen_pushed = n,
                Err(e) => r.warnings.push(format!("dengar: {e}")),
            }
        }
    }

    if let Ok(rows) = panggil_semua::<CloudListen>(
        client,
        base,
        key,
        &format!(
            "cloud_listen_events?user_id=eq.{uid}&select=video_id,started_at,delta_ms,title,artist,album,duration_ms&order=started_at.desc"
        ),
        &token,
    )
    .await
    {
        let events: Vec<kaset_core::db::listen::ListenEventSync> = rows
            .into_iter()
            .map(|e| kaset_core::db::listen::ListenEventSync {
                video_id: e.video_id,
                started_at: e.started_at,
                delta_ms: e.delta_ms,
                title: e.title,
                artist: e.artist,
                album: e.album,
                duration_ms: e.duration_ms.unwrap_or(0),
            })
            .collect();
        match kaset_core::db::listen::impor_event(db, &events) {
            Ok(n) => r.listen_pulled = n as u32,
            Err(e) => r.warnings.push(format!("dengar: {e}")),
        }
    }

    // 7. Sinkronisasi avatar akun dua arah lewat Supabase Storage `user-media/{uid}/avatar.jpg`.
    if let Some(data_dir) = kaset_core::paths::data_dir() {
        let avatar_file = data_dir.join("profil_avatar.jpg");
        let pending_upload = kaset_core::db::get_setting(db, "profil_avatar_pending_upload")
            .ok()
            .flatten()
            .as_deref()
            == Some("1");
        let reset_google = kaset_core::db::get_setting(db, "profil_avatar_reset_google")
            .ok()
            .flatten()
            .as_deref()
            == Some("1");
        let cached_url = kaset_core::db::get_setting(db, "profil_avatar_cached_url")
            .ok()
            .flatten();

        if pending_upload && avatar_file.is_file() {
            if let Ok(bytes) = std::fs::read(&avatar_file) {
                let obj = format!("{uid}/avatar.jpg");
                match kaset_core::playlist_cover::upload_user_media(
                    client,
                    base,
                    key,
                    &token,
                    &obj,
                    bytes,
                    sekarang_ms(),
                )
                .await
                {
                    Ok(url) => {
                        let body = serde_json::json!({
                            "user_id": uid,
                            "avatar_url": url,
                            "updated_at": ms_ke_iso(sekarang_ms()),
                        });
                        if panggil(
                            client,
                            reqwest::Method::POST,
                            base,
                            key,
                            "cloud_user_preferences?on_conflict=user_id",
                            &token,
                            Some(body),
                            Some("resolution=merge-duplicates,return=minimal"),
                        )
                        .await
                        .is_ok()
                        {
                            let _ = kaset_core::db::set_setting(
                                db,
                                "profil_avatar_pending_upload",
                                "0",
                            );
                            let _ =
                                kaset_core::db::set_setting(db, "profil_avatar_cached_url", &url);
                        }
                    }
                    Err(e) => r.warnings.push(format!("avatar: {e}")),
                }
            }
        } else if reset_google {
            let _ = kaset_core::db::set_setting(db, "profil_avatar_reset_google", "0");
            if let Some(ref google_url) = sesi.avatar_url {
                let body = serde_json::json!({
                    "user_id": uid,
                    "avatar_url": google_url,
                    "updated_at": ms_ke_iso(sekarang_ms()),
                });
                let _ = panggil(
                    client,
                    reqwest::Method::POST,
                    base,
                    key,
                    "cloud_user_preferences?on_conflict=user_id",
                    &token,
                    Some(body),
                    Some("resolution=merge-duplicates,return=minimal"),
                )
                .await;
                let _ = kaset_core::db::set_setting(db, "profil_avatar_cached_url", google_url);
            }
        } else if let Ok(v) = panggil(
            client,
            reqwest::Method::GET,
            base,
            key,
            &format!("cloud_user_preferences?user_id=eq.{uid}&select=avatar_url"),
            &token,
            None,
            None,
        )
        .await
        {
            #[derive(Deserialize)]
            struct CloudAvatarRow {
                avatar_url: Option<String>,
            }
            if let Ok(mut rows) = serde_json::from_value::<Vec<CloudAvatarRow>>(v) {
                if let Some(cloud_url) = rows
                    .pop()
                    .and_then(|row| row.avatar_url)
                    .map(|s| s.trim().to_string())
                    .filter(|s| s.starts_with("https://"))
                {
                    let perlu_unduh =
                        cached_url.as_deref() != Some(cloud_url.as_str()) || !avatar_file.is_file();
                    if perlu_unduh {
                        if let Ok(bytes) =
                            kaset_core::playlist_cover::download_image_bytes(client, &cloud_url)
                                .await
                        {
                            if std::fs::write(&avatar_file, &bytes).is_ok() {
                                let _ = kaset_core::db::set_setting(
                                    db,
                                    "profil_avatar_cached_url",
                                    &cloud_url,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    r.synced_at_ms = sekarang_ms();
    // Hanya sync lengkap yang memajukan penanda: kalau ada tarikan/pengiriman
    // yang gagal, sync berikutnya harus kembali mengirim tombstone sejak
    // penanda lama, bukan menganggapnya sudah terkirim.
    if lengkap {
        let _ = kaset_core::db::sync::set_last_sync(db, r.synced_at_ms);
    }
    Ok(r)
}

fn status_auth(sesi: Option<&Sesi>, db: &kaset_core::db::Db) -> AndroidAuthStatus {
    let last_sync_ms = kaset_core::db::sync::last_sync(db).unwrap_or(0);
    match sesi {
        Some(s) => AndroidAuthStatus {
            logged_in: true,
            supabase_configured: supabase().is_some(),
            user_id: Some(s.user_id.clone()),
            email: s.email.clone(),
            name: Some(s.name.clone()),
            avatar_url: s.avatar_url.clone(),
            expires_at_ms: s.expires_at.saturating_mul(1000),
            last_sync_ms,
        },
        None => AndroidAuthStatus {
            logged_in: false,
            supabase_configured: supabase().is_some(),
            user_id: None,
            email: None,
            name: None,
            avatar_url: None,
            expires_at_ms: 0,
            last_sync_ms,
        },
    }
}

#[uniffi::export]
impl KasetCoreHandle {
    // ------------------------------------------------------------- akun A4

    /// Status sesi lokal + kesiapan konfigurasi Supabase pada build ini.
    pub fn get_auth_status(&self) -> AndroidAuthStatus {
        status_auth(muat_sesi().as_ref(), &self.state.db)
    }

    /// URL OAuth Google (Supabase PKCE). Verifier disimpan di folder data
    /// supaya callback tetap bisa ditukar walau proses sempat dibekukan.
    pub fn build_google_oauth_url(&self, redirect_uri: String) -> Result<String, FfiError> {
        buat_url_oauth_google(&redirect_uri, None, false)
    }

    /// URL OAuth Google dengan scope `youtube.readonly` + `prompt=consent`
    /// untuk menarik playlist YouTube Liked (`LL`).
    pub fn build_google_oauth_url_youtube_liked(
        &self,
        redirect_uri: String,
    ) -> Result<String, FfiError> {
        buat_url_oauth_google(
            &redirect_uri,
            Some(kaset_core::import::youtube_liked::YOUTUBE_READONLY_SCOPE),
            true,
        )
    }

    /// Cek apakah sesi lokal memiliki `provider_token` Google yang masih valid.
    pub fn has_valid_youtube_token(&self) -> bool {
        muat_sesi()
            .and_then(|s| s.valid_provider_token().map(|_| ()))
            .is_some()
    }

    /// Tarik playlist YouTube Liked (`LL`) ke playlist lokal `"YouTube Liked"`.
    /// Mengembalikan error berawalan `NEEDS_REAUTH:` bila token hilang/kedaluwarsa
    /// atau scope Google tidak mencukupi.
    pub fn sync_youtube_liked(
        &self,
        music_only: bool,
    ) -> Result<FfiYouTubeLikedSyncReport, FfiError> {
        let sesi = muat_sesi().ok_or_else(|| {
            FfiError::baru("NEEDS_REAUTH: masuk dengan akun Google terlebih dahulu")
        })?;
        let token = sesi.valid_provider_token().ok_or_else(|| {
            FfiError::baru("NEEDS_REAUTH: token OAuth YouTube tidak ada atau kedaluwarsa")
        })?;
        match self
            .runtime
            .block_on(self.state.sync_youtube_liked(token, music_only))
        {
            Ok(r) => Ok(FfiYouTubeLikedSyncReport {
                playlist_id: r.playlist_id,
                total_scanned: r.total_scanned as u32,
                added: r.added as u32,
                already_present: r.already_present as u32,
                skipped_filtered: r.skipped_filtered as u32,
                synced_at: r.synced_at,
            }),
            Err(kaset_core::import::youtube_liked::YouTubeLikedError::NeedsReauth(msg)) => {
                Err(FfiError::baru(format!("NEEDS_REAUTH: {msg}")))
            }
            Err(e) => Err(FfiError::baru(e.to_string())),
        }
    }

    /// Proses deep link `kaset://auth/callback?code=…` atau `#access_token=…`.
    pub fn handle_oauth_callback(
        &self,
        callback_url: String,
    ) -> Result<AndroidAuthStatus, FfiError> {
        let (base, key) = supabase().ok_or_else(|| {
            FfiError::baru(
                "Supabase belum dikonfigurasi pada build ini (KASET_SUPABASE_URL/ANON_KEY)",
            )
        })?;
        let cb = baca_callback(&callback_url).map_err(FfiError::baru)?;
        if let Some(g) = cb.galat {
            return Err(FfiError::baru(format!("login ditolak: {g}")));
        }
        let client = klien_http()?;

        let kode = cb
            .kode
            .filter(|k| !k.trim().is_empty())
            .ok_or_else(|| FfiError::baru("callback tidak membawa authorization code PKCE"))?;
        let verifier = ambil_pkce().ok_or_else(|| {
            FfiError::baru("code verifier PKCE hilang atau kedaluwarsa; ulangi login")
        })?;
        let sesi = self
            .runtime
            .block_on(tukar_code(&client, &base, &key, &kode, &verifier))
            .map_err(FfiError::baru)?;

        let switched =
            kaset_core::seasonal_event::prepare_account_switch(&self.state.db, &sesi.user_id)
                .unwrap_or(false);
        if switched {
            let _ = std::fs::remove_file(self.state.data_dir.join("profil_avatar.jpg"));
        }
        simpan_sesi(&sesi)?;
        let _ = std::fs::remove_file(folder_data()?.join(BERKAS_PKCE));
        Ok(status_auth(Some(&sesi), &self.state.db))
    }

    /// Segarkan token bila hampir kedaluwarsa. Aman dipanggil saat startup.
    pub fn refresh_session_if_needed(&self) -> Result<AndroidAuthStatus, FfiError> {
        let mut sesi = match muat_sesi() {
            Some(s) => s,
            None => return Ok(status_auth(None, &self.state.db)),
        };
        if !sesi.kedaluwarsa() {
            return Ok(status_auth(Some(&sesi), &self.state.db));
        }
        let (base, key) = supabase().ok_or_else(|| {
            FfiError::baru(
                "Supabase belum dikonfigurasi pada build ini (KASET_SUPABASE_URL/ANON_KEY)",
            )
        })?;
        let client = klien_http()?;
        self.runtime
            .block_on(segarkan(&client, &base, &key, &mut sesi))
            .map_err(FfiError::baru)?;
        Ok(status_auth(Some(&sesi), &self.state.db))
    }

    /// Hapus sesi lokal serta seluruh identitas/progres per-akun agar akun baru tidak mewarisi state lama.
    pub fn sign_out(&self) -> Result<(), FfiError> {
        hapus_sesi();
        let _ = std::fs::remove_file(self.state.data_dir.join("profil_avatar.jpg"));
        let _ = kaset_core::seasonal_event::reset_account_local_state(&self.state.db);
        let _ = kaset_core::db::set_setting(
            &self.state.db,
            kaset_core::seasonal_event::SETTINGS_KEY_LAST_USER_ID,
            "",
        );
        Ok(())
    }

    // ------------------------------------------------------------- cloud A4

    /// Sync dua arah playlist, lagu playlist, favorit, dan riwayat.
    pub fn sync_now(&self) -> Result<AndroidSyncResult, FfiError> {
        let (base, key) = supabase().ok_or_else(|| {
            FfiError::baru(
                "Supabase belum dikonfigurasi pada build ini (KASET_SUPABASE_URL/ANON_KEY)",
            )
        })?;
        let mut sesi =
            muat_sesi().ok_or_else(|| FfiError::baru("belum masuk dengan akun Google"))?;
        let client = klien_http()?;
        let _ = self
            .runtime
            .block_on(kaset_core::remote_config::fetch_dan_simpan_recap_config(
                &self.state.db,
                &client,
                &base,
                &key,
            ));
        let hasil = self
            .runtime
            .block_on(sinkron(&self.state.db, &client, &base, &key, &mut sesi))
            .map_err(FfiError::baru)?;
        simpan_sesi(&sesi)?;
        Ok(hasil)
    }

    // ------------------------------------------------------------- impor A4

    /// Impor CSV dari isi teks (bukan path) — `content://` tidak pernah sampai
    /// ke Rust, jadi tidak ada bug URI Android di parser.
    pub fn import_csv_playlist(
        &self,
        playlist_name: String,
        csv_content: String,
    ) -> Result<AndroidImportResult, FfiError> {
        self.impor_csv(playlist_name, csv_content, true)
    }

    /// Simpan LRC kustom untuk satu lagu, langsung mengembalikan hasil parse.
    pub fn import_custom_lyrics(
        &self,
        video_id: String,
        lrc_content: String,
    ) -> Result<AndroidLyrics, FfiError> {
        let id = video_id.trim();
        if id.is_empty() {
            return Err(FfiError::baru("video_id kosong"));
        }
        if lrc_content.trim().is_empty() {
            return Err(FfiError::baru("berkas lirik kosong"));
        }
        if !kaset_core::db::tracks::track_exists(&self.state.db, id).map_err(FfiError::from)? {
            return Err(FfiError::baru("lagu belum ada di pustaka lokal"));
        }
        kaset_core::db::lyrics::set_lyrics_text(&self.state.db, id, &lrc_content, "impor", None)
            .map_err(FfiError::from)?;
        Ok(peta_lirik(id.to_string(), &lrc_content, "impor", 0))
    }
}

impl KasetCoreHandle {
    /// Inti impor CSV. `naikkan_katalog` dipisah supaya unit test bisa memakai
    /// katalog mock tanpa menyentuh jaringan.
    fn impor_csv(
        &self,
        nama: String,
        isi: String,
        naikkan_katalog: bool,
    ) -> Result<AndroidImportResult, FfiError> {
        let nama: String = {
            let n = nama.trim();
            if n.is_empty() {
                "Impor CSV".to_string()
            } else {
                n.chars().take(80).collect()
            }
        };

        let lagu = kaset_core::import::parse_csv(&isi).map_err(FfiError::from)?;
        let lagu = kaset_core::import::dedupe(lagu);
        if lagu.is_empty() {
            return Err(FfiError::baru("berkas CSV tidak berisi lagu yang dikenali"));
        }

        if naikkan_katalog {
            self.pastikan_katalog();
        }
        let katalog = self.state.catalog();
        let total = lagu.len() as u32;
        let mut dipilih: Vec<Track> = Vec::new();
        let mut terpakai: HashSet<String> = HashSet::new();
        let mut warnings: Vec<String> = Vec::new();
        let mut skipped = 0u32;
        let mulai = Instant::now();

        for row in lagu.iter() {
            if dipilih.len() >= BATAS_IMPOR_CSV || mulai.elapsed() > Duration::from_secs(90) {
                skipped += 1;
                continue;
            }
            let q = format!("{} {}", row.judul.trim(), row.artis.trim())
                .trim()
                .to_string();
            if q.is_empty() {
                skipped += 1;
                continue;
            }
            let cari = self.runtime.block_on(async {
                match tokio::time::timeout(Duration::from_secs(12), katalog.search(&q)).await {
                    Ok(Ok(h)) => Ok(h),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(_) => Err("pencarian timeout (12 dtk)".to_string()),
                }
            });
            let hasil = match cari {
                Ok(h) => h,
                Err(e) => {
                    warnings.push(format!("baris {}: {e}", row.baris));
                    skipped += 1;
                    continue;
                }
            };
            match pilih_hasil(&hasil.tracks, row.durasi_ms) {
                Some(t) if terpakai.insert(t.video_id.clone()) => dipilih.push(t),
                _ => skipped += 1,
            }
        }

        if dipilih.is_empty() {
            return Err(FfiError::baru(
                "tidak ada lagu CSV yang cocok di YouTube (periksa koneksi)",
            ));
        }

        let hasil =
            playlist::impor_lagu(&self.state.db, None, &nama, &dipilih).map_err(FfiError::from)?;

        Ok(AndroidImportResult {
            playlist_id: hasil.playlist_id.to_string(),
            playlist_name: nama,
            total,
            matched: dipilih.len() as u32,
            skipped,
            warnings,
        })
    }
}

/// Pilih hasil pencarian terbaik: durasi terdekat dulu (±10 dtk), lalu yang
/// pertama. Pencocokan penuh ada di `kaset-core::import::cocok` (butuh katalog
/// lengkap); di Android cukup heuristik ini supaya impor tidak menggantung.
fn pilih_hasil(hasil: &[Track], durasi_ms: Option<i64>) -> Option<Track> {
    let pertama = hasil.first()?;
    if let Some(d) = durasi_ms.filter(|d| *d > 0) {
        if let Some(t) = hasil.iter().find(|t| {
            t.duration_ms
                .map(|x| (x as i64 - d).abs() <= 10_000)
                .unwrap_or(false)
        }) {
            return Some(t.clone());
        }
    }
    Some(pertama.clone())
}

/// Parse LRC sekali di sini; Kotlin cukup membaca `lines`.
fn peta_lirik(video_id: String, teks: &str, sumber: &str, offset_ms: i64) -> AndroidLyrics {
    let parsed = kaset_core::lyrics::lrc::parse_lrc(teks);
    AndroidLyrics {
        video_id,
        text: teks.to_string(),
        synced: parsed.is_synced,
        source: sumber.to_string(),
        offset_ms,
        lines: parsed
            .lines
            .into_iter()
            .map(|l| AndroidLyricLine {
                time_ms: l.time_ms,
                text: l.text,
                romanized: l.romanized,
            })
            .collect(),
    }
}

impl KasetCoreHandle {
    /// Upgrade katalog nyata sekali. Gagal jaringan bukan error fatal: pencarian
    /// tetap memakai mock dan pengguna melihat hasil terbatas.
    fn pastikan_katalog(&self) {
        if self.state.catalog_is_live() {
            return;
        }
        let _ = self.runtime.block_on(self.state.upgrade_catalog());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uji::kunci_data;

    fn contoh_track() -> Track {
        Track {
            video_id: "abc123".to_string(),
            title: "Contoh Lagu".to_string(),
            artist: "Artis".to_string(),
            album: Some("Album".to_string()),
            duration_ms: Some(245_000),
            cover_key: Track::cover_key_for("abc123"),
        }
    }

    #[test]
    fn cover_playlist_jadi_url_coil() {
        let pl = Playlist {
            cover_url: None,
            id: 1,
            uuid: None,
            name: "Campur".to_string(),
            track_count: 5,
            created_at: 0,
            updated_at: 0,
            cover_keys: vec![
                "v:aaa".to_string(),
                "v:bbb".to_string(),
                "v:ccc".to_string(),
                "v:ddd".to_string(),
                "v:eee".to_string(),
            ],
            description: None,
            cover_mode: "auto".to_string(),
            cover_path: None,
            source_id: None,
        };
        let hasil = peta_playlist(&pl);
        assert_eq!(hasil.cover_urls.len(), 4, "mosaik maksimal 2x2");
        assert_eq!(
            hasil.cover_urls[0],
            "https://i.ytimg.com/vi/aaa/hqdefault.jpg"
        );
        assert_eq!(
            hasil.cover_urls[3],
            "https://i.ytimg.com/vi/ddd/hqdefault.jpg"
        );

        let generatif = peta_playlist(&Playlist {
            cover_mode: "generative".to_string(),
            ..pl
        });
        assert!(
            generatif.cover_urls.is_empty(),
            "mode generatif digambar UI"
        );
    }

    fn contoh_android_track(id: &str) -> AndroidTrack {
        AndroidTrack {
            video_id: id.to_string(),
            title: format!("Lagu {id}"),
            artist: "Artis".to_string(),
            album: Some("Album".to_string()),
            duration_ms: Some(245_000),
            cover_key: Track::cover_key_for(id),
            cover_url: cover_url(id),
        }
    }

    #[test]
    fn peta_track_mempertahankan_seluruh_field() {
        let t = contoh_track();
        let a = peta_track(&t);
        assert_eq!(a.video_id, "abc123");
        assert_eq!(a.title, "Contoh Lagu");
        assert_eq!(a.artist, "Artis");
        assert_eq!(a.album.as_deref(), Some("Album"));
        assert_eq!(a.duration_ms, Some(245_000));
        assert_eq!(a.cover_key, "v:abc123");
        assert_eq!(a.cover_url, "https://i.ytimg.com/vi/abc123/hqdefault.jpg");
    }

    #[test]
    fn init_membuat_handle_dan_ping_membaca_db_kosong() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");
        let ping = handle.ping();
        assert!(ping.contains("tracks=0"), "ping tak terduga: {ping}");
        assert!(ping.contains("playlists=0"), "ping tak terduga: {ping}");
        assert!(ping.contains("kaset-core"), "ping tak terduga: {ping}");
        assert!(handle.list_playlists().expect("playlist").is_empty());
    }

    #[test]
    fn simpan_dan_muat_antrean_bolak_balik() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");

        let lagu = vec![contoh_android_track("aaa"), contoh_android_track("bbb")];
        handle
            .save_queue(lagu.clone(), 1, false, "all".to_string())
            .expect("simpan antrean");

        let q = handle.load_queue().expect("muat antrean").expect("ada");
        assert_eq!(q.tracks.len(), 2);
        assert_eq!(q.tracks[1].video_id, "bbb");
        assert_eq!(q.current_index, 1);
        assert_eq!(q.repeat, "all");

        handle
            .record_play(contoh_android_track("aaa"))
            .expect("catat riwayat");
    }

    #[test]
    fn terlihat_tersinkron_hanya_untuk_lrc_bertimestamp() {
        assert!(terlihat_tersinkron("[00:12.34] baris lirik"));
        assert!(!terlihat_tersinkron("baris lirik biasa"));
    }

    #[test]
    fn crud_playlist_lewat_ffi() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");

        let pl = handle
            .create_playlist("  Mix Malam ".to_string())
            .expect("buat");
        assert_eq!(pl.name, "Mix Malam");
        assert_eq!(pl.track_count, 0);

        handle
            .add_track_to_playlist(pl.id.clone(), contoh_android_track("aaa"))
            .expect("tambah lagu");
        handle
            .add_track_to_playlist(pl.id.clone(), contoh_android_track("bbb"))
            .expect("tambah lagu 2");

        let daftar = handle.list_playlists().expect("daftar");
        assert_eq!(daftar.len(), 1);
        assert_eq!(daftar[0].track_count, 2);

        let lagu = handle
            .get_playlist_tracks(pl.id.clone())
            .expect("isi playlist");
        assert_eq!(lagu.len(), 2);

        assert!(handle
            .remove_track_from_playlist(pl.id.clone(), "aaa".to_string())
            .expect("hapus lagu"));
        assert_eq!(
            handle
                .get_playlist_tracks(pl.id.clone())
                .expect("isi")
                .len(),
            1
        );

        let diubah = handle
            .rename_playlist(pl.id.clone(), "Mix Pagi".to_string())
            .expect("rename");
        assert_eq!(diubah.name, "Mix Pagi");

        handle.delete_playlist(pl.id).expect("hapus playlist");
        assert!(handle.list_playlists().expect("daftar").is_empty());

        assert!(handle.create_playlist("   ".to_string()).is_err());
        assert!(handle.delete_playlist("bukan-angka".to_string()).is_err());
    }

    #[test]
    fn suka_dan_riwayat_lewat_ffi() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");

        let lagu = contoh_android_track("aaa");
        assert!(!handle.is_liked("aaa".to_string()).expect("cek suka"));

        assert!(handle.toggle_like(lagu.clone()).expect("suka"));
        assert!(handle.is_liked("aaa".to_string()).expect("cek suka"));
        assert_eq!(handle.list_liked_tracks().expect("daftar suka").len(), 1);

        assert!(!handle.toggle_like(lagu.clone()).expect("batal suka"));
        assert!(handle.list_liked_tracks().expect("daftar suka").is_empty());

        handle.record_play(lagu.clone()).expect("catat putar");
        let riwayat = handle.get_recent_tracks(10).expect("riwayat");
        assert_eq!(riwayat.len(), 1);
        assert_eq!(riwayat[0].video_id, "aaa");
    }

    #[test]
    fn peta_lirik_memecah_baris_bertimestamp() {
        let lirik = peta_lirik(
            "abc123".to_string(),
            "[00:01.00]Satu\n[00:03.50]Dua\n\nTeks polos",
            "lrclib",
            0,
        );
        assert!(lirik.synced);
        assert_eq!(lirik.lines.len(), 2);
        assert_eq!(lirik.lines[0].time_ms, 1000);
        assert_eq!(lirik.lines[1].text, "Dua");
        assert_eq!(lirik.lines[1].time_ms, 3500);

        let polos = peta_lirik("x".to_string(), "tanpa waktu", "manual", 0);
        assert!(!polos.synced);
        assert_eq!(polos.lines.len(), 1);
        assert_eq!(polos.lines[0].time_ms, 0);
    }

    #[test]
    fn callback_oauth_membaca_kode_dan_menolak_implicit_atau_url_salah() {
        // 1. Implicit fragment ditolak.
        assert!(
            baca_callback("kaset://auth/callback#access_token=evil&refresh_token=evil").is_err()
        );

        // 2. Implicit query ditolak.
        assert!(baca_callback("kaset://auth/callback?access_token=evil").is_err());

        // 3. Path/host/scheme salah ditolak.
        assert!(baca_callback("kaset://auth/other?code=abc").is_err());
        assert!(baca_callback("kaset://evil/callback?code=abc").is_err());
        assert!(baca_callback("https://auth/callback?code=abc").is_err());
        assert!(baca_callback("bukan url").is_err());

        // 4. Valid PKCE callback lolos ke tahap tukar token.
        let kode = baca_callback("kaset://auth/callback?code=abc-123&state=xyz").expect("parse");
        assert_eq!(kode.kode.as_deref(), Some("abc-123"));
        assert!(kode.access_token.is_none());

        let tolak = baca_callback("kaset://auth/callback?error=access_denied").expect("parse");
        assert_eq!(tolak.galat.as_deref(), Some("access_denied"));
    }

    #[test]
    fn callback_oauth_tanpa_pending_pkce_ditolak() {
        let _kunci = kunci_data();
        // Pastikan tidak ada auth_pkce.json aktif.
        assert!(ambil_pkce().is_none());

        // Jika ada, ambil_pkce() bersifat single-use (langsung terhapus).
        simpan_pkce("verifier-rahasia").expect("simpan pkce");
        assert_eq!(ambil_pkce().as_deref(), Some("verifier-rahasia"));
        assert!(ambil_pkce().is_none());
    }

    #[test]
    fn status_auth_kosong_saat_belum_login() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");
        let status = handle.get_auth_status();
        assert!(!status.logged_in);
        assert!(status.user_id.is_none());
        assert_eq!(status.expires_at_ms, 0);
        assert_eq!(status.last_sync_ms, 0);

        // Keluar saat belum login tetap aman.
        handle.sign_out().expect("keluar");
        assert!(!handle.get_auth_status().logged_in);
    }

    #[test]
    fn impor_csv_dari_string_membuat_playlist() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");

        let csv = "Track Name,Artist Name(s),Album Name,Duration (ms)\n\
                   Contoh Lagu,Artis,Album,245000\n\
                   Lagu Kedua,Artis Lain,Album Lain,180000\n";
        // `false` = jangan upgrade katalog: mock dipakai supaya test tidak
        // menyentuh jaringan.
        let hasil = handle
            .impor_csv("Mix Malam".to_string(), csv.to_string(), false)
            .expect("impor csv");

        assert_eq!(hasil.total, 2);
        assert!(hasil.matched >= 1);
        assert_eq!(hasil.playlist_name, "Mix Malam");

        let daftar = handle.list_playlists().expect("playlist");
        assert_eq!(daftar.len(), 1);
        assert_eq!(daftar[0].name, "Mix Malam");
        assert!(daftar[0].track_count >= 1);

        // CSV kosong harus gagal dengan pesan jelas, bukan playlist kosong.
        assert!(handle
            .impor_csv("X".to_string(), "judul,artis\n".to_string(), false)
            .is_err());
    }

    #[test]
    fn lirik_kustom_disimpan_dan_dibaca_ulang() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");

        // Lagu harus ada dulu (FK `lyrics.video_id`).
        handle
            .record_play(contoh_android_track("lrc1"))
            .expect("catat putar");

        let lrc = "[00:01.00]Satu\n[00:04.20]Dua";
        let lirik = handle
            .import_custom_lyrics("lrc1".to_string(), lrc.to_string())
            .expect("impor lirik");
        assert!(lirik.synced);
        assert_eq!(lirik.source, "impor");
        assert_eq!(lirik.lines.len(), 2);
        assert_eq!(lirik.lines[1].time_ms, 4200);

        // Panggilan kedua harus membaca cache, bukan jaringan.
        let ulang = handle
            .get_or_fetch_lyrics("lrc1".to_string(), "x".into(), "y".into(), None)
            .expect("baca lirik")
            .expect("ada");
        assert_eq!(ulang.text, lrc);
        assert_eq!(ulang.source, "impor");

        // Lagu yang belum dikenal ditolak dengan pesan jelas.
        assert!(handle
            .import_custom_lyrics("tidak-ada".to_string(), lrc.to_string())
            .is_err());
    }

    #[test]
    fn offset_lirik_disimpan_dan_mempengaruhi_record() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");
        handle
            .record_play(contoh_android_track("off1"))
            .expect("catat putar");

        // Belum ada lirik: offset harus ditolak, bukan diam-diam hilang.
        assert!(handle.set_lyrics_offset("off1".to_string(), 250).is_err());

        handle
            .import_custom_lyrics("off1".to_string(), "[00:01.00]Satu".to_string())
            .expect("impor lirik");

        let naik = handle
            .set_lyrics_offset("off1".to_string(), 300)
            .expect("set offset");
        assert_eq!(naik.offset_ms, 300);

        let ulang = handle
            .get_or_fetch_lyrics("off1".to_string(), "x".into(), "y".into(), None)
            .expect("baca")
            .expect("ada");
        assert_eq!(ulang.offset_ms, 300, "offset harus persisten di DB");

        // Batas ±60 dtk dijaga di FFI.
        let batas = handle
            .set_lyrics_offset("off1".to_string(), 999_000)
            .expect("set offset batas");
        assert_eq!(batas.offset_ms, 60_000);
    }

    #[test]
    fn hapus_lirik_menghilangkan_cache() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");
        handle
            .record_play(contoh_android_track("del1"))
            .expect("catat putar");
        handle
            .import_custom_lyrics("del1".to_string(), "[00:02.00]Hapus".to_string())
            .expect("impor");

        handle.delete_lyrics("del1".to_string()).expect("hapus");
        // Cache DB harus benar-benar hilang (fetch ulang jadi tanggung jawab UI).
        assert!(kaset_core::db::lyrics::get_lyrics(&handle.state.db, "del1")
            .expect("baca db")
            .is_none());
    }

    #[test]
    fn riwayat_cari_lewat_ffi() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");
        assert!(handle.list_search_history().expect("kosong").is_empty());

        handle
            .add_search_history("Radiohead".to_string())
            .expect("tambah");
        handle
            .add_search_history("  radiohead ".to_string())
            .expect("tambah normalisasi");
        handle
            .add_search_history("Daft Punk".to_string())
            .expect("tambah");

        let riwayat = handle.list_search_history().expect("daftar");
        assert_eq!(
            riwayat.len(),
            2,
            "normalisasi tidak menggandakan: {riwayat:?}"
        );
        assert!(riwayat.iter().any(|q| q == "Daft Punk"));

        handle
            .remove_search_history("radiohead".to_string())
            .expect("hapus");
        assert_eq!(handle.list_search_history().expect("daftar").len(), 1);

        assert_eq!(
            handle.clear_search_history().expect("kosongkan"),
            1,
            "satu baris tersisa dihapus"
        );
        assert!(handle.list_search_history().expect("daftar").is_empty());
    }

    #[test]
    fn smart_shuffle_menaruh_lagu_aktif_di_depan() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");
        let daftar: Vec<AndroidTrack> = ["s1", "s2", "s3", "s4"]
            .iter()
            .map(|id| contoh_android_track(id))
            .collect();

        let hasil = handle
            .smart_shuffle_tracks(daftar.clone(), 2)
            .expect("smart shuffle");
        assert_eq!(hasil.len(), daftar.len());
        assert_eq!(hasil[0].video_id, "s3", "lagu aktif tetap di posisi 0");
        let set: HashSet<&str> = hasil.iter().map(|t| t.video_id.as_str()).collect();
        assert_eq!(set.len(), 4, "tidak ada lagu hilang/duplikat");
    }

    #[test]
    fn kandidat_lrclib_dipetakan_lengkap() {
        let k = lrclib::KandidatLirik {
            id: Some(42),
            track_name: "Judul".into(),
            artist_name: "Artis".into(),
            album_name: Some("Album".into()),
            duration: Some(213.0),
            instrumental: false,
            synced: true,
            lrc: "[00:01.00]Satu".into(),
        };
        let a = peta_kandidat_lrclib(k);
        assert_eq!(a.id, Some(42));
        assert_eq!(a.track_name, "Judul");
        assert_eq!(a.album_name.as_deref(), Some("Album"));
        assert!(a.synced);
        assert_eq!(a.lrc, "[00:01.00]Satu");
    }

    #[test]
    fn record_listen_delta_menambah_statistik() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");
        let track = contoh_android_track("stat1");
        let now = kaset_core::db::now_ms();
        handle
            .record_listen_delta(track, 35_000, now - 35_000)
            .expect("record listen delta");
        let stats = handle
            .get_listening_stats("all".into())
            .expect("get listening stats");
        assert_eq!(stats.total_ms, 35_000);
        assert_eq!(stats.total_putaran, 1);
        assert_eq!(stats.lagu_unik, 1);
    }

    #[test]
    fn parse_session_ffi_menjaga_provider_token_dan_merge() {
        let pkce_json = r#"{
            "access_token":"at","refresh_token":"rt","expires_in":3600,
            "provider_token":"ya29.ffi-token",
            "user":{"id":"u1","email":"chelo@kaset.id","user_metadata":{"full_name":"Chelo"}}
        }"#;
        let sesi = parse_session(pkce_json).expect("parse session");
        assert_eq!(sesi.valid_provider_token(), Some("ya29.ffi-token"));

        let refresh_json = r#"{
            "access_token":"at2","refresh_token":"rt2","expires_in":3600,
            "user":{"id":"u1","email":"chelo@kaset.id"}
        }"#;
        let mut refreshed = parse_session(refresh_json).expect("parse refresh");
        refreshed.merge_provider_token_from(&sesi);
        assert_eq!(refreshed.valid_provider_token(), Some("ya29.ffi-token"));
    }

    #[test]
    fn youtube_liked_tanpa_sesi_mengembalikan_needs_reauth() {
        let _kunci = kunci_data();
        let dir = tempfile::tempdir().expect("tempdir");
        let handle =
            KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init handle");
        let _ = handle.sign_out();
        assert!(!handle.has_valid_youtube_token());

        let err = handle
            .sync_youtube_liked(true)
            .expect_err("harus NEEDS_REAUTH tanpa sesi");
        assert!(err.to_string().contains("NEEDS_REAUTH:"), "{err:?}");
    }
}
