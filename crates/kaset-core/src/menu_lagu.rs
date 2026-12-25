//! Logika menu aksi per-lagu yang dipakai bersama UI Android.
//!
//! Modul ini murni (tanpa DB, jaringan, atau FFI) supaya urutan item,
//! visibilitas "Putar berikutnya" pada lagu aktif, label Suka/Hapus dari suka,
//! status unduhan, dan teks umpan balik bisa diuji di `kaset-core`.

use crate::i18n::{teks, Bahasa, Kunci};

/// Aksi yang bisa muncul di menu aksi lagu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AksiMenuLagu {
    PutarBerikutnya,
    TambahKeAntrean,
    TambahKePlaylist,
    Suka,
    HapusDariSuka,
    UnduhOffline,
    BatalkanUnduhan,
    HapusUnduhan,
    LaguTerkait,
    LihatArtis,
    HapusDariPlaylist,
}

impl AksiMenuLagu {
    /// Kode stabil untuk jembatan FFI/Kotlin.
    pub fn kode(self) -> &'static str {
        match self {
            Self::PutarBerikutnya => "putar_berikutnya",
            Self::TambahKeAntrean => "tambah_ke_antrean",
            Self::TambahKePlaylist => "tambah_ke_playlist",
            Self::Suka => "suka",
            Self::HapusDariSuka => "hapus_dari_suka",
            Self::UnduhOffline => "unduh_offline",
            Self::BatalkanUnduhan => "batalkan_unduhan",
            Self::HapusUnduhan => "hapus_unduhan",
            Self::LaguTerkait => "lagu_terkait",
            Self::LihatArtis => "lihat_artis",
            Self::HapusDariPlaylist => "hapus_dari_playlist",
        }
    }

    /// Kebalikan dari [`kode`](Self::kode); kode asing diabaikan.
    pub fn dari_kode(kode: &str) -> Option<Self> {
        match kode.trim() {
            "putar_berikutnya" => Some(Self::PutarBerikutnya),
            "tambah_ke_antrean" => Some(Self::TambahKeAntrean),
            "tambah_ke_playlist" => Some(Self::TambahKePlaylist),
            "suka" => Some(Self::Suka),
            "hapus_dari_suka" => Some(Self::HapusDariSuka),
            "unduh_offline" => Some(Self::UnduhOffline),
            "batalkan_unduhan" => Some(Self::BatalkanUnduhan),
            "hapus_unduhan" => Some(Self::HapusUnduhan),
            "lagu_terkait" => Some(Self::LaguTerkait),
            "lihat_artis" => Some(Self::LihatArtis),
            "hapus_dari_playlist" => Some(Self::HapusDariPlaylist),
            _ => None,
        }
    }

    /// Aksi yang berpindah layar/sheet: tidak memunculkan umpan balik snackbar.
    pub fn menavigasi(self) -> bool {
        matches!(self, Self::LaguTerkait | Self::LihatArtis)
    }
}

/// Status unduhan offline satu lagu (cermin enum UI Android).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusOfflineMenu {
    #[default]
    Belum,
    Mengunduh,
    Tersimpan,
}

impl StatusOfflineMenu {
    /// Menerima nama enum Kotlin (`BELUM`, `MENGUNDUH`, `TERSIMPAN`)
    /// tanpa peduli huruf besar/kecil; nilai tak dikenal jatuh ke `Belum`.
    pub fn dari_str(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "MENGUNDUH" | "MENGUNDANG" => Self::Mengunduh,
            "TERSIMPAN" => Self::Tersimpan,
            _ => Self::Belum,
        }
    }
}

/// Kondisi yang menentukan isi menu. Semua input dari UI, tanpa efek samping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KondisiMenuLagu {
    pub suka: bool,
    pub status_offline: StatusOfflineMenu,
    /// Lagu yang sedang diputar: "Putar berikutnya" disembunyikan.
    pub lagu_sedang_diputar: bool,
    pub artis_ada: bool,
    /// Apakah pemanggil menyediakan callback untuk aksi opsional tersebut.
    pub ada_terkait: bool,
    pub ada_artis: bool,
    pub ada_hapus_playlist: bool,
    pub ada_unduh: bool,
    pub ada_batal_unduh: bool,
    pub ada_hapus_unduhan: bool,
}

