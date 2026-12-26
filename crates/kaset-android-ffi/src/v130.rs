//! Permukaan FFI v1.3.0 Batch 1: filter YouTube Liked (Seimbang/Ketat),
//! pembersihan entri non-musik, dan profil artis.
//!
//! Semua logika tetap di `kaset-core` (`import::filter_musik`,
//! `import::bersihkan`, `catalog::artist`); modul ini hanya memetakan record
//! dan menjalankan future core lewat runtime handle. Dipisah dari `lib.rs`
//! mengikuti pola `a6.rs`/`a7.rs` supaya kontrak lama tidak berubah.

use super::*;

use kaset_core::catalog::artist::{self, JenisRilisan, SumberProfil};
use kaset_core::import::bersihkan::{self, EntriDihapus};
use kaset_core::import::filter_musik::ModeFilter;

// --------------------------------------------------------- filter YT Liked

/// Status filter YouTube Liked untuk badge UI.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidLikedFilterStatus {
    /// `true` bila mode bukan `off`.
    pub enabled: bool,
    /// `off` | `balanced` | `strict` (kode stabil, tidak diterjemahkan).
    pub mode: String,
    /// `MATI` | `SEIMBANG` | `KETAT` (siap tampil).
    pub label: String,
    /// Id playlist YouTube Liked lokal (string, sama seperti `AndroidPlaylist.id`)
    /// atau `null` bila belum pernah disinkronkan.
    pub playlist_id: Option<String>,
}

/// Satu entri yang tertangkap sebagai non-musik.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidNonMusicCandidate {
    pub track: AndroidTrack,
    /// Indeks 0-based di playlist saat dipindai.
    pub position: u32,
    /// Kode stabil: `shorts`, `terlalu_pendek`, `terlalu_panjang`, `kata_kunci`, …
    pub reason_code: String,
    /// Penjelasan berbahasa Indonesia siap tampil.
    pub reason_label: String,
}

/// Hasil pemindaian (pratinjau; tidak mengubah database).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidNonMusicScan {
    pub playlist_id: String,
    /// Mode efektif yang dipakai (tidak pernah `off`).
    pub mode: String,
    pub mode_label: String,
    pub total: u32,
    pub candidates: Vec<AndroidNonMusicCandidate>,
}

/// Entri yang baru dihapus beserta posisi aslinya (untuk URUNGKAN).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidRemovedEntry {
    pub track: AndroidTrack,
    pub position: u32,
}

/// Hasil pembersihan. `error` terisi bila proses berhenti di tengah jalan;
/// `removed` tetap valid untuk diurungkan.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidNonMusicCleanResult {
    pub playlist_id: String,
    pub mode: String,
    pub mode_label: String,
    pub removed: Vec<AndroidRemovedEntry>,
    pub error: Option<String>,
}

fn status_filter(db: &kaset_core::db::Db) -> AndroidLikedFilterStatus {
    let mode = bersihkan::mode_tersimpan(db);
    AndroidLikedFilterStatus {
        enabled: mode.aktif(),
        mode: mode.kode().to_string(),
        label: mode.label().to_string(),
        playlist_id: bersihkan::id_playlist_liked(db)
            .ok()
            .flatten()
            .map(|id| id.to_string()),
    }
}

/// Kosong → mode tersimpan; selain itu `off`/`balanced`/`strict` (atau nama
/// Indonesia). Kode asing ditolak, bukan ditebak.
fn urai_mode(raw: &str, db: &kaset_core::db::Db) -> Result<ModeFilter, FfiError> {
    let r = raw.trim();
    if r.is_empty() {
        return Ok(bersihkan::mode_tersimpan(db));
    }
    ModeFilter::dari_kode(r)
        .ok_or_else(|| FfiError::baru(format!("mode filter tidak dikenal: {r}")))
}

