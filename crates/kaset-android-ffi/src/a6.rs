//! Permukaan FFI A6: Email OTP, bio & cover 3-mode, mix, impor 4 tahap,
//! backup/restore JSON.
//!
//! Semua logika bisnis tetap di `kaset-core`; modul ini hanya memetakan record
//! dan menjalankan future core lewat runtime handle. Alasan dipisah dari
//! `lib.rs`: file utama sudah 2000+ baris dan penambahan A6 tidak mengubah
//! kontrak lama.

use super::*;

use kaset_core::cover_gen::{self, CoverBar, CoverSpec};
use kaset_core::import::cocok::{pilih_terbaik, Kandidat};
use kaset_core::import::LaguImport;

/// Spesifikasi cover generatif siap digambar Compose `Canvas`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidGenerativeCover {
    pub seed: u64,
    pub variant: u8,
    pub bg: String,
    pub panel: String,
    pub accent: String,
    pub line: String,
    pub grid: bool,
    pub label: String,
    pub serial: String,
    pub bars: Vec<AndroidGenerativeBar>,
}

/// Satu blok geometris, koordinat 0..1 relatif sisi cover.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidGenerativeBar {
    pub x_milyar: u32,
    pub y_milyar: u32,
    pub w_milyar: u32,
    pub h_milyar: u32,
    /// 0 panel, 1 aksen, 2 garis, 3 gelap.
    pub tone: u8,
}

fn milyar(v: f32) -> u32 {
    (v.clamp(0.0, 1.0) * 1_000_000_000.0).round() as u32
}

pub(crate) fn spec_generatif(p: &Playlist) -> AndroidGenerativeCover {
    peta_spec(cover_gen::generate(Some(p.id), &p.name))
}

fn peta_spec(s: CoverSpec) -> AndroidGenerativeCover {
    AndroidGenerativeCover {
        seed: s.seed,
        variant: s.variant,
        bg: s.bg,
        panel: s.panel,
        accent: s.accent,
        line: s.line,
        grid: s.grid,
        label: s.label,
        serial: s.serial,
        bars: s.bars.iter().map(peta_bar).collect(),
    }
}

fn peta_bar(b: &CoverBar) -> AndroidGenerativeBar {
    AndroidGenerativeBar {
        x_milyar: milyar(b.x),
        y_milyar: milyar(b.y),
        w_milyar: milyar(b.w),
        h_milyar: milyar(b.h),
        tone: b.tone,
    }
}

/// Satu baris hasil parse berkas, dikirim bolak-balik dari Kotlin per baris.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidImportCandidate {
    pub judul: String,
    pub artis: String,
    pub artis_lengkap: String,
    pub album: Option<String>,
    pub durasi_ms: Option<i64>,
    pub baris: u32,
}

impl AndroidImportCandidate {
    fn dari(l: &LaguImport) -> Self {
        Self {
            judul: l.judul.clone(),
            artis: l.artis.clone(),
            artis_lengkap: l.artis_lengkap.clone(),
            album: l.album.clone(),
            durasi_ms: l.durasi_ms,
            baris: l.baris.min(u32::MAX as usize) as u32,
        }
    }

    fn ke_lagu(&self) -> LaguImport {
        LaguImport {
            judul: self.judul.clone(),
            artis: self.artis.clone(),
            artis_lengkap: if self.artis_lengkap.trim().is_empty() {
                self.artis.clone()
            } else {
                self.artis_lengkap.clone()
            },
            album: self.album.clone(),
            durasi_ms: self.durasi_ms,
            baris: self.baris as usize,
        }
    }
}

/// Hasil pencocokan satu baris; `track = null` berarti tidak ada kandidat.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AndroidImportMatchRow {
    pub judul: String,
    pub artis: String,
    pub album: Option<String>,
    pub durasi_ms: Option<i64>,
    pub skor: f64,
    /// `otomatis`, `review`, atau `tidak ada` (parity `cocok::sebut_keputusan`).
    pub keputusan: String,
    pub alasan: String,
    pub track: Option<AndroidTrack>,
}