/// Satu baris menu yang siap dirender UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemMenuLagu {
    pub aksi: AksiMenuLagu,
    pub label: &'static str,
    /// Baris memakai aksen (suka aktif, status unduhan).
    pub aksen: bool,
}

/// Susun item menu sesuai urutan UI yang disepakati.
///
/// Urutan: Putar berikutnya (kecuali lagu aktif), Tambah ke antrean, Tambah ke
/// playlist, Suka/Hapus dari suka, aksi offline sesuai status, Lagu terkait,
/// Lihat artis (bila nama artis ada), lalu Hapus dari playlist (bila konteks
/// playlist menyediakannya).
pub fn susun_menu(bahasa: Bahasa, k: KondisiMenuLagu) -> Vec<ItemMenuLagu> {
    let mut item = Vec::with_capacity(9);
    let tambah = |item: &mut Vec<ItemMenuLagu>, aksi: AksiMenuLagu, kunci: Kunci, aksen: bool| {
        item.push(ItemMenuLagu {
            aksi,
            label: teks(bahasa, kunci),
            aksen,
        });
    };

    if !k.lagu_sedang_diputar {
        tambah(
            &mut item,
            AksiMenuLagu::PutarBerikutnya,
            Kunci::AksiPutarBerikutnya,
            false,
        );
    }
    tambah(
        &mut item,
        AksiMenuLagu::TambahKeAntrean,
        Kunci::AksiTambahKeAntrean,
        false,
    );
    tambah(
        &mut item,
        AksiMenuLagu::TambahKePlaylist,
        Kunci::AksiTambahKePlaylist,
        false,
    );
    if k.suka {
        tambah(
            &mut item,
            AksiMenuLagu::HapusDariSuka,
            Kunci::AksiHapusDariSuka,
            true,
        );
    } else {
        tambah(&mut item, AksiMenuLagu::Suka, Kunci::AksiSuka, false);
    }

    match k.status_offline {
        StatusOfflineMenu::Mengunduh if k.ada_batal_unduh => {
            tambah(
                &mut item,
                AksiMenuLagu::BatalkanUnduhan,
                Kunci::AksiBatalkanUnduhan,
                true,
            );
        }
        StatusOfflineMenu::Tersimpan if k.ada_hapus_unduhan => {
            tambah(
                &mut item,
                AksiMenuLagu::HapusUnduhan,
                Kunci::AksiHapusUnduhan,
                true,
            );
        }
        StatusOfflineMenu::Belum if k.ada_unduh => {
            tambah(
                &mut item,
                AksiMenuLagu::UnduhOffline,
                Kunci::AksiUnduhOffline,
                false,
            );
        }
        _ => {}
    }

    if k.ada_terkait {
        tambah(
            &mut item,
            AksiMenuLagu::LaguTerkait,
            Kunci::AksiLaguTerkait,
            false,
        );
    }
    if k.ada_artis && k.artis_ada {
        tambah(
            &mut item,
            AksiMenuLagu::LihatArtis,
            Kunci::AksiLihatArtis,
            false,
        );
    }
    if k.ada_hapus_playlist {
        tambah(
            &mut item,
            AksiMenuLagu::HapusDariPlaylist,
            Kunci::AksiHapusDariPlaylist,
            false,
        );
    }

    item
}