fn id_liked_atau_galat(db: &kaset_core::db::Db) -> Result<i64, FfiError> {
    bersihkan::id_playlist_liked(db)
        .map_err(FfiError::from)?
        .ok_or_else(|| {
            FfiError::baru("Playlist YouTube Liked belum ada. Sinkronkan YouTube Liked dulu.")
        })
}

fn peta_entri_dihapus(e: &EntriDihapus) -> AndroidRemovedEntry {
    AndroidRemovedEntry {
        track: peta_track(&e.track),
        position: e.posisi as u32,
    }
}

// ------------------------------------------------------------ profil artis

/// Satu album/single.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidArtistRelease {
    pub title: String,
    pub year: Option<String>,
    /// `album` | `single`.
    pub kind: String,
    /// `browseId` YouTube Music (boleh kosong).
    pub id: String,
    pub cover_url: Option<String>,
}

/// Koleksi lokal dan kebiasaan mendengar artis ini di perangkat.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidArtistStats {
    pub saved_tracks: u32,
    pub favorites: u32,
    pub in_playlists: u32,
    pub offline: u32,
    pub listened_tracks: u32,
    /// Sesi mendengar ≥ 30 detik (definisi yang sama dengan layar Statistik).
    pub plays: i64,
    pub listened_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidArtistProfile {
    pub name: String,
    /// Dua huruf untuk avatar pengganti.
    pub initials: String,
    pub channel_id: Option<String>,
    pub description: Option<String>,
    pub image_url: Option<String>,
    pub subscribers: Option<String>,
    pub popular_tracks: Vec<AndroidTrack>,
    pub releases: Vec<AndroidArtistRelease>,
    /// Lagu artis di Favorit/Playlist/Offline, paling sering diputar dulu.
    pub local_tracks: Vec<AndroidTrack>,
    pub stats: AndroidArtistStats,
    /// `catalog` (halaman artis YouTube Music) | `search` (hasil pencarian lagu)
    /// | `local` (online gagal; hanya data lokal).
    pub source: String,
    /// Penjelasan singkat bila bagian online tidak lengkap.
    pub note: Option<String>,
}

fn peta_profil_artis(p: artist::ProfilArtis) -> AndroidArtistProfile {
    AndroidArtistProfile {
        initials: artist::inisial(&p.nama),
        name: p.nama,
        channel_id: p.channel_id,
        description: p.deskripsi,
        image_url: p.gambar_url,
        subscribers: p.pelanggan,
        popular_tracks: p.lagu_populer.iter().map(peta_track).collect(),
        releases: p
            .rilisan
            .into_iter()
            .map(|r| AndroidArtistRelease {
                title: r.judul,
                year: r.tahun,
                kind: match r.jenis {
                    JenisRilisan::Album => "album".to_string(),
                    JenisRilisan::Single => "single".to_string(),
                },
                id: r.id,
                cover_url: r.gambar_url,
            })
            .collect(),
        local_tracks: p.koleksi_lokal.iter().map(peta_track).collect(),
        stats: AndroidArtistStats {
            saved_tracks: p.statistik.lagu_tersimpan as u32,
            favorites: p.statistik.favorit as u32,
            in_playlists: p.statistik.di_playlist as u32,
            offline: p.statistik.offline as u32,
            listened_tracks: p.statistik.lagu_didengar as u32,
            plays: p.statistik.total_putaran,
            listened_ms: p.statistik.total_ms,
        },
        source: match p.sumber {
            SumberProfil::Katalog => "catalog".to_string(),
            SumberProfil::PencarianLagu => "search".to_string(),
            SumberProfil::HanyaLokal => "local".to_string(),
        },
        note: p.catatan,
    }
}

#[uniffi::export]
impl KasetCoreHandle {
    // ----------------------------------------------------- filter YT Liked

    /// Status filter + id playlist YouTube Liked (untuk badge ON/OFF + mode).
    pub fn get_youtube_liked_filter(&self) -> AndroidLikedFilterStatus {
        status_filter(&self.state.db)
    }

