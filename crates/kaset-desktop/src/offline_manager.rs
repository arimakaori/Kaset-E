//! Manajer antrean unduhan offline Desktop (Phase 4B-2B).
//!
//! Semua kerja jaringan/disk berjalan di tokio runtime milik aplikasi; UI hanya
//! membaca `snapshot()` dari loop poll 250 ms. Maksimal 2 unduhan paralel,
//! pembatalan per `video_id` lewat `AtomicBool` (pola FFI Android/core), dan
//! setiap jalur keluar worker WAJIB membersihkan `queued_ids`/`downloading_ids`
//! agar status tombol tidak pernah menggantung di `MENGUNDUH`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use kaset_core::db;
use kaset_core::models::Quality;
use kaset_core::offline as core_offline;
use kaset_core::state::AppState;
use tokio::sync::Semaphore;

use crate::covers;

/// Batas unduhan bersamaan.
const MAKS_PARALEL: usize = 2;
/// Interval backfill cover saat startup (hanya entri tanpa file).
const JEDA_BACKFILL_MS: u64 = 120;

/// Satu baris lagu offline untuk UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfflineRow {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: i64,
    pub cover_url: String,
    pub file_size_bytes: i64,
}

/// Snapshot beku untuk rendering.
#[derive(Clone, Debug, Default)]
pub struct OfflineSnapshot {
    pub offline_ids: HashSet<String>,
    pub tracks: Vec<OfflineRow>,
    pub downloading_ids: HashSet<String>,
    pub queued_ids: HashSet<String>,
    pub failed_ids: HashSet<String>,
    pub total_bytes: i64,
}

impl OfflineSnapshot {
    pub fn jumlah(&self) -> usize {
        self.tracks.len()
    }
}

/// Permintaan unduhan dari UI.
#[derive(Clone, Debug)]
pub struct UnduhPermintaan {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: i64,
    pub cover_url: String,
}

/// Status offline satu lagu (badge baris + menu aksi).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTrack {
    Belum,
    Mengunduh,
    Tersimpan,
}

/// Status tombol unduh playlist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusPlaylist {
    Belum,
    Mengunduh,
    Selesai,
    Parsial,
}

/// Progres playlist berbasis `video_id` unik.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProgresPlaylist {
    pub total: usize,
    pub terunduh: usize,
    pub aktif: usize,
}

impl ProgresPlaylist {
    pub fn status(&self) -> StatusPlaylist {
        if self.total == 0 {
            StatusPlaylist::Belum
        } else if self.aktif > 0 {
            StatusPlaylist::Mengunduh
        } else if self.terunduh >= self.total {
            StatusPlaylist::Selesai
        } else if self.terunduh > 0 {
            StatusPlaylist::Parsial
        } else {
            StatusPlaylist::Belum
        }
    }

    pub fn label(&self) -> String {
        match self.status() {
            StatusPlaylist::Belum => "UNDUH".to_string(),
            StatusPlaylist::Mengunduh => format!("MENGUNDUH {}/{}", self.terunduh, self.total),
            StatusPlaylist::Selesai => "TERUNDUH".to_string(),
            StatusPlaylist::Parsial => format!("TERUNDUH {}/{}", self.terunduh, self.total),
        }
    }
}

/// Hitung progres dari daftar `video_id` mentah (duplikat diabaikan).
pub fn progres_playlist(
    ids: &[String],
    offline: &HashSet<String>,
    downloading: &HashSet<String>,
    queued: &HashSet<String>,
) -> ProgresPlaylist {
    let unik: HashSet<&str> = ids
        .iter()
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .collect();
    ProgresPlaylist {
        total: unik.len(),
        terunduh: unik.iter().filter(|id| offline.contains(**id)).count(),
        aktif: unik
            .iter()
            .filter(|id| downloading.contains(**id) || queued.contains(**id))
            .count(),
    }
}

/// "42,5 MB" / "1,20 GB" gaya Indonesia.
pub fn format_ukuran(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    if b < 1024.0 {
        return format!("{} B", bytes.max(0));
    }
    let kb = b / 1024.0;
    if kb < 1024.0 {
        return format!("{:.1} KB", kb).replace('.', ",");
    }
    let mb = kb / 1024.0;
    if mb < 1024.0 {
        return format!("{:.1} MB", mb).replace('.', ",");
    }
    format!("{:.2} GB", mb / 1024.0).replace('.', ",")
}

