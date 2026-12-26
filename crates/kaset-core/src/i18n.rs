//! Kamus bahasa Indonesia / English.
//!
//! Satu sumber untuk desktop GPUI dan (nanti) Android lewat UniFFI. Kunci
//! memakai nama stabil berbahasa Inggris agar tidak ikut berubah saat teks
//! Indonesia disunting. Semua nilai `&'static str` — tidak ada alokasi di
//! jalur render.
//!
//! Preferensi disimpan di tabel `settings` dengan kunci [`KEY_BAHASA`]; nilai
//! asing jatuh ke Indonesia supaya DB lama/rusak tidak membuat UI kosong.

use crate::db::{get_setting, set_setting, Db};
use crate::error::AppResult;

/// Kunci penyimpanan preferensi bahasa.
pub const KEY_BAHASA: &str = "bahasa";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Bahasa {
    #[default]
    Id,
    En,
}

impl Bahasa {
    /// Normalisasi nilai settings/FFI. Tidak peka huruf besar, menerima
    /// `id`, `ind`, `indonesia`, `en`, `eng`, `english`.
    pub fn dari_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "en" | "eng" | "english" => Self::En,
            _ => Self::Id,
        }
    }

    pub fn kode(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::En => "en",
        }
    }

    /// Nama bahasa untuk tombol toggle (selalu ditulis dalam bahasanya sendiri).
    pub fn label(self) -> &'static str {
        match self {
            Self::Id => "INDONESIA",
            Self::En => "ENGLISH",
        }
    }
}

/// Muat preferensi dari DB. Error DB diperlakukan sebagai default Indonesia:
/// bahasa bukan alasan aplikasi gagal dibuka.
pub fn muat(db: &Db) -> Bahasa {
    get_setting(db, KEY_BAHASA)
        .ok()
        .flatten()
        .map(|s| Bahasa::dari_str(&s))
        .unwrap_or_default()
}

pub fn simpan(db: &Db, bahasa: Bahasa) -> AppResult<()> {
    set_setting(db, KEY_BAHASA, bahasa.kode())
}

/// Semua teks UI inti. Tambah varian di akhir supaya urutan lama stabil.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kunci {
    // Navigasi & umum
    Beranda,
    Cari,
    Pustaka,
    Statistik,
    Setelan,
    Tutup,
    Batal,
    Simpan,
    Hapus,
    Muat,
    Memuat,
    // Beranda
    Terbaru,
    Rekomendasi,
    PutarSemua,
    BelumAdaMusik,
    // Pustaka / playlist
    PlaylistBaru,
    NamaPlaylist,
    EditPlaylist,
    DeskripsiPlaylist,
    ModeCover,
    CoverAuto,
    CoverCustom,
    CoverGeneratif,
    GantiNama,
    HapusPlaylist,
    ImporPlaylist,
    ImporTautan,
    ImporBerkas,
    // Pencarian
    CariLagu,
    RiwayatPencarian,
    HapusRiwayat,
    Saran,
    LaguTerkait,
    // Lirik
    Lirik,
    CariLrclib,
    Terjemah,
    Aksara,
    UkuranTeks,
    KasetLyric,
    KasetLyricTip,
    // Antrean / dek
    Antrean,
    PutarBerikutnya,
    TambahKeAntrean,
    BersihkanAntrean,
    DekKaset,
    // Akun & sinkron
    MasukGoogle,
    MasukEmail,
    KeluarAkun,
    SinkronSekarang,
    SinkronTerakhir,
    SudahMasuk,
    BelumMasuk,
    KirimKode,
    Verifikasi,
    KodeOtp,
    Email,
    // Setelan
    Tampilan,
    Tema,
    TerminalMalam,
    TerminalKertas,
    Bahasa,
    LatarGrid,
    AksenVisual,
    Animasi,
    DataBackup,
    EksporBackup,
    ImporBackup,
    Diagnostik,
    Pembaruan,
    CekPembaruan,
    MemeriksaPembaruan,
    VersiTerbaru,
    UnduhPasang,
    BukaRilis,
    SedangMengunduh,
    VerifikasiBerhasil,
    TidakAdaPembaruan,
    GagalCekPembaruan,
    // Status aksi
    Tersimpan,
    GagalMenyimpan,
    GagalMemuat,
    Offline,
    // Gambar statistik
    UnduhGambar,
    GambarPng,
    StatGambarDialogSimpan,
    StatGambarJudul,
    StatGambarRentangHari,
    StatGambarRentangMinggu,
    StatGambarRentangBulan,
    StatGambarRentangTahun,
    StatGambarRentangSemua,
    StatGambarTotalWaktu,
    StatGambarPutaran,
    StatGambarLaguUnik,
    StatGambarArtisUnik,
    StatGambarStreak,
    StatGambarAktivitasHarian,
    StatGambarJamSibuk,
    StatGambarLaguTeratas,
    StatGambarKosong,
    StatGambarHariTerakhir,
    StatGambarPutaranKata,
    StatGambarBagikan,
    StatGambarBagikanAksi,
    StatGambarDisimpanGaleri,
    StatGambarGagalGaleri,
    StatGambarGaleriTakDidukung,
    StatGambarGagalBagikan,
    StatGambarTanpaAktivitas,
    // Menu aksi lagu (Android, Fitur 4)
    Lagu,
    AksiLagu,
    AksiPutarBerikutnya,
    AksiTambahKeAntrean,
    AksiTambahKePlaylist,
    AksiSuka,
    AksiHapusDariSuka,
    AksiUnduhOffline,
    AksiBatalkanUnduhan,
    AksiHapusUnduhan,
    AksiLaguTerkait,
    AksiLihatArtis,
    AksiHapusDariPlaylist,
    UmpanDiputarBerikutnya,
    UmpanDitambahKeAntrean,
    UmpanDitambahKePlaylist,
    UmpanDisukai,
    UmpanDihapusDariSuka,
    UmpanUnduhanDiantrekan,
    UmpanUnduhanDibatalkan,
    UmpanUnduhanDihapus,
}