    /// Simpan mode filter (`off` | `balanced` | `strict`). Mode lama
    /// (`balanced`/`strict`) diingat saat filter dimatikan.
    pub fn set_youtube_liked_filter(
        &self,
        mode: String,
    ) -> Result<AndroidLikedFilterStatus, FfiError> {
        let m = ModeFilter::dari_kode(&mode)
            .ok_or_else(|| FfiError::baru(format!("mode filter tidak dikenal: {}", mode.trim())))?;
        bersihkan::simpan_mode(&self.state.db, m).map_err(FfiError::from)?;
        Ok(status_filter(&self.state.db))
    }

    /// Sama seperti `sync_youtube_liked`, tetapi dengan mode eksplisit
    /// (`off` | `balanced` | `strict`; kosong = mode tersimpan).
    pub fn sync_youtube_liked_with_mode(
        &self,
        mode: String,
    ) -> Result<FfiYouTubeLikedSyncReport, FfiError> {
        let m = urai_mode(&mode, &self.state.db)?;
        let sesi = muat_sesi().ok_or_else(|| {
            FfiError::baru("NEEDS_REAUTH: masuk dengan akun Google terlebih dahulu")
        })?;
        let token = sesi.valid_provider_token().ok_or_else(|| {
            FfiError::baru("NEEDS_REAUTH: token OAuth YouTube tidak ada atau kedaluwarsa")
        })?;
        match self
            .runtime
            .block_on(self.state.sync_youtube_liked_mode(token, m))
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

    /// Pratinjau "Bersihkan Entri Non-Musik": memindai ulang playlist YouTube
    /// Liked yang SUDAH tersimpan (offline, tanpa token) dan melaporkan entri
    /// yang tertangkap. Tidak mengubah apa pun. `mode` kosong = mode tersimpan
    /// (bila `off`, dipakai `balanced`).
    pub fn scan_non_music(&self, mode: String) -> Result<AndroidNonMusicScan, FfiError> {
        let m = urai_mode(&mode, &self.state.db)?;
        let pid = id_liked_atau_galat(&self.state.db)?;
        let h = bersihkan::pindai(&self.state.db, pid, m).map_err(FfiError::from)?;
        Ok(AndroidNonMusicScan {
            playlist_id: h.playlist_id.to_string(),
            mode: h.mode.kode().to_string(),
            mode_label: h.mode.label().to_string(),
            total: h.total as u32,
            candidates: h
                .kandidat
                .iter()
                .map(|k| AndroidNonMusicCandidate {
                    track: peta_track(&k.track),
                    position: k.posisi as u32,
                    reason_code: k.alasan.kode().to_string(),
                    reason_label: k.alasan.label(),
                })
                .collect(),
        })
    }

    /// Hapus entri non-musik dari playlist YouTube Liked (soft-delete, tidak
    /// hidup lagi saat sync). Kembalikan entri + posisi asli untuk
    /// `restore_non_music` (URUNGKAN).
    pub fn clean_non_music(&self, mode: String) -> Result<AndroidNonMusicCleanResult, FfiError> {
        let m = urai_mode(&mode, &self.state.db)?;
        let pid = id_liked_atau_galat(&self.state.db)?;
        let h = bersihkan::bersihkan(&self.state.db, pid, m).map_err(FfiError::from)?;
        Ok(AndroidNonMusicCleanResult {
            playlist_id: h.playlist_id.to_string(),
            mode: h.mode.kode().to_string(),
            mode_label: h.mode.label().to_string(),
            removed: h.dihapus.iter().map(peta_entri_dihapus).collect(),
            error: h.galat,
        })
    }

    /// URUNGKAN `clean_non_music`: kembalikan entri ke posisi semula.
    /// Mengembalikan jumlah entri yang dipulihkan.
    pub fn restore_non_music(
        &self,
        playlist_id: String,
        entries: Vec<AndroidRemovedEntry>,
    ) -> Result<u32, FfiError> {
        let pid = parse_id(&playlist_id)?;
        let entri: Vec<EntriDihapus> = entries
            .iter()
            .map(|e| EntriDihapus {
                track: peta_ke_track(&e.track),
                posisi: e.position as usize,
            })
            .collect();
        let n = bersihkan::pulihkan(&self.state.db, pid, &entri).map_err(FfiError::from)?;
        Ok(n as u32)
    }

    // ------------------------------------------------------- profil artis

    /// Profil artis HANYA dari data lokal (koleksi + statistik mendengar):
    /// instan, tanpa jaringan. UI memanggilnya dulu supaya sheet langsung terisi,
    /// lalu `get_artist_profile` menggantinya dengan data online.
    pub fn get_artist_profile_local(&self, name: String) -> Result<AndroidArtistProfile, FfiError> {
        let nama = name.trim().to_string();
        if nama.is_empty() {
            return Err(FfiError::baru("nama artis kosong"));
        }
        if nama.chars().count() > MAX_QUERY_LEN {
            return Err(FfiError::baru("nama artis terlalu panjang"));
        }
        let nama = artist::artis_utama(&nama);
        let (koleksi, statistik) =
            artist::gabung_lokal(&self.state.db, &nama).map_err(FfiError::from)?;
        Ok(peta_profil_artis(artist::ProfilArtis::hanya_lokal(
            &nama, koleksi, statistik, None,
        )))
    }

    /// Profil artis: data online (YouTube Music; timeout ~12 dtk) digabung
    /// dengan koleksi + statistik mendengar lokal. Selalu mengembalikan profil
    /// bila `name` valid; saat offline hanya bagian lokal yang terisi
    /// (`source = "local"`). Panggil dari thread latar (memblokir sampai
    /// selesai atau timeout).
    pub fn get_artist_profile(&self, name: String) -> Result<AndroidArtistProfile, FfiError> {
        let nama = name.trim().to_string();
        if nama.is_empty() {
            return Err(FfiError::baru("nama artis kosong"));
        }
        if nama.chars().count() > MAX_QUERY_LEN {
            return Err(FfiError::baru("nama artis terlalu panjang"));
        }
        self.pastikan_katalog();
        let katalog = self.state.catalog();
        let db = &self.state.db;
        let profil = self
            .runtime
            .block_on(artist::muat_profil_artis(
                &*katalog,
                db,
                &nama,
                artist::TIMEOUT_ONLINE,
            ))
            .map_err(FfiError::from)?;
        Ok(peta_profil_artis(profil))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handle() -> (tempfile::TempDir, Arc<KasetCoreHandle>) {
        let dir = tempfile::tempdir().expect("tempdir");
        let h = KasetCoreHandle::init(dir.path().to_string_lossy().to_string()).expect("init");
        (dir, h)
    }

    fn lagu(id: &str, judul: &str, artis: &str, durasi_ms: u64) -> Track {
        Track {
            video_id: id.to_string(),
            title: judul.to_string(),
            artist: artis.to_string(),
            album: None,
            duration_ms: Some(durasi_ms),
            cover_key: Track::cover_key_for(id),
        }
    }

    #[test]
    fn mode_filter_default_seimbang_dan_bisa_diubah() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        let s = h.get_youtube_liked_filter();
        assert!(s.enabled);
        assert_eq!(s.mode, "balanced");
        assert_eq!(s.label, "SEIMBANG");
        assert_eq!(s.playlist_id, None);

        let s = h.set_youtube_liked_filter("strict".to_string()).unwrap();
        assert_eq!((s.mode.as_str(), s.label.as_str()), ("strict", "KETAT"));

        let s = h.set_youtube_liked_filter("off".to_string()).unwrap();
        assert!(!s.enabled);
        assert_eq!(s.mode, "off");

        assert!(h.set_youtube_liked_filter("ngawur".to_string()).is_err());
        assert!(h.set_youtube_liked_filter(String::new()).is_err());
    }

    #[test]
    fn bersihkan_tanpa_playlist_liked_memberi_pesan_jelas() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        let e = h.scan_non_music(String::new()).unwrap_err();
        assert!(e.to_string().contains("YouTube Liked"), "{e}");
        assert!(h.clean_non_music("strict".to_string()).is_err());
    }