/// Kunci teks umpan balik singkat setelah aksi dijalankan.
/// Aksi navigasi dan hapus-dari-playlist tidak memakai snackbar.
pub fn kunci_umpan_balik(aksi: AksiMenuLagu) -> Option<Kunci> {
    match aksi {
        AksiMenuLagu::PutarBerikutnya => Some(Kunci::UmpanDiputarBerikutnya),
        AksiMenuLagu::TambahKeAntrean => Some(Kunci::UmpanDitambahKeAntrean),
        AksiMenuLagu::TambahKePlaylist => Some(Kunci::UmpanDitambahKePlaylist),
        AksiMenuLagu::Suka => Some(Kunci::UmpanDisukai),
        AksiMenuLagu::HapusDariSuka => Some(Kunci::UmpanDihapusDariSuka),
        AksiMenuLagu::UnduhOffline => Some(Kunci::UmpanUnduhanDiantrekan),
        AksiMenuLagu::BatalkanUnduhan => Some(Kunci::UmpanUnduhanDibatalkan),
        AksiMenuLagu::HapusUnduhan => Some(Kunci::UmpanUnduhanDihapus),
        AksiMenuLagu::LaguTerkait | AksiMenuLagu::LihatArtis => None,
        AksiMenuLagu::HapusDariPlaylist => None,
    }
}

