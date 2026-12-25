//! Warna ambient dari cover lagu.
//!
//! Semua platform memakai rumus yang sama supaya hasil Desktop & Android
//! seragam. Tujuannya bukan meniru warna cover apa adanya, tetapi menurunkannya
//! menjadi **tint gelap** yang selalu aman untuk teks putih dan aksen `#FFE600`:
//! saturasi dipatok 30–48 % dan lightness 12–18 % (ambang aman kontras).
//!
//! Cover yang netral (putih, hitam, abu) sengaja dibiarkan hampir tanpa
//! saturasi supaya tidak muncul rona merah/jingga palsu. Piksel terlalu gelap,
//! terlalu putih, atau abu mati diabaikan saat mencari warna dominan; bila
//! seluruh cover netral, dipakai rata-rata biasa.

use std::f32::consts::TAU;

/// Batas bawah saturasi tint ambient (cukup berwarna, tetap gelap).
pub const SAT_MIN: f32 = 0.30;
/// Batas atas saturasi tint ambient (tidak boleh menyilaukan).
pub const SAT_MAX: f32 = 0.48;
/// Batas bawah lightness tint ambient.
pub const LIGHT_MIN: f32 = 0.12;
/// Batas atas lightness tint ambient.
pub const LIGHT_MAX: f32 = 0.18;
/// Saturasi maksimum untuk cover yang praktis netral (putih/hitam/abu).
pub const SAT_NETRAL_MAX: f32 = 0.06;

/// Tint ambient dalam HSL (`h` 0..1, `s` & `l` 0..1) — bebas framework.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tinta {
    pub h: f32,
    pub s: f32,
    pub l: f32,
}

impl Tinta {
    /// Tint netral fallback saat cover belum ada/gagal dimuat.
    pub const NETRAL: Tinta = Tinta {
        h: 0.0,
        s: 0.02,
        l: LIGHT_MIN,
    };

    /// Konversi balik ke RGB 8-bit (dipakai Android/Desktop untuk render).
    pub fn rgb(&self) -> [u8; 3] {
        hsl_ke_rgb(self.h, self.s, self.l)
    }

    /// Luminance relatif (WCAG). Dipakai test untuk menjamin kontras aman.
    pub fn luminance(&self) -> f32 {
        let [r, g, b] = self.rgb();
        let lin = |c: u8| {
            let v = c as f32 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
    }
}

/// RGB → HSL (semua 0..1). Warna abu menghasilkan `s = 0`.
pub fn rgb_ke_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d.abs() < f32::EPSILON {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - rf).abs() < f32::EPSILON {
        ((gf - bf) / d).rem_euclid(6.0)
    } else if (max - gf).abs() < f32::EPSILON {
        (bf - rf) / d + 2.0
    } else {
        (rf - gf) / d + 4.0
    };
    (h / 6.0, s.clamp(0.0, 1.0), l)
}

/// HSL → RGB 8-bit.
pub fn hsl_ke_rgb(h: f32, s: f32, l: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0);
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h * 6.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h * 6.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let k = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    [k(r), k(g), k(b)]
}

/// Ubah sembarang RGB menjadi tint ambient gelap yang aman untuk teks putih.
pub fn tinta_dari_rgb(r: u8, g: u8, b: u8) -> Tinta {
    let (h, s, l) = rgb_ke_hsl(r, g, b);
    let s = if s < 0.12 {
        // Netral: jangan paksakan saturasi minimum, nanti muncul rona palsu.
        (s * 0.5).clamp(0.0, SAT_NETRAL_MAX)
    } else {
        s.clamp(SAT_MIN, SAT_MAX)
    };
    Tinta {
        h,
        s,
        l: l.clamp(LIGHT_MIN, LIGHT_MAX),
    }
}

/// Warna dominan dari deretan piksel RGB.
///
/// Piksel berwarna (saturasi cukup, tidak nyaris putih/hitam) dihitung dengan
/// bobot saturasi; hue dirata-rata secara sirkular agar merah di sekitar 0/360
/// tidak saling meniadakan. Bila tidak ada piksel berwarna, dipakai rata-rata
/// piksel dengan kecerahan wajar; bila itu pun kosong, rata-rata seluruh
/// piksel. `None` hanya jika tidak ada piksel sama sekali.
pub fn rgb_dominan<I: IntoIterator<Item = [u8; 3]>>(piksel: I) -> Option<[u8; 3]> {
    let (mut hr, mut hi) = (0.0f32, 0.0f32);
    let mut berat = 0.0f32;
    let (mut sr, mut sg, mut sb, mut sn) = (0u64, 0u64, 0u64, 0u64);
    let (mut ar, mut ag, mut ab, mut an) = (0u64, 0u64, 0u64, 0u64);

    for [r, g, b] in piksel {
        ar += r as u64;
        ag += g as u64;
        ab += b as u64;
        an += 1;
        let (h, s, l) = rgb_ke_hsl(r, g, b);
        let netral = l < 0.05 || l > 0.92 || s < 0.10;
        if !netral {
            let w = s * (1.0 - (l - 0.5).abs());
            hr += (h * TAU).cos() * w;
            hi += (h * TAU).sin() * w;
            berat += w;
        } else if (0.05..=0.92).contains(&l) {
            sr += r as u64;
            sg += g as u64;
            sb += b as u64;
            sn += 1;
        }
    }

    if berat > 0.0001 {
        // Hanya hue-nya yang penting di sini; saturasi/lightness di-clamp nanti.
        let h = (hi.atan2(hr) / TAU).rem_euclid(1.0);
        return Some(hsl_ke_rgb(h, 0.55, 0.45));
    }
    if let (Some(r), Some(g), Some(b)) =
        (sr.checked_div(sn), sg.checked_div(sn), sb.checked_div(sn))
    {
        return Some([r as u8, g as u8, b as u8]);
    }
    if let (Some(r), Some(g), Some(b)) =
        (ar.checked_div(an), ag.checked_div(an), ab.checked_div(an))
    {
        return Some([r as u8, g as u8, b as u8]);
    }
    None
}

