//! Dialog file native (`rfd`) yang tidak membekukan event loop GPUI.
//!
//! Semua dialog dijalankan di thread OS sendiri (`std::thread::spawn`), hasilnya
//! didorong ke antrean bersama dan diambil loop poll 250 ms milik `Root`.
//! GPUI tidak punya API dialog native, jadi ini satu-satunya cara yang aman:
//! memanggil `rfd::FileDialog` langsung di thread UI akan memblokir render
//! selama Explorer terbuka.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Target dialog Crop 1:1 interaktif.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CropTarget {
    Avatar {
        auth_gen: u64,
        user_id: Option<String>,
    },
    PlaylistCover(i64),
}

/// Hasil dialog yang sudah siap dipakai UI.
pub enum PickResult {
    /// Berkas CSV/JSON untuk impor Spotify.
    Csv(Option<PathBuf>),
    /// Berkas lirik `.lrc`/`.txt` (belum dibaca; validasi ukuran di pemanggil).
    Lrc(Option<PathBuf>),
    /// Cover playlist: sudah diproses & ditulis ke `playlist_covers/`.
    #[allow(dead_code)]
    Cover {
        playlist_id: i64,
        name: Option<String>,
        error: Option<String>,
    },
    /// Sumber gambar tervalidasi siap dibuka di modal Crop 1:1.
    CropSource {
        target: CropTarget,
        path: PathBuf,
        bytes: Vec<u8>,
        img_w: u32,
        img_h: u32,
    },
    /// Kegagalan membaca/validasi gambar sebelum crop.
    CropError(String),
    /// Dialog simpan teks selesai (backup JSON / ekspor CSV).
    SavedText(Result<std::path::PathBuf, String>),
    /// Dialog buka teks untuk impor event statistik.
    StatsText { content: Result<String, String> },
    /// Dialog buka teks untuk impor backup.
    OpenedText {
        path: std::path::PathBuf,
        content: Result<String, String>,
    },
    /// Foto profil kustom: sudah di-crop 1:1, resize 512px, dan encode JPEG.
    #[allow(dead_code)]
    Avatar(Result<Vec<u8>, String>),
}

pub type PickQueue = Arc<Mutex<Vec<PickResult>>>;

pub fn queue() -> PickQueue {
    Arc::new(Mutex::new(Vec::new()))
}

fn push(q: &PickQueue, item: PickResult) {
    if let Ok(mut g) = q.lock() {
        g.push(item);
    }
}

/// Dialog impor CSV/JSON.
pub fn pick_csv(q: PickQueue) {
    std::thread::spawn(move || {
        let path = rfd::FileDialog::new()
            .set_title("Pilih berkas impor Spotify")
            .add_filter("Playlist (CSV/JSON)", &["csv", "json"])
            .add_filter("Semua berkas", &["*"])
            .pick_file();
        push(&q, PickResult::Csv(path));
    });
}

fn pick_image_for_crop(q: PickQueue, target: CropTarget, title: &'static str) {
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title(title)
            .add_filter("Gambar (PNG/JPG/WebP)", &["png", "jpg", "jpeg", "webp"])
            .pick_file()
        else {
            return;
        };
        let res = (|| -> Result<PickResult, String> {
            let bytes = std::fs::read(&path).map_err(|e| format!("gagal membaca berkas: {e}"))?;
            let (img_w, img_h) =
                kaset_core::playlist_cover::read_dimensions(&bytes).map_err(|e| e.to_string())?;
            Ok(PickResult::CropSource {
                target,
                path,
                bytes,
                img_w,
                img_h,
            })
        })();
        match res {
            Ok(ok) => push(&q, ok),
            Err(e) => push(&q, PickResult::CropError(e)),
        }
    });
}

/// Dialog pilih foto profil kustom (membuka modal Crop 1:1 lingkaran),
/// terikat pada `(auth_gen, user_id)` akun aktif saat dialog dibuka.
pub fn pick_avatar(q: PickQueue, auth_gen: u64, user_id: Option<String>) {
    pick_image_for_crop(
        q,
        CropTarget::Avatar { auth_gen, user_id },
        "Pilih foto profil",
    );
}

/// Dialog impor lirik `.lrc`/`.txt`.
pub fn pick_lrc(q: PickQueue) {
    std::thread::spawn(move || {
        let path = rfd::FileDialog::new()
            .set_title("Pilih berkas lirik (.lrc)")
            .add_filter("Lirik", &["lrc", "txt"])
            .pick_file();
        push(&q, PickResult::Lrc(path));
    });
}

/// Dialog cover playlist: pilih → validasi → buka modal Crop 1:1 kotak.
pub fn pick_cover(q: PickQueue, playlist_id: i64) {
    pick_image_for_crop(
        q,
        CropTarget::PlaylistCover(playlist_id),
        "Pilih cover playlist",
    );
}