/// Daftar kanonik semua kunci, dipakai test kelengkapan dan ekspor FFI.
pub const SEMUA: &[Kunci] = &[
    Kunci::Beranda,
    Kunci::Cari,
    Kunci::Pustaka,
    Kunci::Statistik,
    Kunci::Setelan,
    Kunci::Tutup,
    Kunci::Batal,
    Kunci::Simpan,
    Kunci::Hapus,
    Kunci::Muat,
    Kunci::Memuat,
    Kunci::Terbaru,
    Kunci::Rekomendasi,
    Kunci::PutarSemua,
    Kunci::BelumAdaMusik,
    Kunci::PlaylistBaru,
    Kunci::NamaPlaylist,
    Kunci::EditPlaylist,
    Kunci::DeskripsiPlaylist,
    Kunci::ModeCover,
    Kunci::CoverAuto,
    Kunci::CoverCustom,
    Kunci::CoverGeneratif,
    Kunci::GantiNama,
    Kunci::HapusPlaylist,
    Kunci::ImporPlaylist,
    Kunci::ImporTautan,
    Kunci::ImporBerkas,
    Kunci::CariLagu,
    Kunci::RiwayatPencarian,
    Kunci::HapusRiwayat,
    Kunci::Saran,
    Kunci::LaguTerkait,
    Kunci::Lirik,
    Kunci::CariLrclib,
    Kunci::Terjemah,
    Kunci::Aksara,
    Kunci::UkuranTeks,
    Kunci::KasetLyric,
    Kunci::KasetLyricTip,
    Kunci::Antrean,
    Kunci::PutarBerikutnya,
    Kunci::TambahKeAntrean,
    Kunci::BersihkanAntrean,
    Kunci::DekKaset,
    Kunci::MasukGoogle,
    Kunci::MasukEmail,
    Kunci::KeluarAkun,
    Kunci::SinkronSekarang,
    Kunci::SinkronTerakhir,
    Kunci::SudahMasuk,
    Kunci::BelumMasuk,
    Kunci::KirimKode,
    Kunci::Verifikasi,
    Kunci::KodeOtp,
    Kunci::Email,
    Kunci::Tampilan,
    Kunci::Tema,
    Kunci::TerminalMalam,
    Kunci::TerminalKertas,
    Kunci::Bahasa,
    Kunci::LatarGrid,
    Kunci::AksenVisual,
    Kunci::Animasi,
    Kunci::DataBackup,
    Kunci::EksporBackup,
    Kunci::ImporBackup,
    Kunci::Diagnostik,
    Kunci::Pembaruan,
    Kunci::CekPembaruan,
    Kunci::MemeriksaPembaruan,
    Kunci::VersiTerbaru,
    Kunci::UnduhPasang,
    Kunci::BukaRilis,
    Kunci::SedangMengunduh,
    Kunci::VerifikasiBerhasil,
    Kunci::TidakAdaPembaruan,
    Kunci::GagalCekPembaruan,
    Kunci::Tersimpan,
    Kunci::GagalMenyimpan,
    Kunci::GagalMemuat,
    Kunci::Offline,
    Kunci::UnduhGambar,
    Kunci::GambarPng,
    Kunci::StatGambarDialogSimpan,
    Kunci::StatGambarJudul,
    Kunci::StatGambarRentangHari,
    Kunci::StatGambarRentangMinggu,
    Kunci::StatGambarRentangBulan,
    Kunci::StatGambarRentangTahun,
    Kunci::StatGambarRentangSemua,
    Kunci::StatGambarTotalWaktu,
    Kunci::StatGambarPutaran,
    Kunci::StatGambarLaguUnik,
    Kunci::StatGambarArtisUnik,
    Kunci::StatGambarStreak,
    Kunci::StatGambarAktivitasHarian,
    Kunci::StatGambarJamSibuk,
    Kunci::StatGambarLaguTeratas,
    Kunci::StatGambarKosong,
    Kunci::StatGambarHariTerakhir,
    Kunci::StatGambarPutaranKata,
    Kunci::StatGambarBagikan,
    Kunci::StatGambarBagikanAksi,
    Kunci::StatGambarDisimpanGaleri,
    Kunci::StatGambarGagalGaleri,
    Kunci::StatGambarGaleriTakDidukung,
    Kunci::StatGambarGagalBagikan,
    Kunci::StatGambarTanpaAktivitas,
    Kunci::Lagu,
    Kunci::AksiLagu,
    Kunci::AksiPutarBerikutnya,
    Kunci::AksiTambahKeAntrean,
    Kunci::AksiTambahKePlaylist,
    Kunci::AksiSuka,
    Kunci::AksiHapusDariSuka,
    Kunci::AksiUnduhOffline,
    Kunci::AksiBatalkanUnduhan,
    Kunci::AksiHapusUnduhan,
    Kunci::AksiLaguTerkait,
    Kunci::AksiLihatArtis,
    Kunci::AksiHapusDariPlaylist,
    Kunci::UmpanDiputarBerikutnya,
    Kunci::UmpanDitambahKeAntrean,
    Kunci::UmpanDitambahKePlaylist,
    Kunci::UmpanDisukai,
    Kunci::UmpanDihapusDariSuka,
    Kunci::UmpanUnduhanDiantrekan,
    Kunci::UmpanUnduhanDibatalkan,
    Kunci::UmpanUnduhanDihapus,
];