/// Peta pembatalan per video: generasi tugas dan flag batal.
type PetaBatal = Arc<Mutex<HashMap<String, (u64, Arc<AtomicBool>)>>>;

pub struct OfflineManager {
    rt: Arc<tokio::runtime::Runtime>,
    state: Arc<AppState>,
    inner: Arc<Mutex<OfflineSnapshot>>,
    versi: Arc<AtomicU64>,
    batal: PetaBatal,
    next_gen: Arc<AtomicU64>,
    sem: Arc<Semaphore>,
    dir: PathBuf,
}

impl OfflineManager {
    pub fn new(rt: Arc<tokio::runtime::Runtime>, state: Arc<AppState>) -> Self {
        let dir = kaset_core::paths::downloads_dir().unwrap_or_else(|| PathBuf::from("downloads"));
        let this = Self {
            rt,
            state,
            inner: Arc::new(Mutex::new(OfflineSnapshot::default())),
            versi: Arc::new(AtomicU64::new(0)),
            batal: Arc::new(Mutex::new(HashMap::new())),
            next_gen: Arc::new(AtomicU64::new(0)),
            sem: Arc::new(Semaphore::new(MAKS_PARALEL)),
            dir,
        };
        this.rt
            .spawn(bersihkan_dan_muat(Arc::new(this.clone_shallow())));
        this
    }

    /// Clone ringan untuk task latar (semua field Arc/PathBuf).
    fn clone_shallow(&self) -> Self {
        Self {
            rt: Arc::clone(&self.rt),
            state: Arc::clone(&self.state),
            inner: Arc::clone(&self.inner),
            versi: Arc::clone(&self.versi),
            batal: Arc::clone(&self.batal),
            next_gen: Arc::clone(&self.next_gen),
            sem: Arc::clone(&self.sem),
            dir: self.dir.clone(),
        }
    }

    fn masih_aktif(&self, video_id: &str, gen: u64) -> bool {
        self.batal
            .lock()
            .map(|b| b.get(video_id).is_some_and(|(g, _)| *g == gen))
            .unwrap_or(false)
    }

    pub fn versi(&self) -> u64 {
        self.versi.load(Ordering::SeqCst)
    }

    pub fn snapshot(&self) -> OfflineSnapshot {
        self.inner.lock().map(|g| g.clone()).unwrap_or_default()
    }

    fn bump(&self) {
        self.versi.fetch_add(1, Ordering::SeqCst);
    }

    /// Baca ulang DB → snapshot (blocking ringan; panggil dari worker).
    fn muat_ulang(&self) {
        let rows = db::offline::daftar_unduhan_offline(&self.state.db).unwrap_or_default();
        let tracks: Vec<OfflineRow> = rows
            .into_iter()
            .map(|r| OfflineRow {
                video_id: r.video_id,
                title: r.title,
                artist: r.artist,
                album: r.album,
                duration_secs: r.duration_secs,
                cover_url: r.cover_url,
                file_size_bytes: r.file_size_bytes,
            })
            .collect();
        let total_bytes = tracks.iter().map(|t| t.file_size_bytes.max(0)).sum();
        if let Ok(mut g) = self.inner.lock() {
            g.offline_ids = tracks.iter().map(|t| t.video_id.clone()).collect();
            g.total_bytes = total_bytes;
            g.tracks = tracks;
        }
        self.bump();
    }

    /// Unduh satu lagu (diabaikan bila sudah offline / sedang berjalan).
    pub fn unduh(&self, item: UnduhPermintaan) {
        if item.video_id.is_empty() || !core_offline::video_id_aman(&item.video_id) {
            return;
        }
        let id = item.video_id.clone();
        {
            let Ok(mut g) = self.inner.lock() else { return };
            if g.offline_ids.contains(&id)
                || g.downloading_ids.contains(&id)
                || g.queued_ids.contains(&id)
            {
                return;
            }
            g.failed_ids.remove(&id);
            g.queued_ids.insert(id.clone());
        }
        let flag = Arc::new(AtomicBool::new(false));
        let gen = self.next_gen.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut b) = self.batal.lock() {
            b.insert(id.clone(), (gen, Arc::clone(&flag)));
        }
        self.bump();