impl AndroidImportMatchRow {
    fn tidak_ada(c: &AndroidImportCandidate, alasan: &str) -> Self {
        Self {
            judul: c.judul.clone(),
            artis: c.artis.clone(),
            album: c.album.clone(),
            durasi_ms: c.durasi_ms,
            skor: 0.0,
            keputusan: "tidak ada".into(),
            alasan: alasan.into(),
            track: None,
        }
    }
}

/// Ringkasan restore JSON.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidBackupImportResult {
    pub favorites_added: u32,
    pub playlists_created: u32,
    pub tracks_added: u32,
}

const BATAS_MIX: usize = 500;
const BATAS_IMPOR: usize = 5_000;

#[uniffi::export]
impl KasetCoreHandle {
    // --------------------------------------------------------- Email OTP A6

    /// Kirim kode OTP 6 digit ke email lewat Supabase Auth.
    pub fn send_email_otp(&self, email: String) -> Result<(), FfiError> {
        let auth = self.supabase_auth()?;
        self.runtime
            .block_on(auth.kirim_otp(email.trim()))
            .map_err(|e| FfiError::baru(e.to_string()))
    }

    /// Tukar kode OTP menjadi sesi (`auth.json` sama dengan login Google).
    pub fn verify_email_otp(
        &self,
        email: String,
        token: String,
    ) -> Result<AndroidAuthStatus, FfiError> {
        let auth = self.supabase_auth()?;
        let s = self
            .runtime
            .block_on(auth.verifikasi_otp(email.trim(), token.trim()))
            .map_err(|e| FfiError::baru(e.to_string()))?;
        simpan_sesi(&s)?;
        Ok(status_auth(Some(&s), &self.state.db))
    }

    // --------------------------------------------------- Bio & cover A6

    /// Perbarui nama + deskripsi (bio) playlist.
    pub fn update_playlist_details(
        &self,
        id: String,
        name: String,
        description: String,
    ) -> Result<AndroidPlaylist, FfiError> {
        let pid = parse_id(&id)?;
        let nama = name.trim();
        if nama.is_empty() {
            return Err(FfiError::baru("nama playlist wajib diisi"));
        }
        let desc = description.trim().chars().take(400).collect::<String>();
        playlist::update_details(
            &self.state.db,
            pid,
            Some(nama),
            Some(Some(desc.as_str())),
            None,
            None,
        )
        .map_err(FfiError::from)?;
        self.peta_playlist_id(pid)
    }

    /// Ganti mode cover: `auto`, `custom`, atau `generative`.
    pub fn set_playlist_cover_mode(
        &self,
        id: String,
        mode: String,
    ) -> Result<AndroidPlaylist, FfiError> {
        let pid = parse_id(&id)?;
        let mode = cover_gen::normalisasi_mode(&mode);
        let lama = playlist::get(&self.state.db, pid)
            .map_err(FfiError::from)?
            .cover_path;
        let path = if mode == "custom" { None } else { Some(None) };
        playlist::update_details(&self.state.db, pid, None, None, Some(mode), path)
            .map_err(FfiError::from)?;
        if mode != "custom" {
            if let (Some(old), Some(dir)) = (lama, kaset_core::paths::playlist_covers_dir()) {
                kaset_core::playlist_cover::remove(&dir, &old);
            }
        }
        self.peta_playlist_id(pid)
    }