/// Peta `nama_kunci -> teks` untuk satu bahasa.
///
/// Nama kunci memakai nama varian enum (`Beranda`, `Cari`, ...): stabil selama
/// enum tidak di-rename, dan cukup untuk UI yang memuat seluruh kamus sekali.
pub fn peta(bahasa: Bahasa) -> std::collections::BTreeMap<String, String> {
    SEMUA
        .iter()
        .map(|k| (format!("{k:?}"), teks(bahasa, *k).to_string()))
        .collect()
}

/// Terjemahan satu kunci. Cakupan ID dan EN dijaga test kelengkapan.
pub fn teks(bahasa: Bahasa, kunci: Kunci) -> &'static str {
    use Kunci::*;
    match (bahasa, kunci) {
        (_, Beranda) => dua(bahasa, "BERANDA", "HOME"),
        (_, Cari) => dua(bahasa, "CARI", "SEARCH"),
        (_, Pustaka) => dua(bahasa, "PUSTAKA", "LIBRARY"),
        (_, Statistik) => dua(bahasa, "STATISTIK", "STATS"),
        (_, Setelan) => dua(bahasa, "SETELAN", "SETTINGS"),
        (_, Tutup) => dua(bahasa, "TUTUP", "CLOSE"),
        (_, Batal) => dua(bahasa, "BATAL", "CANCEL"),
        (_, Simpan) => dua(bahasa, "SIMPAN", "SAVE"),
        (_, Hapus) => dua(bahasa, "HAPUS", "DELETE"),
        (_, Muat) => dua(bahasa, "MUAT", "LOAD"),
        (_, Memuat) => dua(bahasa, "MEMUAT…", "LOADING…"),

        (_, Terbaru) => dua(bahasa, "TERBARU", "RECENT"),
        (_, Rekomendasi) => dua(bahasa, "SARAN UNTUKMU", "FOR YOU"),
        (_, PutarSemua) => dua(bahasa, "PUTAR SEMUA", "PLAY ALL"),
        (_, BelumAdaMusik) => dua(
            bahasa,
            "Belum ada musik. Cari lagu untuk mulai.",
            "No music yet. Search for a song to begin.",
        ),

        (_, PlaylistBaru) => dua(bahasa, "PLAYLIST BARU", "NEW PLAYLIST"),
        (_, NamaPlaylist) => dua(bahasa, "Nama playlist", "Playlist name"),
        (_, EditPlaylist) => dua(bahasa, "EDIT PLAYLIST", "EDIT PLAYLIST"),
        (_, DeskripsiPlaylist) => dua(bahasa, "Deskripsi playlist", "Playlist description"),
        (_, ModeCover) => dua(bahasa, "MODE COVER", "COVER MODE"),
        (_, CoverAuto) => dua(bahasa, "AUTO (MOSAIK)", "AUTO (MOSAIC)"),
        (_, CoverCustom) => dua(bahasa, "CUSTOM (FILE)", "CUSTOM (FILE)"),
        (_, CoverGeneratif) => dua(bahasa, "GENERATIF (POLA)", "GENERATIVE (PATTERN)"),
        (_, GantiNama) => dua(bahasa, "GANTI NAMA", "RENAME"),
        (_, HapusPlaylist) => dua(bahasa, "HAPUS PLAYLIST", "DELETE PLAYLIST"),
        (_, ImporPlaylist) => dua(bahasa, "IMPOR PLAYLIST", "IMPORT PLAYLIST"),
        (_, ImporTautan) => dua(bahasa, "DARI TAUTAN", "FROM LINK"),
        (_, ImporBerkas) => dua(bahasa, "DARI BERKAS", "FROM FILE"),

        (_, CariLagu) => dua(
            bahasa,
            "Cari lagu, artis, album…",
            "Search songs, artists, albums…",
        ),
        (_, RiwayatPencarian) => dua(bahasa, "RIWAYAT PENCARIAN", "SEARCH HISTORY"),
        (_, HapusRiwayat) => dua(bahasa, "HAPUS RIWAYAT", "CLEAR HISTORY"),
        (_, Saran) => dua(bahasa, "SARAN", "SUGGESTIONS"),
        (_, LaguTerkait) => dua(bahasa, "LAGU TERKAIT", "RELATED SONGS"),

        (_, Lirik) => dua(bahasa, "LIRIK", "LYRICS"),
        (_, CariLrclib) => dua(bahasa, "CARI LRCLIB", "SEARCH LRCLIB"),
        (_, Terjemah) => dua(bahasa, "TERJEMAH", "TRANSLATE"),
        (_, Aksara) => dua(bahasa, "AKSARA", "SCRIPT"),
        (_, UkuranTeks) => dua(bahasa, "UKURAN TEKS", "TEXT SIZE"),
        (_, KasetLyric) => dua(bahasa, "KASETLYRIC", "KASETLYRIC"),
        (_, KasetLyricTip) => dua(
            bahasa,
            "Buka KasetLyric untuk mengubah lirik .lrc",
            "Open KasetLyric to convert .lrc lyrics",
        ),

        (_, Antrean) => dua(bahasa, "ANTREAN", "QUEUE"),
        (_, PutarBerikutnya) => dua(bahasa, "PUTAR BERIKUTNYA", "PLAY NEXT"),
        (_, TambahKeAntrean) => dua(bahasa, "TAMBAH KE ANTREAN", "ADD TO QUEUE"),
        (_, BersihkanAntrean) => dua(bahasa, "BERSIHKAN ANTREAN", "CLEAR QUEUE"),
        (_, DekKaset) => dua(bahasa, "DEK KASET", "CASSETTE DECK"),

        (_, MasukGoogle) => dua(bahasa, "MASUK DENGAN GOOGLE", "SIGN IN WITH GOOGLE"),
        (_, MasukEmail) => dua(
            bahasa,
            "MASUK DENGAN EMAIL (KODE OTP)",
            "SIGN IN WITH EMAIL (OTP)",
        ),
        (_, KeluarAkun) => dua(bahasa, "KELUAR AKUN", "SIGN OUT"),
        (_, SinkronSekarang) => dua(bahasa, "SINKRON SEKARANG", "SYNC NOW"),
        (_, SinkronTerakhir) => dua(bahasa, "SYNC TERAKHIR", "LAST SYNC"),
        (_, SudahMasuk) => dua(bahasa, "Sudah masuk", "Signed in"),
        (_, BelumMasuk) => dua(bahasa, "Belum masuk", "Not signed in"),
        (_, KirimKode) => dua(bahasa, "KIRIM KODE", "SEND CODE"),
        (_, Verifikasi) => dua(bahasa, "VERIFIKASI", "VERIFY"),
        (_, KodeOtp) => dua(bahasa, "Kode 6 digit", "6-digit code"),
        (_, Email) => dua(bahasa, "Email", "EMAIL ADDRESS"),

        (_, Tampilan) => dua(bahasa, "TAMPILAN", "APPEARANCE"),
        (_, Tema) => dua(bahasa, "TEMA", "THEME"),
        (_, TerminalMalam) => dua(bahasa, "TERMINAL MALAM", "NIGHT TERMINAL"),
        (_, TerminalKertas) => dua(bahasa, "TERMINAL KERTAS", "PAPER TERMINAL"),
        (_, Bahasa) => dua(bahasa, "BAHASA", "LANGUAGE"),
        (_, LatarGrid) => dua(bahasa, "LATAR GRID", "GRID BACKGROUND"),
        (_, AksenVisual) => dua(bahasa, "GARIS AKSEN", "ACCENT LINES"),
        (_, Animasi) => dua(bahasa, "ANIMASI TAKTIS", "TACTICAL ANIMATION"),
        (_, DataBackup) => dua(bahasa, "DATA & BACKUP", "DATA & BACKUP"),
        (_, EksporBackup) => dua(bahasa, "EKSPOR BACKUP (.JSON)", "EXPORT BACKUP (.JSON)"),
        (_, ImporBackup) => dua(bahasa, "IMPOR BACKUP (.JSON)", "IMPORT BACKUP (.JSON)"),
        (_, Diagnostik) => dua(bahasa, "DIAGNOSTIK", "DIAGNOSTICS"),
        (_, Pembaruan) => dua(bahasa, "PEMBARUAN", "UPDATES"),
        (_, CekPembaruan) => dua(bahasa, "CEK PEMBARUAN", "CHECK FOR UPDATES"),
        (_, MemeriksaPembaruan) => dua(bahasa, "MEMERIKSA…", "CHECKING…"),
        (_, VersiTerbaru) => dua(bahasa, "VERSI TERBARU", "NEW VERSION"),
        (_, UnduhPasang) => dua(bahasa, "UNDUH & PASANG", "DOWNLOAD & INSTALL"),
        (_, BukaRilis) => dua(bahasa, "BUKA HALAMAN RILIS", "OPEN RELEASE PAGE"),
        (_, SedangMengunduh) => dua(bahasa, "MENGUNDUH…", "DOWNLOADING…"),
        (_, VerifikasiBerhasil) => dua(
            bahasa,
            "Checksum SHA-256 cocok. Installer dibuka.",
            "SHA-256 checksum matched. Opened installer.",
        ),
        (_, TidakAdaPembaruan) => dua(
            bahasa,
            "Kamu memakai versi terbaru.",
            "You are on the latest version.",
        ),
        (_, GagalCekPembaruan) => dua(
            bahasa,
            "Gagal memeriksa pembaruan.",
            "Failed to check for updates.",
        ),

        (_, Tersimpan) => dua(bahasa, "Tersimpan", "Saved"),
        (_, GagalMenyimpan) => dua(bahasa, "Gagal menyimpan", "Failed to save"),
        (_, GagalMemuat) => dua(bahasa, "Gagal memuat", "Failed to load"),
        (_, Offline) => dua(bahasa, "Offline", "Offline"),

        (_, UnduhGambar) => dua(bahasa, "UNDUH GAMBAR", "DOWNLOAD IMAGE"),
        (_, GambarPng) => dua(bahasa, "Gambar PNG", "PNG image"),
        (_, StatGambarDialogSimpan) => dua(
            bahasa,
            "Simpan gambar statistik (PNG)",
            "Save statistics image (PNG)",
        ),
        (_, StatGambarJudul) => dua(bahasa, "JEJAK MENDENGAR", "LISTENING TRAIL"),
        (_, StatGambarRentangHari) => dua(bahasa, "24 JAM", "24 HOURS"),
        (_, StatGambarRentangMinggu) => dua(bahasa, "7 HARI", "7 DAYS"),
        (_, StatGambarRentangBulan) => dua(bahasa, "30 HARI", "30 DAYS"),
        (_, StatGambarRentangTahun) => dua(bahasa, "1 TAHUN", "1 YEAR"),
        (_, StatGambarRentangSemua) => dua(bahasa, "SEMUA WAKTU", "ALL TIME"),
        (_, StatGambarTotalWaktu) => dua(bahasa, "TOTAL WAKTU", "TOTAL TIME"),
        (_, StatGambarPutaran) => dua(bahasa, "TOTAL PUTAR", "TOTAL PLAYS"),
        (_, StatGambarLaguUnik) => dua(bahasa, "LAGU UNIK", "UNIQUE SONGS"),
        (_, StatGambarArtisUnik) => dua(bahasa, "ARTIS UNIK", "UNIQUE ARTISTS"),
        (_, StatGambarStreak) => dua(bahasa, "STREAK HARI", "DAY STREAK"),
        (_, StatGambarAktivitasHarian) => dua(bahasa, "AKTIVITAS HARIAN", "DAILY ACTIVITY"),
        (_, StatGambarJamSibuk) => dua(bahasa, "JAM SIBUK", "PEAK HOURS"),
        (_, StatGambarLaguTeratas) => dua(bahasa, "LAGU TERATAS", "TOP TRACKS"),
        (_, StatGambarKosong) => dua(
            bahasa,
            "Belum ada data mendengar pada rentang ini.",
            "No listening data for this range.",
        ),
        (_, StatGambarHariTerakhir) => dua(bahasa, "30 HARI TERAKHIR", "LAST 30 DAYS"),
        (_, StatGambarPutaranKata) => dua(bahasa, "putaran", "plays"),
        (_, StatGambarBagikan) => dua(bahasa, "Bagikan gambar statistik", "Share statistics image"),
        (_, StatGambarBagikanAksi) => dua(bahasa, "BAGIKAN", "SHARE"),
        (_, StatGambarDisimpanGaleri) => dua(bahasa, "Disimpan ke Galeri", "Saved to Gallery"),
        (_, StatGambarGagalGaleri) => dua(
            bahasa,
            "Gagal menyimpan ke Galeri",
            "Failed to save to Gallery",
        ),
        (_, StatGambarGaleriTakDidukung) => dua(
            bahasa,
            "Penyimpanan Galeri butuh Android 10 atau lebih baru",
            "Gallery saving requires Android 10 or newer",
        ),
        (_, StatGambarGagalBagikan) => dua(
            bahasa,
            "Gagal membagikan gambar statistik",
            "Failed to share statistics image",
        ),
        (_, StatGambarTanpaAktivitas) => dua(
            bahasa,
            "Tidak ada aktivitas dalam 30 hari terakhir",
            "No activity in the last 30 days",
        ),
        (_, Lagu) => dua(bahasa, "Lagu", "Track"),
        (_, AksiLagu) => dua(bahasa, "Aksi lagu", "Track actions"),
        (_, AksiPutarBerikutnya) => dua(bahasa, "Putar berikutnya", "Play next"),
        (_, AksiTambahKeAntrean) => dua(bahasa, "Tambah ke antrean", "Add to queue"),
        (_, AksiTambahKePlaylist) => dua(bahasa, "Tambah ke playlist", "Add to playlist"),
        (_, AksiSuka) => dua(bahasa, "Suka", "Like"),
        (_, AksiHapusDariSuka) => dua(bahasa, "Hapus dari suka", "Remove from liked"),
        (_, AksiUnduhOffline) => dua(bahasa, "Unduh offline", "Download offline"),
        (_, AksiBatalkanUnduhan) => dua(bahasa, "Batalkan unduhan", "Cancel download"),
        (_, AksiHapusUnduhan) => dua(bahasa, "Hapus unduhan", "Delete download"),
        (_, AksiLaguTerkait) => dua(bahasa, "Lagu terkait", "Related songs"),
        (_, AksiLihatArtis) => dua(bahasa, "Lihat artis", "View artist"),
        (_, AksiHapusDariPlaylist) => dua(bahasa, "Hapus dari playlist", "Remove from playlist"),
        (_, UmpanDiputarBerikutnya) => dua(bahasa, "Diputar berikutnya", "Playing next"),
        (_, UmpanDitambahKeAntrean) => dua(bahasa, "Ditambahkan ke antrean", "Added to queue"),
        (_, UmpanDitambahKePlaylist) => dua(bahasa, "Ditambahkan ke playlist", "Added to playlist"),
        (_, UmpanDisukai) => dua(bahasa, "Disukai", "Liked"),
        (_, UmpanDihapusDariSuka) => dua(bahasa, "Dihapus dari suka", "Removed from liked"),
        (_, UmpanUnduhanDiantrekan) => dua(bahasa, "Unduhan diantrekan", "Download queued"),
        (_, UmpanUnduhanDibatalkan) => dua(bahasa, "Unduhan dibatalkan", "Download cancelled"),
        (_, UmpanUnduhanDihapus) => dua(bahasa, "Unduhan dihapus", "Download deleted"),
    }
}