/// Batas decode: cover asli maksimal 4K, alokasi maksimal 64 MB. Mencegah
/// decompression bomb (header PNG/JPEG raksasa) memakan memori proses.
const MAKS_DIMENSI_GAMBAR: u32 = 4096;
const MAKS_ALOKASI_GAMBAR: u64 = 64 * 1024 * 1024;

/// Baca bytes gambar (JPEG/PNG/WebP), downsample ringan 24×24, lalu hasilkan
/// tint ambient. `None` jika gambar tidak bisa didekode.
pub fn tinta_dari_bytes(bytes: &[u8]) -> Option<Tinta> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut batas = image::Limits::default();
    batas.max_image_width = Some(MAKS_DIMENSI_GAMBAR);
    batas.max_image_height = Some(MAKS_DIMENSI_GAMBAR);
    batas.max_alloc = Some(MAKS_ALOKASI_GAMBAR);
    reader.limits(batas);
    let img = reader.decode().ok()?;
    let kecil = img.thumbnail(24, 24).to_rgb8();
    let px = kecil.pixels().map(|p| [p[0], p[1], p[2]]);
    rgb_dominan(px).map(|[r, g, b]| tinta_dari_rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tinta_dari_bytes_menolak_data_korup() {
        assert!(tinta_dari_bytes(b"bukan gambar sama sekali").is_none());
        assert!(tinta_dari_bytes(&[0u8; 64]).is_none());
        assert!(tinta_dari_bytes(&[]).is_none());
    }

    fn aman(t: Tinta) {
        assert!(
            (LIGHT_MIN..=LIGHT_MAX).contains(&t.l),
            "lightness {} di luar batas aman",
            t.l
        );
        assert!(
            t.s <= SAT_MAX + f32::EPSILON,
            "saturasi {} terlalu tinggi",
            t.s
        );
        assert!(
            t.luminance() < 0.06,
            "luminance {} terlalu terang untuk teks putih",
            t.luminance()
        );
    }

    #[test]
    fn cover_putih_polos_jadi_tint_netral_gelap() {
        let t = tinta_dari_rgb(255, 255, 255);
        aman(t);
        assert!(t.s <= SAT_NETRAL_MAX + f32::EPSILON, "saturasi {}", t.s);
    }

    #[test]
    fn cover_hitam_polos_jadi_tint_netral_gelap() {
        let t = tinta_dari_rgb(0, 0, 0);
        aman(t);
        assert!(t.s <= SAT_NETRAL_MAX + f32::EPSILON, "saturasi {}", t.s);
    }

    #[test]
    fn cover_kuning_neon_tetap_gelap_dan_berwarna() {
        let t = tinta_dari_rgb(255, 230, 0);
        aman(t);
        assert!(
            (SAT_MIN..=SAT_MAX).contains(&t.s),
            "saturasi {} harus dalam rentang ambient",
            t.s
        );
        assert!((0.10..=0.20).contains(&t.h), "hue kuning {},", t.h);
    }

    #[test]
    fn cover_merah_menyala_di_clamp() {
        let t = tinta_dari_rgb(230, 20, 20);
        aman(t);
        assert!(t.l <= LIGHT_MAX + f32::EPSILON);
    }

    #[test]
    fn cover_hijau_dan_biru_normal_aman() {
        for (r, g, b) in [(40, 120, 60), (30, 60, 160)] {
            let t = tinta_dari_rgb(r, g, b);
            aman(t);
            assert!(t.s >= SAT_MIN - f32::EPSILON);
        }
    }

    #[test]
    fn dominan_mengabaikan_piksel_putih_dan_hitam() {
        let px = [
            [255, 255, 255],
            [0, 0, 0],
            [200, 40, 40],
            [190, 50, 50],
            [10, 10, 10],
        ];
        let [r, g, b] = rgb_dominan(px).expect("ada piksel");
        assert!(r > g && r > b, "harus condong merah: {r},{g},{b}");
    }

    #[test]
    fn dominan_pada_cover_netral_pakai_rata_rata() {
        let px = [[255, 255, 255], [200, 200, 200], [30, 30, 30]];
        let [r, g, b] = rgb_dominan(px).expect("ada piksel");
        // Putih murni diabaikan; rata-rata 200 dan 30.
        assert_eq!((r, g, b), (115, 115, 115));
    }

    #[test]
    fn rgb_hsl_bolak_balik_stabil() {
        let (h, s, l) = rgb_ke_hsl(120, 60, 30);
        let [r, g, b] = hsl_ke_rgb(h, s, l);
        assert!((r as i32 - 120).abs() <= 1);
        assert!((g as i32 - 60).abs() <= 2);
        assert!((b as i32 - 30).abs() <= 2);
    }

    #[test]
    fn dominan_tanpa_piksel_mengembalikan_none() {
        assert_eq!(rgb_dominan(std::iter::empty::<[u8; 3]>()), None);
    }

    #[test]
    fn dominan_semua_piksel_ekstrem_tetap_rata_rata() {
        assert_eq!(
            rgb_dominan([[255, 255, 255], [0, 0, 0]]),
            Some([127, 127, 127])
        );
    }
}