    #[test]
    fn scan_bersihkan_dan_urungkan_lewat_ffi() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        let db = &h.state.db;
        let musik = lagu("m1", "Lagu Bagus", "Penyanyi", 200_000);
        let shorts = lagu("s1", "Lucu banget #shorts", "Kreator", 30_000);
        let kuliah = lagu("k1", "Belajar Rust Full Course", "Kanal Edukasi", 4_000_000);
        let sumber = kaset_core::import::youtube_liked::YOUTUBE_LIKED_SOURCE_ID;
        let pid = kaset_core::db::playlist::sync_source_playlist(
            db,
            sumber,
            "YouTube Liked",
            &[musik.clone(), shorts.clone(), kuliah.clone()],
            3,
            0,
        )
        .expect("playlist liked")
        .playlist_id;

        let s = h.get_youtube_liked_filter();
        assert_eq!(s.playlist_id.as_deref(), Some(pid.to_string().as_str()));

        let scan = h.scan_non_music("balanced".to_string()).unwrap();
        assert_eq!(scan.total, 3);
        assert_eq!(scan.mode, "balanced");
        let id: Vec<&str> = scan
            .candidates
            .iter()
            .map(|c| c.track.video_id.as_str())
            .collect();
        assert!(id.contains(&"s1"), "shorts harus tertangkap: {id:?}");
        assert!(!id.contains(&"m1"), "lagu valid tidak boleh tertangkap");
        assert!(scan.candidates.iter().all(|c| !c.reason_label.is_empty()));
        // Pratinjau tidak mengubah apa pun.
        assert_eq!(h.get_playlist_tracks(pid.to_string()).unwrap().len(), 3);