        let this = Arc::new(self.clone_shallow());
        let runtime = Arc::clone(&this.rt);
        runtime.spawn(async move {
            let permit = Arc::clone(&this.sem).acquire_owned().await;
            if !this.masih_aktif(&item.video_id, gen) {
                return;
            }
            if let Ok(mut g) = this.inner.lock() {
                g.queued_ids.remove(&item.video_id);
                if !flag.load(Ordering::SeqCst) {
                    g.downloading_ids.insert(item.video_id.clone());
                }
            }
            this.bump();
            let hasil = match permit {
                Ok(_p) if !flag.load(Ordering::SeqCst) => this.proses(&item, &flag).await,
                Ok(_p) => Err("dibatalkan".to_string()),
                Err(_) => Err("antrean unduhan ditutup".to_string()),
            };
            // Jaminan cleanup hanya untuk generasi unduhan yang masih aktif.
            let aktif = if let Ok(mut b) = this.batal.lock() {
                if b.get(&item.video_id).is_some_and(|(g, _)| *g == gen) {
                    b.remove(&item.video_id);
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if aktif {
                if let Ok(mut g) = this.inner.lock() {
                    g.queued_ids.remove(&item.video_id);
                    g.downloading_ids.remove(&item.video_id);
                    if hasil.is_err() && !flag.load(Ordering::SeqCst) {
                        g.failed_ids.insert(item.video_id.clone());
                    }
                }
                if hasil.is_ok() {
                    this.muat_ulang();
                } else {
                    this.bump();
                }
            }
        });
    }

    async fn proses(&self, item: &UnduhPermintaan, flag: &AtomicBool) -> Result<(), String> {
        if !self.state.resolver_is_live() {
            self.state.upgrade_resolver_prefer_aac().await;
        }
        if flag.load(Ordering::SeqCst) {
            return Err("dibatalkan".into());
        }
        let resolver = self.state.resolver();
        let progres = |_: u64, _: Option<u64>| {};
        let (nama, ukuran, stream) = core_offline::unduh_lagu_offline_dengan_fallback(
            resolver.as_ref(),
            &item.video_id,
            Quality::High,
            &self.dir,
            flag,
            &progres,
        )
        .await
        .map_err(|e| e.to_string())?;
        // Disimpan agar normalisasi tetap bekerja saat diputar offline.
        kaset_core::db::loudness::selesaikan(&self.state.db, &item.video_id, stream.loudness_db);
        if flag.load(Ordering::SeqCst) {
            let _ = std::fs::remove_file(self.dir.join(&nama));
            return Err("dibatalkan".into());
        }
        core_offline::catat_unduhan(
            &self.state.db,
            &item.video_id,
            &item.title,
            &item.artist,
            &item.album,
            item.duration_secs,
            &item.cover_url,
            &nama,
            &stream.mime,
            ukuran,
        )
        .map_err(|e| e.to_string())?;
        // Cover best-effort: kegagalan tidak menggagalkan unduhan audio.
        let _ = covers::pastikan_cover(&item.video_id).await;
        Ok(())
    }

    pub fn batal(&self, video_id: &str) {
        if let Ok(mut b) = self.batal.lock() {
            if let Some((_, f)) = b.remove(video_id) {
                f.store(true, Ordering::SeqCst);
            }
        }
        if let Ok(mut g) = self.inner.lock() {
            g.queued_ids.remove(video_id);
            g.downloading_ids.remove(video_id);
        }
        self.bump();
    }

    pub fn batal_banyak(&self, ids: &[String]) {
        for id in ids {
            self.batal(id);
        }
    }

    pub fn hapus(&self, video_id: &str) {
        self.batal(video_id);
        let this = self.clone_shallow();
        let runtime = Arc::clone(&this.rt);
        let id = video_id.to_string();
        runtime.spawn(async move {
            let st = Arc::clone(&this.state);
            let dir = this.dir.clone();
            let id2 = id.clone();
            let _ = tokio::task::spawn_blocking(move || {
                core_offline::hapus_unduhan(&st.db, &dir, &id2)
            })
            .await;
            if let Ok(mut g) = this.inner.lock() {
                g.failed_ids.remove(&id);
            }
            this.muat_ulang();
        });
    }

    pub fn hapus_semua(&self) {
        for (_, f) in self
            .batal
            .lock()
            .map(|mut b| b.drain().map(|(_, v)| v).collect::<Vec<_>>())
            .unwrap_or_default()
        {
            f.store(true, Ordering::SeqCst);
        }
        if let Ok(mut g) = self.inner.lock() {
            g.queued_ids.clear();
            g.downloading_ids.clear();
            g.failed_ids.clear();
        }
        let this = self.clone_shallow();
        let runtime = Arc::clone(&this.rt);
        runtime.spawn(async move {
            let st = Arc::clone(&this.state);
            let dir = this.dir.clone();
            let _ = tokio::task::spawn_blocking(move || {
                core_offline::hapus_semua_unduhan(&st.db, &dir)
            })
            .await;
            this.muat_ulang();
        });
    }

    /// Id playlist untuk aksi header (unik, tanpa string kosong).
    pub fn ids_unik(ids: &[String]) -> Vec<String> {
        let mut seen = HashSet::new();
        ids.iter()
            .filter(|s| !s.is_empty())
            .filter(|s| seen.insert((*s).clone()))
            .cloned()
            .collect()
    }
}

/// Startup: sapu `.part` yatim, muat snapshot, lalu backfill cover bertahap.
async fn bersihkan_dan_muat(mgr: Arc<OfflineManager>) {
    let dir = mgr.dir.clone();
    let _ =
        tokio::task::spawn_blocking(move || core_offline::bersihkan_file_part_yatim(&dir)).await;
    mgr.muat_ulang();
    let tracks = mgr.snapshot().tracks;
    for t in tracks {
        tokio::time::sleep(std::time::Duration::from_millis(JEDA_BACKFILL_MS)).await;
        let _ = covers::pastikan_cover(&t.video_id).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn progres_deduplikasi_video_id() {
        let ids = vec![
            "a".to_string(),
            "a".to_string(),
            "b".to_string(),
            String::new(),
        ];
        let p = progres_playlist(&ids, &set(&["a"]), &set(&[]), &set(&["b"]));
        assert_eq!(p.total, 2);
        assert_eq!(p.terunduh, 1);
        assert_eq!(p.aktif, 1);
        assert_eq!(p.status(), StatusPlaylist::Mengunduh);
        assert_eq!(p.label(), "MENGUNDUH 1/2");
    }

    #[test]
    fn transisi_status_tombol() {
        let ids: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let belum = progres_playlist(&ids, &set(&[]), &set(&[]), &set(&[]));
        assert_eq!(belum.status(), StatusPlaylist::Belum);
        assert_eq!(belum.label(), "UNDUH");

        let jalan = progres_playlist(&ids, &set(&["a"]), &set(&["b"]), &set(&[]));
        assert_eq!(jalan.label(), "MENGUNDUH 1/3");

        let penuh = progres_playlist(&ids, &set(&["a", "b", "c"]), &set(&[]), &set(&[]));
        assert_eq!(penuh.status(), StatusPlaylist::Selesai);
        assert_eq!(penuh.label(), "TERUNDUH");

        let parsial = progres_playlist(&ids, &set(&["a"]), &set(&[]), &set(&[]));
        assert_eq!(parsial.status(), StatusPlaylist::Parsial);
        assert_eq!(parsial.label(), "TERUNDUH 1/3");

        let kosong = progres_playlist(&[], &set(&[]), &set(&[]), &set(&[]));
        assert_eq!(kosong.status(), StatusPlaylist::Belum);
    }

    #[test]
    fn format_ukuran_mb_gb() {
        assert_eq!(format_ukuran(512), "512 B");
        assert_eq!(format_ukuran(1024), "1,0 KB");
        assert_eq!(format_ukuran(42_500_000), "40,5 MB");
        assert_eq!(format_ukuran(1_288_490_189), "1,20 GB");
    }

    #[test]
    fn ids_unik_mempertahankan_urutan() {
        let ids = vec!["b".to_string(), "a".to_string(), "b".to_string()];
        assert_eq!(OfflineManager::ids_unik(&ids), vec!["b", "a"]);
    }
}