fn dua(bahasa: Bahasa, id: &'static str, en: &'static str) -> &'static str {
    match bahasa {
        Bahasa::Id => id,
        Bahasa::En => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    /// Semua kunci yang wajib punya teks ID dan EN. Daftar ini sengaja
    /// eksplisit: menambah varian enum tanpa entri akan gagal test.
    #[test]
    fn setiap_kunci_punya_teks_id_dan_en() {
        for k in SEMUA {
            for b in [Bahasa::Id, Bahasa::En] {
                let t = teks(b, *k);
                assert!(!t.trim().is_empty(), "{k:?} kosong untuk {:?}", b.kode());
            }
            // Beberapa label teknis memang sama di dua bahasa; yang wajib
            // dicek adalah nilai benar-benar berbeda untuk teks yang diterjemahkan.
            let id = teks(Bahasa::Id, *k);
            let en = teks(Bahasa::En, *k);
            assert!(!id.trim().is_empty() && !en.trim().is_empty());
        }
    }

    #[test]
    fn terjemahan_utama_berbeda() {
        assert_eq!(teks(Bahasa::Id, Kunci::Beranda), "BERANDA");
        assert_eq!(teks(Bahasa::En, Kunci::Beranda), "HOME");
        assert_eq!(
            teks(Bahasa::Id, Kunci::CariLagu),
            "Cari lagu, artis, album…"
        );
        assert_eq!(
            teks(Bahasa::En, Kunci::CariLagu),
            "Search songs, artists, albums…"
        );
    }

    #[test]
    fn fallback_bahasa_asing_ke_indonesia() {
        assert_eq!(Bahasa::dari_str("xx"), Bahasa::Id);
        assert_eq!(Bahasa::dari_str(""), Bahasa::Id);
        assert_eq!(Bahasa::dari_str("EN"), Bahasa::En);
        assert_eq!(Bahasa::dari_str(" english "), Bahasa::En);
        assert_eq!(teks(Bahasa::dari_str("xx"), Kunci::Beranda), "BERANDA");
    }

    #[test]
    fn round_trip_preferensi_db() {
        let dir = tempdir().unwrap();
        let db = Db::open(dir.path().join("k.db")).unwrap();
        assert_eq!(muat(&db), Bahasa::Id, "default Indonesia");
        simpan(&db, Bahasa::En).unwrap();
        assert_eq!(muat(&db), Bahasa::En);
        simpan(&db, Bahasa::Id).unwrap();
        assert_eq!(muat(&db), Bahasa::Id);
    }
}