    /// Simpan cover kustom dari byte gambar yang dibaca `ContentResolver`.
    /// Byte diproses jadi JPEG 512×512 di Rust; `content://` tidak pernah masuk.
    pub fn set_playlist_custom_cover(
        &self,
        id: String,
        image_bytes: Vec<u8>,
        ext: String,
    ) -> Result<String, FfiError> {
        let pid = parse_id(&id)?;
        let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            return Err(FfiError::baru("format gambar harus PNG, JPG, atau WebP"));
        }
        let lama = playlist::get(&self.state.db, pid)
            .map_err(FfiError::from)?
            .cover_path;
        let jpeg = kaset_core::playlist_cover::process(&image_bytes).map_err(FfiError::from)?;
        let dir = kaset_core::paths::playlist_covers_dir()
            .ok_or_else(|| FfiError::baru("folder data belum diinisialisasi"))?;
        let nama = kaset_core::playlist_cover::file_name_for(pid);
        let file = kaset_core::playlist_cover::write(&dir, &nama, &jpeg).map_err(FfiError::from)?;
        if let Some(old) = lama {
            kaset_core::playlist_cover::remove(&dir, &old);
        }
        playlist::update_details(
            &self.state.db,
            pid,
            None,
            None,
            Some("custom"),
            Some(Some(nama.as_str())),
        )
        .map_err(FfiError::from)?;
        Ok(format!("file://{}", file.display()))
    }

    // ------------------------------------------------------------- mix A6

    /// Bangun daftar mix dari beberapa playlist + favorit.
    ///
    /// - `bergantian`: round-robin antar sumber (parity desktop),
    /// - `acak`: hasil round-robin lalu diacak Fisher–Yates,
    /// - `bersambung`: sumber berurutan apa adanya.
    pub fn build_mix_tracks(
        &self,
        source_playlist_ids: Vec<String>,
        include_favorites: bool,
        mode: String,
        limit: u32,
    ) -> Result<Vec<AndroidTrack>, FfiError> {
        let mut sumber: Vec<Vec<Track>> = Vec::new();
        for id in source_playlist_ids {
            let pid = parse_id(&id)?;
            sumber.push(playlist::tracks(&self.state.db, pid).map_err(FfiError::from)?);
        }
        if include_favorites {
            sumber.push(
                kaset_core::db::library::list_favorites(&self.state.db).map_err(FfiError::from)?,
            );
        }
        if sumber.iter().all(|s| s.is_empty()) {
            return Err(FfiError::baru("pilih minimal satu sumber yang berisi lagu"));
        }
        let batas = (limit.max(1) as usize).min(BATAS_MIX);
        let hasil = gabung_mix(&sumber, &mode, batas);
        Ok(hasil.iter().map(peta_track).collect())
    }

    /// Simpan mix menjadi playlist baru dari daftar `video_id`.
    pub fn save_mix_playlist(
        &self,
        name: String,
        track_ids: Vec<String>,
    ) -> Result<AndroidPlaylist, FfiError> {
        let nama: String = name.trim().chars().take(80).collect();
        if nama.is_empty() {
            return Err(FfiError::baru("nama playlist wajib diisi"));
        }
        let mut lagu = Vec::new();
        let mut sudah = HashSet::new();
        for id in track_ids {
            if !sudah.insert(id.clone()) {
                continue;
            }
            if let Some(t) =
                kaset_core::db::tracks::get_track(&self.state.db, &id).map_err(FfiError::from)?
            {
                lagu.push(t);
            }
        }
        if lagu.is_empty() {
            return Err(FfiError::baru("tidak ada lagu yang bisa disimpan"));
        }
        let hasil =
            playlist::impor_lagu(&self.state.db, None, &nama, &lagu).map_err(FfiError::from)?;
        self.peta_playlist_id(hasil.playlist_id)
    }

    // -------------------------------------------- impor YouTube & 4 tahap

    /// Impor playlist YouTube dari tautan (InnerTube, tanpa yt-dlp).
    pub fn import_youtube_url(
        &self,
        url: String,
        playlist_name: Option<String>,
    ) -> Result<AndroidImportResult, FfiError> {
        let tautan = kaset_core::import::tautan::parse(&url).map_err(FfiError::from)?;
        let hasil = self
            .runtime
            .block_on(kaset_core::import::innertube::ambil(&tautan.id))
            .map_err(FfiError::from)?;
        let nama: String = playlist_name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| hasil.judul.clone())
            .chars()
            .take(80)
            .collect();
        let hasil_simpan = playlist::impor_lagu(&self.state.db, None, &nama, &hasil.lagu)
            .map_err(FfiError::from)?;
        Ok(AndroidImportResult {
            playlist_id: hasil_simpan.playlist_id.to_string(),
            playlist_name: nama,
            total: hasil.lagu.len() as u32,
            matched: hasil_simpan.ditambahkan as u32,
            skipped: (hasil.dilewati + hasil.dobel) as u32,
            warnings: Vec::new(),
        })
    }

    /// Tahap 1: parse CSV/JSON/teks jadi kandidat (tanpa jaringan).
    pub fn import_parse_text(
        &self,
        raw_text: String,
    ) -> Result<Vec<AndroidImportCandidate>, FfiError> {
        let lagu = kaset_core::import::parse_otomatis(&raw_text).map_err(FfiError::from)?;
        let lagu = kaset_core::import::dedupe(lagu);
        if lagu.is_empty() {
            return Err(FfiError::baru("berkas tidak berisi lagu yang dikenali"));
        }
        Ok(lagu
            .iter()
            .take(BATAS_IMPOR)
            .map(AndroidImportCandidate::dari)
            .collect())
    }

    /// Tahap 2: cocokkan satu baris ke katalog. Dipanggil per baris supaya UI
    /// bisa menampilkan progres dan berhenti saat pengguna menekan BATAL.
    pub fn import_match_candidate(
        &self,
        candidate: AndroidImportCandidate,
    ) -> Result<AndroidImportMatchRow, FfiError> {
        let lagu = candidate.ke_lagu();
        let q = format!("{} {}", lagu.judul.trim(), lagu.artis.trim())
            .trim()
            .chars()
            .take(120)
            .collect::<String>();
        if q.is_empty() {
            return Ok(AndroidImportMatchRow::tidak_ada(&candidate, "judul kosong"));
        }
        self.pastikan_katalog();
        let katalog = self.state.catalog();
        let hasil = self.runtime.block_on(async {
            match tokio::time::timeout(Duration::from_secs(12), katalog.search(&q)).await {
                Ok(Ok(h)) => Ok(h),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("pencarian timeout (12 dtk)".into()),
            }
        });
        let hasil = match hasil {
            Ok(h) => h,
            Err(e) => return Ok(AndroidImportMatchRow::tidak_ada(&candidate, &e)),
        };
        let kandidat: Vec<Kandidat> = hasil
            .tracks
            .iter()
            .take(8)
            .map(|t| Kandidat {
                video_id: t.video_id.clone(),
                judul: t.title.clone(),
                artis: t.artist.clone(),
                durasi_ms: t.duration_ms.map(|d| d as i64),
            })
            .collect();
        let Some((k, p)) = pilih_terbaik(
            &lagu.judul,
            &lagu.artis,
            &lagu.artis_lengkap,
            lagu.durasi_ms,
            &kandidat,
        ) else {
            return Ok(AndroidImportMatchRow::tidak_ada(
                &candidate,
                "katalog tidak mengembalikan kandidat",
            ));
        };
        let keputusan = kaset_core::import::cocok::sebut_keputusan(p.keputusan).to_string();
        let track = (p.keputusan != kaset_core::import::cocok::Keputusan::TidakAda).then(|| {
            let t = Track {
                cover_key: Track::cover_key_for(&k.video_id),
                video_id: k.video_id,
                title: k.judul,
                artist: k.artis,
                album: lagu.album.clone(),
                duration_ms: k.durasi_ms.map(|d| d.max(0) as u64),
            };
            peta_track(&t)
        });
        Ok(AndroidImportMatchRow {
            judul: lagu.judul,
            artis: lagu.artis,
            album: lagu.album,
            durasi_ms: lagu.durasi_ms,
            skor: p.skor as f64,
            keputusan,
            alasan: p.alasan.join(" · "),
            track,
        })
    }

    /// Tahap 4: simpan lagu yang sudah dicentang jadi playlist baru.
    pub fn import_commit_matched(
        &self,
        playlist_name: String,
        tracks: Vec<AndroidTrack>,
    ) -> Result<AndroidPlaylist, FfiError> {
        let nama: String = playlist_name.trim().chars().take(80).collect();
        if nama.is_empty() {
            return Err(FfiError::baru("nama playlist wajib diisi"));
        }
        let mut lagu = Vec::new();
        let mut sudah = HashSet::new();
        for t in &tracks {
            if sudah.insert(t.video_id.clone()) {
                lagu.push(peta_ke_track(t));
            }
        }
        if lagu.is_empty() {
            return Err(FfiError::baru("tidak ada lagu yang dipilih"));
        }
        let hasil =
            playlist::impor_lagu(&self.state.db, None, &nama, &lagu).map_err(FfiError::from)?;
        self.peta_playlist_id(hasil.playlist_id)
    }

    /// Ekspor baris yang gagal/tidak dicentang jadi CSV siap simpan.
    pub fn export_failed_import_csv(
        &self,
        failed_rows: Vec<AndroidImportMatchRow>,
    ) -> Result<String, FfiError> {
        let mut out = String::from("Judul,Artis,Album,Durasi (ms),Keputusan,Alasan\n");
        for r in failed_rows {
            out.push_str(&format!(
                "{},{},{},{},{},{}\n",
                csv_quote(&r.judul),
                csv_quote(&r.artis),
                csv_quote(r.album.as_deref().unwrap_or("")),
                r.durasi_ms.map(|d| d.to_string()).unwrap_or_default(),
                csv_quote(&r.keputusan),
                csv_quote(&r.alasan),
            ));
        }
        Ok(out)
    }

    // ------------------------------------------------------ backup JSON A6

    /// Ekspor seluruh pustaka (favorit + playlist) sebagai JSON.
    pub fn export_library_json(&self) -> Result<String, FfiError> {
        kaset_core::db::export::export_json(&self.state.db).map_err(FfiError::from)
    }

    /// Impor JSON non-destruktif (tidak menghapus data yang sudah ada).
    pub fn import_library_json(
        &self,
        json_content: String,
    ) -> Result<AndroidBackupImportResult, FfiError> {
        let r = kaset_core::db::export::import_json(&self.state.db, &json_content)
            .map_err(FfiError::from)?;
        Ok(AndroidBackupImportResult {
            favorites_added: r.favorites_added.min(u32::MAX as usize) as u32,
            playlists_created: r.playlists_created.min(u32::MAX as usize) as u32,
            tracks_added: r.tracks_added.min(u32::MAX as usize) as u32,
        })
    }
}

