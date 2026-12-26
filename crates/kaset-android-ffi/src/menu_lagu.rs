//! Jembatan tipis menu aksi lagu. Seluruh keputusan ada di
//! `kaset_core::menu_lagu`; modul ini hanya memetakan tipe untuk Kotlin.

use kaset_core::i18n::Bahasa;
use kaset_core::menu_lagu::{teks_umpan_balik, AksiMenuLagu, KondisiMenuLagu, StatusOfflineMenu};

/// Satu baris menu aksi siap render di Compose.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AndroidItemMenuLagu {
    /// Kode aksi stabil, mis. `putar_berikutnya`, `suka`, `unduh_offline`.
    pub jenis: String,
    /// Label yang sudah diterjemahkan sesuai bahasa aktif.
    pub label: String,
    /// Baris memakai warna aksen (suka aktif / aksi unduhan).
    pub aksen: bool,
}

/// Susun item menu aksi lagu untuk UI Android.
#[uniffi::export]
#[allow(clippy::too_many_arguments)]
pub fn menu_lagu_android(
    bahasa: String,
    suka: bool,
    status_offline: String,
    lagu_sedang_diputar: bool,
    artis_ada: bool,
    ada_terkait: bool,
    ada_artis: bool,
    ada_hapus_playlist: bool,
    ada_unduh: bool,
    ada_batal_unduh: bool,
    ada_hapus_unduhan: bool,
) -> Vec<AndroidItemMenuLagu> {
    let kondisi = KondisiMenuLagu {
        suka,
        status_offline: StatusOfflineMenu::dari_str(&status_offline),
        lagu_sedang_diputar,
        artis_ada,
        ada_terkait,
        ada_artis,
        ada_hapus_playlist,
        ada_unduh,
        ada_batal_unduh,
        ada_hapus_unduhan,
    };
    kaset_core::menu_lagu::susun_menu(Bahasa::dari_str(&bahasa), kondisi)
        .into_iter()
        .map(|item| AndroidItemMenuLagu {
            jenis: item.aksi.kode().to_string(),
            label: item.label.to_string(),
            aksen: item.aksen,
        })
        .collect()
}

/// Teks umpan balik singkat untuk kode aksi; string kosong bila tidak ada.
#[uniffi::export]
pub fn umpan_balik_menu(bahasa: String, aksi: String) -> String {
    let Some(aksi) = AksiMenuLagu::dari_kode(&aksi) else {
        return String::new();
    };
    teks_umpan_balik(Bahasa::dari_str(&bahasa), aksi).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_aktif_menyembunyikan_putar_berikutnya_dan_memetakan_bahasa() {
        let item = menu_lagu_android(
            "en".into(),
            true,
            "TERSIMPAN".into(),
            true,
            true,
            true,
            true,
            false,
            true,
            true,
            true,
        );
        let jenis: Vec<&str> = item.iter().map(|i| i.jenis.as_str()).collect();
        assert_eq!(
            jenis,
            vec![
                "tambah_ke_antrean",
                "tambah_ke_playlist",
                "hapus_dari_suka",
                "hapus_unduhan",
                "lagu_terkait",
                "lihat_artis",
            ]
        );
        assert_eq!(item[2].label, "Remove from liked");
        assert!(item[2].aksen);
        assert_eq!(item[3].label, "Delete download");
        assert!(item[3].aksen);
    }

    #[test]
    fn umpan_balik_dan_kode_asing_aman() {
        assert_eq!(
            umpan_balik_menu("id".into(), "tambah_ke_antrean".into()),
            "Ditambahkan ke antrean"
        );
        assert_eq!(
            umpan_balik_menu("en".into(), "tambah_ke_antrean".into()),
            "Added to queue"
        );
        assert_eq!(umpan_balik_menu("id".into(), "lagu_terkait".into()), "");
        assert_eq!(umpan_balik_menu("id".into(), "tidak_ada".into()), "");
    }
}