        let hasil = h.clean_non_music("balanced".to_string()).unwrap();
        assert!(hasil.error.is_none());
        let sisa = h.get_playlist_tracks(pid.to_string()).unwrap();
        assert!(sisa.iter().any(|t| t.video_id == "m1"));
        assert!(!sisa.iter().any(|t| t.video_id == "s1"));
        assert_eq!(sisa.len(), 3 - hasil.removed.len());

        let n = h
            .restore_non_music(hasil.playlist_id.clone(), hasil.removed.clone())
            .unwrap();
        assert_eq!(n as usize, hasil.removed.len());
        let urutan: Vec<String> = h
            .get_playlist_tracks(pid.to_string())
            .unwrap()
            .into_iter()
            .map(|t| t.video_id)
            .collect();
        assert_eq!(urutan, vec!["m1", "s1", "k1"], "urutan asli kembali");
    }

    #[test]
    fn profil_artis_nama_kosong_ditolak() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        assert!(h.get_artist_profile("   ".to_string()).is_err());
        assert!(h.get_artist_profile("a".repeat(MAX_QUERY_LEN + 1)).is_err());
        assert!(h.get_artist_profile_local("  ".to_string()).is_err());
    }

    #[test]
    fn profil_artis_lokal_instan_tanpa_jaringan() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        // Pustaka kosong: tetap profil valid, sumber "local", tanpa catatan galat.
        let p = h
            .get_artist_profile_local("Nama Tidak Ada".to_string())
            .unwrap();
        assert_eq!(p.source, "local");
        assert_eq!(p.name, "Nama Tidak Ada");
        assert!(p.popular_tracks.is_empty() && p.local_tracks.is_empty());
        assert_eq!(
            p.initials,
            kaset_core::catalog::artist::inisial("Nama Tidak Ada")
        );
    }
}