/// Dialog simpan teks (backup JSON / daftar CSV). Isi ditulis di thread ini
/// supaya dialog + I/O tidak menyentuh event loop GPUI.
pub fn save_text(q: PickQueue, judul: &str, nama_berkas: &str, teks: String) {
    let judul = judul.to_string();
    let nama_berkas = nama_berkas.to_string();
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title(judul)
            .set_file_name(&nama_berkas)
            .save_file()
        else {
            return;
        };
        let hasil = std::fs::write(&path, teks)
            .map(|_| path)
            .map_err(|e| format!("gagal menulis berkas: {e}"));
        push(&q, PickResult::SavedText(hasil));
    });
}

/// Dialog simpan gambar PNG (Kartu Arsip Pita) + render PNG di worker thread
/// ber-stack 8 MB agar tidak pernah membebani atau memblokir main thread GPUI.
pub fn save_recap_png(
    q: PickQueue,
    rekap: kaset_core::db::stats::RekapBulanan,
    nama_profil: Option<String>,
) {
    let nama_berkas = format!("kaset-arsip-{}.png", rekap.periode);
    let _ = std::thread::Builder::new()
        .name("recap-export".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let Some(path) = rfd::FileDialog::new()
                .set_title("Simpan Kartu Arsip Pita (PNG)")
                .add_filter("Gambar PNG", &["png"])
                .set_file_name(&nama_berkas)
                .save_file()
            else {
                return;
            };
            let hasil =
                kaset_core::recap_card::render_recap_card_png(&rekap, nama_profil.as_deref())
                    .map_err(|e| format!("gagal merender kartu PNG: {e}"))
                    .and_then(|bytes| {
                        std::fs::write(&path, bytes)
                            .map(|_| path)
                            .map_err(|e| format!("gagal menulis berkas PNG: {e}"))
                    });
            push(&q, PickResult::SavedText(hasil));
        });
}

/// Dialog simpan gambar statistik mendengar (PNG 1080px). Render di worker
/// thread ber-stack 8 MB; nama berkas, judul dialog, dan label filter
/// mengikuti bahasa aplikasi.
pub fn export_stats_png(
    q: PickQueue,
    spek: kaset_core::statistik_gambar::GambarStatistik,
    bahasa: kaset_core::i18n::Bahasa,
) {
    let nama_berkas = spek.nama_berkas.clone();
    let judul =
        kaset_core::i18n::teks(bahasa, kaset_core::i18n::Kunci::StatGambarDialogSimpan).to_string();
    let filter = kaset_core::i18n::teks(bahasa, kaset_core::i18n::Kunci::GambarPng).to_string();
    let _ = std::thread::Builder::new()
        .name("stats-export".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let Some(path) = rfd::FileDialog::new()
                .set_title(judul)
                .add_filter(filter, &["png"])
                .set_file_name(&nama_berkas)
                .save_file()
            else {
                return;
            };
            let hasil = kaset_core::statistik_gambar::render_gambar_png(&spek, bahasa)
                .map_err(|e| format!("gagal merender gambar statistik: {e}"))
                .and_then(|bytes| {
                    std::fs::write(&path, bytes)
                        .map(|_| path)
                        .map_err(|e| format!("gagal menulis berkas PNG: {e}"))
                });
            push(&q, PickResult::SavedText(hasil));
        });
}

/// Simpan Stiker Kutipan Lirik C-60 (PNG 1080px).
pub fn export_quote_png(q: PickQueue, spec: kaset_core::quote_card::QuoteCardSpec) {
    let nama_berkas = kaset_core::quote_card::safe_filename_slug(&spec.title);
    let _ = std::thread::Builder::new()
        .name("quote-export".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let Some(path) = rfd::FileDialog::new()
                .set_title("Simpan Stiker Kutipan Lirik C-60 (PNG)")
                .add_filter("Gambar PNG", &["png"])
                .set_file_name(&nama_berkas)
                .save_file()
            else {
                return;
            };
            let hasil = kaset_core::quote_card::render_quote_card_png(&spec)
                .map_err(|e| format!("gagal merender stiker PNG: {e}"))
                .and_then(|bytes| {
                    std::fs::write(&path, bytes)
                        .map(|_| path)
                        .map_err(|e| format!("gagal menulis berkas PNG: {e}"))
                });
            push(&q, PickResult::SavedText(hasil));
        });
}

/// Dialog buka berkas JSON event mendengar.
pub fn open_stats(q: PickQueue) {
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Pilih berkas data mendengar Kaset (.json)")
            .add_filter("Data Kaset", &["json"])
            .pick_file()
        else {
            return;
        };
        let content =
            std::fs::read_to_string(&path).map_err(|e| format!("gagal membaca berkas: {e}"));
        push(&q, PickResult::StatsText { content });
    });
}

/// Dialog buka berkas JSON untuk impor backup.
pub fn open_backup(q: PickQueue) {
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Pilih berkas backup Kaset (.json)")
            .add_filter("Backup Kaset", &["json"])
            .pick_file()
        else {
            return;
        };
        let content =
            std::fs::read_to_string(&path).map_err(|e| format!("gagal membaca berkas: {e}"));
        push(&q, PickResult::OpenedText { path, content });
    });
}
