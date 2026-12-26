//! Kaset Core — domain murni, bebas framework UI.
//!
//! Crate ini berisi seluruh logika Kaset: katalog YouTube Music, resolver stream,
//! SQLite (migrasi + repository), antrean, lirik, impor CSV, proxy audio, dan
//! `AppState`. Tidak ada satu pun dependensi pada `tauri` atau `gpui`, sehingga
//! bisa dipakai oleh UI Tauri (webview) maupun UI native GPUI tanpa duplikasi.
//!
//! ## Aturan untuk perubahan berikutnya
//!
//! Kalau sebuah fungsi butuh `AppHandle`, `Window`, `Emitter`, atau API spesifik
//! framework lain, fungsi itu TIDAK boleh masuk crate ini. Taruh di crate UI dan
//! biarkan crate ini mengembalikan nilai biasa (`Result`, struct, tuple).
//!
//! Satu-satunya "global state" di sini adalah [`paths`], yang menyimpan
//! `data_dir` proses. Itu disengaja: resolver yt-dlp perlu tahu folder data
//! SEBELUM `AppState` dibuat (ia mengunduh binary ke sana), jadi memaksa
//! `data_dir` lewat parameter saja akan membuat dua sumber kebenaran.
//! Pemanggil (Tauri `setup`, atau `main` GPUI) wajib memanggil
//! [`paths::set_data_dir`] sekali sebelum membuat [`state::AppState`].
//!
//! ## Kompilasi lintas platform
//!
//! `audio_proxy` dikompilasi di SEMUA platform walau hanya dipakai di Android.
//! Alasannya praktis: kalau modul itu ikut di-gate `cfg(target_os = "android")`,
//! `cargo check` di desktop tidak akan pernah mengompilasinya dan error baru
//! ketahuan di CI Android. Perilakannya tetap identik di desktop karena
//! pemanggilnya yang di-gate.

pub mod audio_dsp;
pub mod audio_proxy;
pub mod audio_transisi;
pub mod auth;
pub mod catalog;
pub mod clock;
pub mod cover_gen;
pub mod db;
pub mod deck_sfx;
pub mod error;
pub mod http_client;
pub mod i18n;
pub mod import;
pub mod lyrics;
pub mod menu_lagu;
pub mod models;
pub mod offline;
pub mod paths;
pub mod pembaruan;
pub mod pembaruan_rilis;
pub mod playlist_cover;
pub mod prefetch;
pub mod queue;
pub mod quote_card;
pub mod recap_card;
pub mod rekomendasi;
pub mod remote_config;
pub mod resolver;
pub mod seasonal_event;
pub mod state;
pub mod statistik_gambar;
pub mod sync_guard;
pub mod unduh;
pub mod warna_cover;

#[cfg(test)]
mod tests {
    use crate::db::{get_setting, set_setting, table_names, Db};

    #[test]
    fn migrasi_membuat_semua_tabel_inti() {
        let db = Db::open_in_memory().expect("buka db in-memory");
        let tables = table_names(&db).expect("daftar tabel");
        for expected in [
            "tracks",
            "playlists",
            "playlist_tracks",
            "favorites",
            "history",
            "queue_items",
            "settings",
            "covers",
            "search_history",
            "lyrics",
        ] {
            assert!(
                tables.iter().any(|t| t == expected),
                "tabel {expected} hilang; yang ada: {tables:?}"
            );
        }
    }

    #[test]
    fn migrasi_idempoten() {
        let db = Db::open_in_memory().expect("buka db in-memory");
        // Menjalankan ulang migrasi tidak boleh error dan tidak menggandakan baris.
        crate::db::migrations::run(&db).expect("migrasi kedua harus no-op");
        let count: i64 = db
            .with(|c| Ok(c.query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))?))
            .expect("hitung migrasi");
        assert_eq!(count as usize, crate::db::migrations::versions().len());
    }

    #[test]
    fn versi_skema_terakhir_tercatat() {
        let db = Db::open_in_memory().expect("buka db in-memory");
        let v = db.schema_version().expect("versi");

        // Jangan hardcode nomor migrasi: menambah migrasi baru akan mematahkan
        // tes ini padahal tidak ada yang rusak. Yang penting adalah versi
        // tercatat SAMA dengan migrasi terakhir yang benar-benar terpasang.
        let daftar = crate::db::migrations::versions();
        let terakhir = daftar.last().expect("daftar migrasi tidak boleh kosong");
        assert_eq!(v.as_deref(), Some(*terakhir));
    }

    #[test]
    fn settings_roundtrip() {
        let db = Db::open_in_memory().expect("buka db in-memory");
        assert_eq!(get_setting(&db, "tema").expect("get"), None);
        set_setting(&db, "tema", "gelap").expect("set");
        assert_eq!(
            get_setting(&db, "tema").expect("get"),
            Some("gelap".to_string())
        );
        set_setting(&db, "tema", "terang").expect("update");
        assert_eq!(
            get_setting(&db, "tema").expect("get"),
            Some("terang".to_string())
        );
    }

    #[test]
    fn foreign_key_aktif() {
        let db = Db::open_in_memory().expect("buka db in-memory");
        // playlist_tracks.video_id mereferensikan tracks — harus ditolak.
        let res = db.with(|c| {
            c.execute(
                "INSERT INTO playlist_tracks (playlist_id, video_id, position, added_at)
                 VALUES (1, 'tidak-ada', 0, 1)",
                [],
            )?;
            Ok(())
        });
        assert!(
            res.is_err(),
            "FK seharusnya menolak video_id yang tidak ada"
        );
    }
}