impl KasetCoreHandle {
    fn supabase_auth(&self) -> Result<kaset_core::auth::SupabaseAuth, FfiError> {
        let (base, key) = supabase().ok_or_else(|| {
            FfiError::baru(
                "Supabase belum dikonfigurasi pada build ini (KASET_SUPABASE_URL/ANON_KEY)",
            )
        })?;
        kaset_core::auth::SupabaseAuth::dengan_konfigurasi(&base, &key)
            .map_err(|e| FfiError::baru(e.to_string()))
    }

    fn peta_playlist_id(&self, id: i64) -> Result<AndroidPlaylist, FfiError> {
        let p = playlist::get(&self.state.db, id).map_err(FfiError::from)?;
        Ok(peta_playlist(&p))
    }
}

fn parse_id(id: &str) -> Result<i64, FfiError> {
    id.trim()
        .parse::<i64>()
        .map_err(|_| FfiError::baru(format!("id playlist tidak valid: {id}")))
}

/// Round-robin + dedupe `video_id`; `acak`/`bersambung` mengikuti parity
/// desktop (`mix_dialog::gabung`).
fn gabung_mix(sumber: &[Vec<Track>], mode: &str, batas: usize) -> Vec<Track> {
    let mode = mode.trim().to_ascii_lowercase();
    let mut hasil: Vec<Track> = Vec::new();
    let mut sudah = HashSet::new();
    if mode == "bersambung" {
        for daftar in sumber {
            for t in daftar {
                if sudah.insert(t.video_id.clone()) {
                    hasil.push(t.clone());
                    if hasil.len() >= batas {
                        return hasil;
                    }
                }
            }
        }
        return hasil;
    }
    let maks = sumber.iter().map(|l| l.len()).max().unwrap_or(0);
    for i in 0..maks {
        for daftar in sumber {
            if let Some(t) = daftar.get(i) {
                if sudah.insert(t.video_id.clone()) {
                    hasil.push(t.clone());
                    if hasil.len() >= batas {
                        return hasil;
                    }
                }
            }
        }
    }
    if mode == "acak" {
        // Fisher–Yates dengan xorshift; cukup untuk variasi, tanpa crate RNG.
        let mut seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15)
            | 1;
        for i in (1..hasil.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let j = (seed % (i as u64 + 1)) as usize;
            hasil.swap(i, j);
        }
    }
    hasil
}