/// Teks umpan balik untuk kode aksi; string kosong bila aksi tidak punya
/// umpan balik atau kode tidak dikenal.
pub fn teks_umpan_balik(bahasa: Bahasa, aksi: AksiMenuLagu) -> &'static str {
    kunci_umpan_balik(aksi)
        .map(|k| teks(bahasa, k))
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Bahasa, Kunci};

    fn semua_ada() -> KondisiMenuLagu {
        KondisiMenuLagu {
            suka: false,
            status_offline: StatusOfflineMenu::Belum,
            lagu_sedang_diputar: false,
            artis_ada: true,
            ada_terkait: true,
            ada_artis: true,
            ada_hapus_playlist: false,
            ada_unduh: true,
            ada_batal_unduh: true,
            ada_hapus_unduhan: true,
        }
    }

    fn aksi(item: &[ItemMenuLagu]) -> Vec<AksiMenuLagu> {
        item.iter().map(|i| i.aksi).collect()
    }

    #[test]
    fn urutan_menu_sama_dengan_menu_cari() {
        let item = susun_menu(Bahasa::Id, semua_ada());
        assert_eq!(
            aksi(&item),
            vec![
                AksiMenuLagu::PutarBerikutnya,
                AksiMenuLagu::TambahKeAntrean,
                AksiMenuLagu::TambahKePlaylist,
                AksiMenuLagu::Suka,
                AksiMenuLagu::UnduhOffline,
                AksiMenuLagu::LaguTerkait,
                AksiMenuLagu::LihatArtis,
            ]
        );
        let label: Vec<&str> = item.iter().map(|i| i.label).collect();
        assert_eq!(
            label,
            vec![
                "Putar berikutnya",
                "Tambah ke antrean",
                "Tambah ke playlist",
                "Suka",
                "Unduh offline",
                "Lagu terkait",
                "Lihat artis",
            ]
        );
        assert!(item.iter().all(|i| !i.aksen));
    }

    #[test]
    fn lagu_aktif_menyembunyikan_putar_berikutnya() {
        let mut k = semua_ada();
        k.lagu_sedang_diputar = true;
        let item = susun_menu(Bahasa::Id, k);
        assert!(!aksi(&item).contains(&AksiMenuLagu::PutarBerikutnya));
        assert_eq!(
            item.first().map(|i| i.aksi),
            Some(AksiMenuLagu::TambahKeAntrean)
        );
        // Sisa urutan tidak berubah.
        assert_eq!(item.len(), 6);
        assert!(!item.iter().any(|i| i.aksi == AksiMenuLagu::PutarBerikutnya));
    }

    #[test]
    fn suka_menentukan_label_ikon_dan_umpan_balik() {
        let belum = susun_menu(Bahasa::Id, semua_ada());
        let suka_item = belum.iter().find(|i| i.aksi == AksiMenuLagu::Suka).unwrap();
        assert_eq!(suka_item.label, "Suka");
        assert!(!suka_item.aksen);

        let mut k = semua_ada();
        k.suka = true;
        let sudah = susun_menu(Bahasa::Id, k);
        assert!(!aksi(&sudah).contains(&AksiMenuLagu::Suka));
        let item = sudah
            .iter()
            .find(|i| i.aksi == AksiMenuLagu::HapusDariSuka)
            .unwrap();
        assert_eq!(item.label, "Hapus dari suka");
        assert!(item.aksen);
        assert_eq!(teks_umpan_balik(Bahasa::Id, AksiMenuLagu::Suka), "Disukai");
        assert_eq!(
            teks_umpan_balik(Bahasa::Id, AksiMenuLagu::HapusDariSuka),
            "Dihapus dari suka"
        );
    }

    #[test]
    fn status_offline_menentukan_satu_baris_aksi() {
        let mut k = semua_ada();
        k.status_offline = StatusOfflineMenu::Belum;
        let belum = susun_menu(Bahasa::Id, k);
        let baris: Vec<_> = belum
            .iter()
            .filter(|i| i.aksi == AksiMenuLagu::UnduhOffline)
            .collect();
        assert_eq!(baris.len(), 1);
        assert!(!baris[0].aksen);

        k.status_offline = StatusOfflineMenu::Mengunduh;
        let mengunduh = susun_menu(Bahasa::Id, k);
        let baris: Vec<_> = mengunduh
            .iter()
            .filter(|i| i.aksi == AksiMenuLagu::BatalkanUnduhan)
            .collect();
        assert_eq!(baris.len(), 1);
        assert_eq!(baris[0].label, "Batalkan unduhan");
        assert!(baris[0].aksen);
        assert!(!aksi(&mengunduh).contains(&AksiMenuLagu::UnduhOffline));

        k.status_offline = StatusOfflineMenu::Tersimpan;
        let tersimpan = susun_menu(Bahasa::Id, k);
        let baris: Vec<_> = tersimpan
            .iter()
            .filter(|i| i.aksi == AksiMenuLagu::HapusUnduhan)
            .collect();
        assert_eq!(baris.len(), 1);
        assert_eq!(baris[0].label, "Hapus unduhan");
        assert!(baris[0].aksen);
        assert!(!aksi(&tersimpan).contains(&AksiMenuLagu::BatalkanUnduhan));

        // Callback tidak tersedia -> baris offline tidak muncul.
        k.status_offline = StatusOfflineMenu::Mengunduh;
        k.ada_batal_unduh = false;
        let tanpa = susun_menu(Bahasa::Id, k);
        assert!(!aksi(&tanpa).iter().any(|a| matches!(
            a,
            AksiMenuLagu::BatalkanUnduhan | AksiMenuLagu::UnduhOffline | AksiMenuLagu::HapusUnduhan
        )));
    }

    #[test]
    fn aksi_opsional_mengikuti_kondisi_dan_artis() {
        let mut k = semua_ada();
        k.ada_terkait = false;
        k.ada_artis = false;
        let item = susun_menu(Bahasa::Id, k);
        assert!(!aksi(&item).contains(&AksiMenuLagu::LaguTerkait));
        assert!(!aksi(&item).contains(&AksiMenuLagu::LihatArtis));

        let mut k = semua_ada();
        k.artis_ada = false;
        let item = susun_menu(Bahasa::Id, k);
        assert!(!aksi(&item).contains(&AksiMenuLagu::LihatArtis));

        let mut k = semua_ada();
        k.ada_hapus_playlist = true;
        let item = susun_menu(Bahasa::Id, k);
        assert_eq!(
            item.last().map(|i| i.aksi),
            Some(AksiMenuLagu::HapusDariPlaylist)
        );
        assert_eq!(item.last().map(|i| i.label), Some("Hapus dari playlist"));
    }

    #[test]
    fn label_mengikuti_bahasa() {
        let item_id = susun_menu(Bahasa::Id, semua_ada());
        let item_en = susun_menu(Bahasa::En, semua_ada());
        let label_id: Vec<&str> = item_id.iter().map(|i| i.label).collect();
        let label_en: Vec<&str> = item_en.iter().map(|i| i.label).collect();
        assert_eq!(
            label_id,
            vec![
                "Putar berikutnya",
                "Tambah ke antrean",
                "Tambah ke playlist",
                "Suka",
                "Unduh offline",
                "Lagu terkait",
                "Lihat artis",
            ]
        );
        assert_eq!(
            label_en,
            vec![
                "Play next",
                "Add to queue",
                "Add to playlist",
                "Like",
                "Download offline",
                "Related songs",
                "View artist",
            ]
        );
        assert_eq!(
            susun_menu(Bahasa::En, semua_ada())[3].label,
            teks(Bahasa::En, Kunci::AksiSuka)
        );
    }

    #[test]
    fn kode_aksi_roundtrip_dan_klasifikasi_navigasi() {
        let semua = [
            AksiMenuLagu::PutarBerikutnya,
            AksiMenuLagu::TambahKeAntrean,
            AksiMenuLagu::TambahKePlaylist,
            AksiMenuLagu::Suka,
            AksiMenuLagu::HapusDariSuka,
            AksiMenuLagu::UnduhOffline,
            AksiMenuLagu::BatalkanUnduhan,
            AksiMenuLagu::HapusUnduhan,
            AksiMenuLagu::LaguTerkait,
            AksiMenuLagu::LihatArtis,
            AksiMenuLagu::HapusDariPlaylist,
        ];
        for a in semua {
            assert_eq!(AksiMenuLagu::dari_kode(a.kode()), Some(a));
            assert_ne!(a.kode(), "");
        }
        assert_eq!(AksiMenuLagu::dari_kode("tidak_ada"), None);
        assert!(AksiMenuLagu::LaguTerkait.menavigasi());
        assert!(AksiMenuLagu::LihatArtis.menavigasi());
        assert!(!AksiMenuLagu::PutarBerikutnya.menavigasi());
        assert!(!AksiMenuLagu::TambahKePlaylist.menavigasi());
    }

    #[test]
    fn umpan_balik_semua_aksi_berbahasa_dan_navigasi_kosong() {
        for a in [
            AksiMenuLagu::PutarBerikutnya,
            AksiMenuLagu::TambahKeAntrean,
            AksiMenuLagu::TambahKePlaylist,
            AksiMenuLagu::Suka,
            AksiMenuLagu::HapusDariSuka,
            AksiMenuLagu::UnduhOffline,
            AksiMenuLagu::BatalkanUnduhan,
            AksiMenuLagu::HapusUnduhan,
        ] {
            let id = teks_umpan_balik(Bahasa::Id, a);
            let en = teks_umpan_balik(Bahasa::En, a);
            assert!(!id.trim().is_empty(), "{:?} ID kosong", a);
            assert!(!en.trim().is_empty(), "{:?} EN kosong", a);
            assert_ne!(id, en, "{:?} harus diterjemahkan", a);
        }
        for a in [
            AksiMenuLagu::LaguTerkait,
            AksiMenuLagu::LihatArtis,
            AksiMenuLagu::HapusDariPlaylist,
        ] {
            assert_eq!(teks_umpan_balik(Bahasa::Id, a), "");
            assert_eq!(teks_umpan_balik(Bahasa::En, a), "");
        }
    }

    #[test]
    fn status_offline_menerima_nama_enum_kotlin_dan_fallback() {
        assert_eq!(
            StatusOfflineMenu::dari_str("BELUM"),
            StatusOfflineMenu::Belum
        );
        assert_eq!(
            StatusOfflineMenu::dari_str("MENGUNDUH"),
            StatusOfflineMenu::Mengunduh
        );
        assert_eq!(
            StatusOfflineMenu::dari_str("mengunduh"),
            StatusOfflineMenu::Mengunduh
        );
        assert_eq!(
            StatusOfflineMenu::dari_str("TERSIMPAN"),
            StatusOfflineMenu::Tersimpan
        );
        assert_eq!(
            StatusOfflineMenu::dari_str("asing"),
            StatusOfflineMenu::Belum
        );
        assert_eq!(StatusOfflineMenu::dari_str(""), StatusOfflineMenu::Belum);
    }
}