fn csv_quote(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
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

    fn trk(id: &str) -> AndroidTrack {
        AndroidTrack {
            video_id: id.into(),
            title: format!("Judul {id}"),
            artist: "Artis".into(),
            album: None,
            duration_ms: Some(180_000),
            cover_key: format!("v:{id}"),
            cover_url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
        }
    }

    fn isi_playlist(h: &KasetCoreHandle, nama: &str, ids: &[&str]) -> AndroidPlaylist {
        let pl = h.create_playlist(nama.to_string()).expect("buat playlist");
        for id in ids {
            h.add_track_to_playlist(pl.id.clone(), trk(id))
                .expect("tambah lagu");
        }
        h.update_playlist_details(pl.id, nama.to_string(), "bio".into())
            .expect("detail")
    }

    #[test]
    fn validasi_otp_menolak_input_rusak() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        // Tanpa Supabase pada build test, semua jalur berhenti di konfigurasi.
        let err = h.send_email_otp("bukan-email".into()).unwrap_err();
        assert!(err.to_string().contains("Supabase"));
        let err = h
            .verify_email_otp("a@b.co".into(), "123".into())
            .unwrap_err();
        assert!(err.to_string().contains("Supabase"));
    }

    #[test]
    fn bio_dan_mode_cover_bolak_balik() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        let pl = isi_playlist(&h, "Malam", &["m1", "m2"]);
        assert_eq!(pl.description.as_deref(), Some("bio"));
        assert_eq!(pl.cover_mode, "auto");
        assert!(!pl.generative_spec.bars.is_empty());

        let gen = h
            .set_playlist_cover_mode(pl.id.clone(), "generative".into())
            .expect("mode generative");
        assert_eq!(gen.cover_mode, "generative");
        assert_eq!(gen.generative_spec.serial, pl.generative_spec.serial);

        let lain = h
            .set_playlist_cover_mode(pl.id, "aneh".into())
            .expect("mode asing");
        assert_eq!(lain.cover_mode, "auto");
    }

    #[test]
    fn cover_kustom_dari_byte_png() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        let pl = h.create_playlist("Cover".into()).expect("playlist");
        // PNG 1×1 transparan; core yang meng-crop/resize ke JPEG 512.
        let png = base64::engine::general_purpose::STANDARD
            .decode(
                "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
            )
            .expect("png");
        let url = h
            .set_playlist_custom_cover(pl.id.clone(), png, "png".into())
            .expect("simpan cover");
        assert!(url.starts_with("file://"));
        let after = h
            .list_playlists()
            .expect("daftar")
            .into_iter()
            .find(|p| p.id == pl.id)
            .expect("playlist ada");
        assert_eq!(after.cover_mode, "custom");
        assert_eq!(after.cover_urls.len(), 1);
        assert!(after.cover_urls[0].starts_with("file://"));
    }

    #[test]
    fn mix_tiga_mode_dan_dedupe() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        let a = isi_playlist(&h, "A", &["a1", "a2", "sama"]);
        let b = isi_playlist(&h, "B", &["b1", "sama", "b2"]);

        let bergantian = h
            .build_mix_tracks(
                vec![a.id.clone(), b.id.clone()],
                false,
                "bergantian".into(),
                10,
            )
            .expect("mix bergantian");
        let ids: Vec<&str> = bergantian.iter().map(|t| t.video_id.as_str()).collect();
        assert_eq!(ids, vec!["a1", "b1", "a2", "sama", "b2"]);
        let pos_sama = ids.iter().position(|id| *id == "sama").expect("sama ada");
        assert_eq!(pos_sama, 3);

        let bersambung = h
            .build_mix_tracks(vec![a.id.clone(), b.id], true, "bersambung".into(), 10)
            .expect("mix bersambung");
        assert_eq!(bersambung.len(), 5);
        // `bersambung` = urutan sumber apa adanya (A lalu B, duplicate dibuang).
        let ids_s: Vec<&str> = bersambung.iter().map(|t| t.video_id.as_str()).collect();
        assert_eq!(ids_s, vec!["a1", "a2", "sama", "b1", "b2"]);

        let acak = h
            .build_mix_tracks(vec![a.id], false, "acak".into(), 2)
            .expect("mix acak");
        assert_eq!(acak.len(), 2);
        let unik: HashSet<&str> = acak.iter().map(|t| t.video_id.as_str()).collect();
        assert_eq!(unik.len(), 2);
    }

    #[test]
    fn simpan_mix_menjadi_playlist_baru() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        let a = isi_playlist(&h, "A", &["x1", "x2"]);
        let a2 = isi_playlist(&h, "A2", &["x1"]);
        let simpan = h
            .save_mix_playlist(
                "Mix Baru".into(),
                vec!["x1".into(), "x2".into(), "x1".into()],
            )
            .expect("simpan mix");
        assert_eq!(simpan.name, "Mix Baru");
        assert_eq!(simpan.track_count, 2, "duplikat dibuang");
        assert_ne!(simpan.id, a.id);
        assert_ne!(simpan.id, a2.id);
    }

    #[test]
    fn parse_teks_dan_csv_gagal() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        let csv = "Track Name,Artist Name(s),Album Name,Duration (ms)\n\
                   Satu,Artis,Album,200000\n\
                   Satu,Artis,Album,200000\n";
        let kandidat = h.import_parse_text(csv.into()).expect("parse");
        assert_eq!(kandidat.len(), 1, "dedupe berjalan");
        assert_eq!(kandidat[0].judul, "Satu");

        let rows = vec![
            AndroidImportMatchRow::tidak_ada(&kandidat[0], "tidak ketemu"),
            AndroidImportMatchRow {
                track: Some(trk("ok1")),
                ..AndroidImportMatchRow::tidak_ada(&kandidat[0], "cocok")
            },
        ];
        let out = h.export_failed_import_csv(rows).expect("csv");
        assert!(out.starts_with("Judul,Artis"));
        assert!(out.contains("\"Satu\"") || out.contains("Satu,Artis"));
        assert!(out.contains("tidak ketemu"));
        assert_eq!(out.lines().count(), 3);
    }

    #[test]
    fn backup_json_round_trip() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        isi_playlist(&h, "Cadangan", &["c1", "c2"]);
        h.toggle_like(trk("c1")).expect("suka");
        let json = h.export_library_json().expect("ekspor");
        assert!(json.contains("Cadangan"));

        let (_d2, h2) = handle();
        let r = h2.import_library_json(json).expect("impor");
        assert_eq!(r.playlists_created, 1);
        assert_eq!(r.tracks_added, 2);
        assert_eq!(r.favorites_added, 1);
        assert_eq!(h2.list_playlists().expect("daftar").len(), 1);
    }

    #[test]
    fn impor_youtube_menolak_tautan_bukan_playlist() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        let err = h
            .import_youtube_url("https://youtu.be/abc".into(), None)
            .unwrap_err();
        assert!(err.to_string().to_lowercase().contains("youtube"));
    }

    #[test]
    fn commit_impor_membuat_playlist_dari_track_terpilih() {
        let _kunci = crate::uji::kunci_data();
        let (_d, h) = handle();
        let pl = h
            .import_commit_matched("Hasil".into(), vec![trk("i1"), trk("i2"), trk("i1")])
            .expect("commit");
        assert_eq!(pl.name, "Hasil");
        assert_eq!(pl.track_count, 2);
    }
}
