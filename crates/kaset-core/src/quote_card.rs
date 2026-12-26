//! Domain & renderer PNG untuk Stiker Kutipan Lirik C-60 (1080px, tajam).
//!
//! Menggunakan `image` + `ab_glyph` yang sudah ada di workspace. Font utama
//! (`Barlow Condensed`, `IBM Plex Sans`, `IBM Plex Mono`) di-embed langsung;
//! glyph CJK (Kanji/Hanzi/Hangul) mencari fallback font sistem OS sekali per
//! proses (`OnceLock`). Bila sistem tidak memiliki font CJK yang memuat glyph
//! tersebut dan tersedia `subtext` (romanisasi), PNG menampilkan romanisasi
//! agar tidak muncul kotak kosong (`□□□`).

use std::io::Cursor;
use std::sync::OnceLock;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::{ImageFormat, Rgba, RgbaImage};

use crate::error::{AppError, AppResult};

pub const QUOTE_WIDTH: u32 = 1080;
pub const MIN_QUOTE_HEIGHT: u32 = 720;
pub const MAX_QUOTE_LINES: usize = 3;

const FONT_DISPLAY_BYTES: &[u8] =
    include_bytes!("../../kaset-desktop/assets/fonts/BarlowCondensed-Bold.ttf");
const FONT_BODY_BYTES: &[u8] =
    include_bytes!("../../kaset-desktop/assets/fonts/IBMPlexSans-Variable.ttf");
const FONT_MONO_BYTES: &[u8] =
    include_bytes!("../../kaset-desktop/assets/fonts/IBMPlexMono-Medium.ttf");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteTheme {
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteLine {
    pub text: String,
    pub subtext: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteCardSpec {
    pub title: String,
    pub artist: String,
    pub lines: Vec<QuoteLine>,
    pub timecode_ms: Option<i64>,
    pub theme: QuoteTheme,
}

/// Benar bila baris kosong atau hanya berisi simbol/tanda baca (mis. `"♪"`, `"♫"`, `"..."`).
pub fn is_instrumental_or_empty(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.is_empty() || !trimmed.chars().any(|c| c.is_alphanumeric())
}

/// Pilih indeks baris default saat modal kutipan dibuka: lewati baris simbol
/// instrumental/kosong dan ambil baris teks terdekat (`+d` lalu `-d`).
pub fn pick_default_quote_index<S: AsRef<str>>(lines: &[S], preferred: usize) -> usize {
    if lines.is_empty() {
        return 0;
    }
    let start = preferred.min(lines.len() - 1);
    if !is_instrumental_or_empty(lines[start].as_ref()) {
        return start;
    }
    for d in 1..lines.len() {
        if let Some(after) = start.checked_add(d) {
            if after < lines.len() && !is_instrumental_or_empty(lines[after].as_ref()) {
                return after;
            }
        }
        if let Some(before) = start.checked_sub(d) {
            if !is_instrumental_or_empty(lines[before].as_ref()) {
                return before;
            }
        }
    }
    start
}

/// Tambah/hapus indeks baris dalam daftar kutipan (`1..=max_lines`, terurut naik).
///
/// Mengembalikan `Ok(true)` jika ditambahkan, `Ok(false)` jika dihapus, atau
/// `Err(...)` jika sudah mencapai batas `max_lines` atau tersisa 1 baris terakhir.
pub fn toggle_quote_selection(
    selected: &mut Vec<usize>,
    idx: usize,
    max_lines: usize,
) -> Result<bool, &'static str> {
    let limit = max_lines.max(1);
    if let Some(pos) = selected.iter().position(|&x| x == idx) {
        if selected.len() <= 1 {
            return Err("Minimal 1 baris harus dipilih");
        }
        selected.remove(pos);
        Ok(false)
    } else if selected.len() >= limit {
        Err("Maksimal 3 baris untuk satu stiker C-60")
    } else {
        selected.push(idx);
        selected.sort_unstable();
        Ok(true)
    }
}

/// Label timecode footer: `"TC // MM:SS"` atau `"TC // UNSYNCED"`.
pub fn format_timecode_label(time_ms: Option<i64>) -> String {
    match time_ms {
        Some(ms) if ms >= 0 => {
            let s = ms / 1000;
            format!("TC // {:02}:{:02}", s / 60, s % 60)
        }
        _ => "TC // UNSYNCED".to_string(),
    }
}

/// Teks terformat untuk disalin ke clipboard:
/// `baris...\n(Judul · Artis // Kaset)`.
pub fn format_quote_clipboard(spec: &QuoteCardSpec) -> String {
    let mut out: Vec<String> = spec
        .lines
        .iter()
        .map(|l| l.text.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let title = spec.title.trim();
    let artist = spec.artist.trim();
    let meta = match (title.is_empty(), artist.is_empty()) {
        (false, false) => format!("({title} · {artist} // Kaset)"),
        (false, true) => format!("({title} // Kaset)"),
        (true, false) => format!("({artist} // Kaset)"),
        (true, true) => "(Kaset)".to_string(),
    };
    out.push(meta);
    out.join("\n")
}

/// Nama berkas PNG aman dari judul lagu: `kaset-kutipan-<slug>.png`.
pub fn safe_filename_slug(title: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 40 {
            break;
        }
    }
    let clean = slug.trim_matches('-');
    if clean.is_empty() {
        "kaset-kutipan-lirik.png".to_string()
    } else {
        format!("kaset-kutipan-{clean}.png")
    }
}

static FALLBACK_FONT_BYTES: OnceLock<Vec<Vec<u8>>> = OnceLock::new();

fn fallback_font_bytes() -> &'static [Vec<u8>] {
    FALLBACK_FONT_BYTES.get_or_init(|| {
        #[cfg(target_os = "windows")]
        let candidates = [
            r"C:\Windows\Fonts\YuGothM.ttc",
            r"C:\Windows\Fonts\meiryo.ttc",
            r"C:\Windows\Fonts\malgun.ttf",
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\seguisym.ttf",
        ];
        #[cfg(target_os = "macos")]
        let candidates = [
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        ];
        #[cfg(target_os = "android")]
        let candidates = [
            "/system/fonts/NotoSansCJK-Regular.ttc",
            "/system/fonts/NotoSansCJKjp-Regular.otf",
            "/system/fonts/NotoSansKR-Regular.otf",
            "/system/fonts/NotoSansSC-Regular.otf",
            "/system/fonts/DroidSansFallbackFull.ttf",
            "/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf",
        ];
        #[cfg(all(
            not(target_os = "windows"),
            not(target_os = "macos"),
            not(target_os = "android")
        ))]
        let candidates = [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        ];
        let mut out = Vec::new();
        for p in candidates {
            if let Ok(bytes) = std::fs::read(p) {
                out.push(bytes);
            }
        }
        out
    })
}

pub(crate) fn load_fallback_fonts() -> Vec<FontRef<'static>> {
    fallback_font_bytes()
        .iter()
        .filter_map(|b| {
            FontRef::try_from_slice_and_index(b, 0)
                .or_else(|_| FontRef::try_from_slice(b))
                .ok()
        })
        .collect()
}

/// Cek apakah semua karakter cetak non-ASCII memiliki glyph di font utama atau fallback.
fn has_missing_cjk_glyph(text: &str, primary: &FontRef<'_>, fallbacks: &[FontRef<'_>]) -> bool {
    for ch in text.chars() {
        if ch.is_ascii() || ch.is_whitespace() || ch.is_control() {
            continue;
        }
        if is_cjk(ch) {
            let found =
                primary.glyph_id(ch).0 != 0 || fallbacks.iter().any(|fb| fb.glyph_id(ch).0 != 0);
            if !found {
                return true;
            }
        }
    }
    false
}

fn is_cjk(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x3040..=0x30FF // Hiragana & Katakana
        | 0x3400..=0x4DBF // CJK Ext A
        | 0x4E00..=0x9FFF // CJK Unified
        | 0xAC00..=0xD7AF // Hangul
        | 0xFF00..=0xFFEF // Fullwidth
    )
}

struct Palette {
    outer: Rgba<u8>,
    card: Rgba<u8>,
    band: Rgba<u8>,
    band_ink: Rgba<u8>,
    ink: Rgba<u8>,
    sub: Rgba<u8>,
    muted: Rgba<u8>,
    line: Rgba<u8>,
    bracket: Rgba<u8>,
    accent: Rgba<u8>,
}

fn palette(theme: QuoteTheme) -> Palette {
    match theme {
        QuoteTheme::Dark => Palette {
            outer: Rgba([0x0C, 0x0D, 0x10, 0xFF]),
            card: Rgba([0x14, 0x16, 0x1B, 0xFF]),
            band: Rgba([0xFF, 0xE6, 0x00, 0xFF]),
            band_ink: Rgba([0x0C, 0x0D, 0x10, 0xFF]),
            ink: Rgba([0xF4, 0xF5, 0xF8, 0xFF]),
            sub: Rgba([0xFF, 0xE6, 0x00, 0xFF]),
            muted: Rgba([0xB8, 0xBE, 0xC8, 0xFF]),
            line: Rgba([0x2C, 0x31, 0x3C, 0xFF]),
            bracket: Rgba([0xF4, 0xF5, 0xF8, 0xFF]),
            accent: Rgba([0xFF, 0xE6, 0x00, 0xFF]),
        },
        QuoteTheme::Light => Palette {
            outer: Rgba([0xE8, 0xE6, 0xDD, 0xFF]),
            card: Rgba([0xF3, 0xF2, 0xEC, 0xFF]),
            band: Rgba([0xFF, 0xE6, 0x00, 0xFF]),
            band_ink: Rgba([0x12, 0x14, 0x17, 0xFF]),
            ink: Rgba([0x12, 0x14, 0x17, 0xFF]),
            sub: Rgba([0x6B, 0x53, 0x00, 0xFF]),
            muted: Rgba([0x52, 0x57, 0x61, 0xFF]),
            line: Rgba([0xCF, 0xCB, 0xC0, 0xFF]),
            bracket: Rgba([0x12, 0x14, 0x17, 0xFF]),
            accent: Rgba([0x6B, 0x53, 0x00, 0xFF]),
        },
    }
}

/// Render kartu Stiker Kutipan Lirik C-60 ke PNG lebar `1080px`.
pub fn render_quote_card_png(spec: &QuoteCardSpec) -> AppResult<Vec<u8>> {
    let font_display = FontRef::try_from_slice(FONT_DISPLAY_BYTES)
        .map_err(|e| AppError::invalid(format!("gagal memuat font display: {e}")))?;
    let font_body = FontRef::try_from_slice(FONT_BODY_BYTES)
        .map_err(|e| AppError::invalid(format!("gagal memuat font body: {e}")))?;
    let font_mono = FontRef::try_from_slice(FONT_MONO_BYTES)
        .map_err(|e| AppError::invalid(format!("gagal memuat font mono: {e}")))?;
    let fallbacks = load_fallback_fonts();
    let pal = palette(spec.theme);

    let pad = 48i32;
    let inner_pad = 44i32;
    let content_w = (QUOTE_WIDTH as i32 - pad * 2 - inner_pad * 2) as f32;
    let main_px = 46.0f32;
    let main_lh = 64i32;
    let sub_px = 27.0f32;
    let sub_lh = 38i32;

    // Siapkan baris terbungkus dengan fallback romanisasi bila glyph CJK absen.
    struct RenderedBlock {
        primary: Vec<String>,
        sub: Vec<String>,
    }
    let mut blocks: Vec<RenderedBlock> = Vec::new();
    for line in spec.lines.iter().take(MAX_QUOTE_LINES) {
        let missing = has_missing_cjk_glyph(&line.text, &font_body, &fallbacks);
        let (pri_src, sub_src) = match (missing, line.subtext.as_deref()) {
            (true, Some(sub)) if !sub.trim().is_empty() => (sub.trim(), None),
            _ => (
                line.text.trim(),
                line.subtext
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
            ),
        };
        if pri_src.is_empty() {
            continue;
        }
        let primary = wrap_text(pri_src, &font_body, &fallbacks, main_px, content_w);
        let sub = match sub_src {
            Some(s) if !has_missing_cjk_glyph(s, &font_body, &fallbacks) => {
                wrap_text(s, &font_body, &fallbacks, sub_px, content_w)
            }
            _ => Vec::new(),
        };
        blocks.push(RenderedBlock { primary, sub });
    }
    if blocks.is_empty() {
        blocks.push(RenderedBlock {
            primary: vec!["(Kutipan kosong)".to_string()],
            sub: Vec::new(),
        });
    }

    let band_h = 68i32;
    let footer_h = 104i32;
    let mut body_h = 0i32;
    for (idx, b) in blocks.iter().enumerate() {
        body_h += b.primary.len() as i32 * main_lh;
        if !b.sub.is_empty() {
            body_h += 10 + b.sub.len() as i32 * sub_lh;
        }
        if idx + 1 < blocks.len() {
            body_h += 34;
        }
    }
    let card_h = (band_h + 72 + body_h + 72 + footer_h).max(MIN_QUOTE_HEIGHT as i32 - pad * 2);
    let total_h = (card_h + pad * 2) as u32;

    let mut img = RgbaImage::from_pixel(QUOTE_WIDTH, total_h, pal.outer);

    let cx0 = pad;
    let cy0 = pad;
    let cw = QUOTE_WIDTH as i32 - pad * 2;
    let ch = card_h;

    // Permukaan kartu + border tajam 3px + 4 corner brackets.
    fill_rect(&mut img, cx0, cy0, cw, ch, pal.card);
    stroke_rect_thick(&mut img, cx0, cy0, cw, ch, 3, pal.accent);
    draw_corner_brackets(
        &mut img,
        cx0 - 10,
        cy0 - 10,
        cw + 20,
        ch + 20,
        26,
        4,
        pal.bracket,
    );

    // Pita kuning C-60 di atas.
    fill_rect(&mut img, cx0, cy0, cw, band_h, pal.band);
    let right_tag = "KASET // SIDE-A";
    let right_w = measure_text(&font_mono, &fallbacks, 22.0, right_tag);
    let title_max_w = cw as f32 - inner_pad as f32 * 2.0 - right_w - 28.0;
    let title_upper = if spec.title.trim().is_empty() {
        "UNTITLED".to_string()
    } else {
        spec.title.trim().to_uppercase()
    };
    let title_fit = truncate_text(&font_display, &fallbacks, 30.0, &title_upper, title_max_w);
    draw_text(
        &mut img,
        &font_display,
        &fallbacks,
        30.0,
        cx0 + inner_pad,
        cy0 + 20,
        &title_fit,
        pal.band_ink,
    );
    draw_text(
        &mut img,
        &font_mono,
        &fallbacks,
        22.0,
        cx0 + cw - inner_pad - right_w as i32,
        cy0 + 23,
        right_tag,
        pal.band_ink,
    );

    // Blok lirik 1..=3 baris di tengah vertikal.
    let usable_h = ch - band_h - footer_h;
    let mut y = cy0 + band_h + ((usable_h - body_h) / 2).max(40);
    let tx = cx0 + inner_pad;
    for (idx, b) in blocks.iter().enumerate() {
        for line in &b.primary {
            draw_text(
                &mut img, &font_body, &fallbacks, main_px, tx, y, line, pal.ink,
            );
            y += main_lh;
        }
        if !b.sub.is_empty() {
            y += 6;
            for line in &b.sub {
                draw_text(
                    &mut img, &font_body, &fallbacks, sub_px, tx, y, line, pal.sub,
                );
                y += sub_lh;
            }
            y += 4;
        }
        if idx + 1 < blocks.len() {
            y += 34;
        }
    }

    // Footer monospace: <ARTIS> kiri + barcode + TC // MM:SS kanan.
    let fy = cy0 + ch - footer_h;
    fill_rect(&mut img, tx, fy, cw - inner_pad * 2, 2, pal.line);

    let tc_label = format_timecode_label(spec.timecode_ms);
    let tc_w = measure_text(&font_mono, &fallbacks, 22.0, &tc_label);
    let artist_max_w = cw as f32 - inner_pad as f32 * 2.0 - tc_w - 140.0;
    let artist_upper = if spec.artist.trim().is_empty() {
        "KASET OPERATOR".to_string()
    } else {
        spec.artist.trim().to_uppercase()
    };
    let artist_fit = truncate_text(&font_mono, &fallbacks, 22.0, &artist_upper, artist_max_w);
    draw_text(
        &mut img,
        &font_mono,
        &fallbacks,
        22.0,
        tx,
        fy + 38,
        &artist_fit,
        pal.muted,
    );

    // Barcode dekoratif tipis di kiri timecode.
    let bars = [4, 2, 5, 2, 3, 5, 2, 4, 2, 6];
    let mut bx = cx0 + cw - inner_pad - tc_w as i32 - 86;
    for (i, bw) in bars.iter().enumerate() {
        let color = if i % 4 == 0 { pal.accent } else { pal.muted };
        fill_rect(&mut img, bx, fy + 36, *bw, 28, color);
        bx += *bw + 3;
    }

    draw_text(
        &mut img,
        &font_mono,
        &fallbacks,
        22.0,
        cx0 + cw - inner_pad - tc_w as i32,
        fy + 38,
        &tc_label,
        pal.ink,
    );

    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| AppError::invalid(format!("gagal encode PNG kutipan: {e}")))?;
    Ok(out)
}

fn fill_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, color: Rgba<u8>) {
    let iw = img.width() as i32;
    let ih = img.height() as i32;
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(iw);
    let y1 = (y + h).min(ih);
    for py in y0..y1 {
        for px in x0..x1 {
            img.put_pixel(px as u32, py as u32, color);
        }
    }
}

fn stroke_rect_thick(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, t: i32, color: Rgba<u8>) {
    fill_rect(img, x, y, w, t, color);
    fill_rect(img, x, y + h - t, w, t, color);
    fill_rect(img, x, y, t, h, color);
    fill_rect(img, x + w - t, y, t, h, color);
}

#[allow(clippy::too_many_arguments)]
fn draw_corner_brackets(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    len: i32,
    t: i32,
    color: Rgba<u8>,
) {
    // Top-left
    fill_rect(img, x, y, len, t, color);
    fill_rect(img, x, y, t, len, color);
    // Top-right
    fill_rect(img, x + w - len, y, len, t, color);
    fill_rect(img, x + w - t, y, t, len, color);
    // Bottom-left
    fill_rect(img, x, y + h - t, len, t, color);
    fill_rect(img, x, y + h - len, t, len, color);
    // Bottom-right
    fill_rect(img, x + w - len, y + h - t, len, t, color);
    fill_rect(img, x + w - t, y + h - len, t, len, color);
}

/// Pilih font pertama yang punya glyph untuk `ch`. Mengembalikan `None` bila
/// tak satu pun font punya glyph tersebut; `measure_text` dan `draw_text`
/// **melewati** karakter itu (maju dengan lebar netral tetap, tanpa menggambar
/// apa pun), jadi tidak pernah muncul kotak kosong atau glyph `.notdef`.
/// Emoji digambar monokrom bila font fallback outline (mis. Segoe UI Symbol)
/// menyediakan glyph-nya; font emoji bitmap berwarna (Segoe UI Emoji) tidak
/// punya outline yang bisa diraster `ab_glyph`, sehingga glyph-nya dilewati.
fn pick_font<'a>(
    ch: char,
    primary: &'a FontRef<'a>,
    fallbacks: &'a [FontRef<'a>],
) -> Option<&'a FontRef<'a>> {
    if primary.glyph_id(ch).0 != 0 {
        return Some(primary);
    }
    fallbacks.iter().find(|fb| fb.glyph_id(ch).0 != 0)
}

pub(crate) fn measure_text(
    primary: &FontRef<'_>,
    fallbacks: &[FontRef<'_>],
    px_size: f32,
    text: &str,
) -> f32 {
    let scale = PxScale::from(px_size);
    let mut w = 0.0f32;
    for ch in text.chars() {
        if let Some(f) = pick_font(ch, primary, fallbacks) {
            let scaled = f.as_scaled(scale);
            w += scaled.h_advance(f.glyph_id(ch));
        } else {
            w += px_size * 0.5;
        }
    }
    w
}

fn truncate_text(
    primary: &FontRef<'_>,
    fallbacks: &[FontRef<'_>],
    px_size: f32,
    text: &str,
    max_w: f32,
) -> String {
    if measure_text(primary, fallbacks, px_size, text) <= max_w {
        return text.to_string();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut next = out.clone();
        next.push(ch);
        next.push('…');
        if measure_text(primary, fallbacks, px_size, &next) > max_w {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn wrap_text(
    text: &str,
    primary: &FontRef<'_>,
    fallbacks: &[FontRef<'_>],
    px_size: f32,
    max_w: f32,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let candidate = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if measure_text(primary, fallbacks, px_size, &candidate) <= max_w {
            cur = candidate;
            continue;
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        // Potong kata sangat panjang / string CJK tanpa spasi per karakter.
        if measure_text(primary, fallbacks, px_size, word) > max_w {
            let mut chunk = String::new();
            for ch in word.chars() {
                let mut next = chunk.clone();
                next.push(ch);
                if measure_text(primary, fallbacks, px_size, &next) > max_w && !chunk.is_empty() {
                    lines.push(chunk);
                    chunk = ch.to_string();
                } else {
                    chunk.push(ch);
                }
            }
            cur = chunk;
        } else {
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Gambar `text` di `(x, y)`. Karakter kontrol dilewati; karakter yang tidak
/// punya glyph di font primer maupun fallback dilewati dengan maju `px * 0.45`
/// (tanpa kotak/placeholder). `measure_text` memakai lebar netral `px * 0.5`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_text(
    img: &mut RgbaImage,
    primary: &FontRef<'_>,
    fallbacks: &[FontRef<'_>],
    px_size: f32,
    x: i32,
    y: i32,
    text: &str,
    color: Rgba<u8>,
) {
    let scale = PxScale::from(px_size);
    let baseline = y as f32 + primary.as_scaled(scale).ascent();
    let mut pen_x = x as f32;
    let iw = img.width() as i32;
    let ih = img.height() as i32;

    for ch in text.chars() {
        if ch.is_control() {
            continue;
        }
        let Some(f) = pick_font(ch, primary, fallbacks) else {
            pen_x += px_size * 0.45;
            continue;
        };
        let scaled = f.as_scaled(scale);
        let gid = f.glyph_id(ch);
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(pen_x, baseline));
        if let Some(outlined) = f.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                let px_i = bounds.min.x as i32 + gx as i32;
                let py_i = bounds.min.y as i32 + gy as i32;
                if px_i < 0 || py_i < 0 || px_i >= iw || py_i >= ih {
                    return;
                }
                let alpha = cov.clamp(0.0, 1.0);
                if alpha <= 0.01 {
                    return;
                }
                let dst = *img.get_pixel(px_i as u32, py_i as u32);
                let out = blend(dst, color, alpha);
                img.put_pixel(px_i as u32, py_i as u32, out);
            });
        }
        pen_x += scaled.h_advance(gid);
    }
}

fn blend(dst: Rgba<u8>, src: Rgba<u8>, alpha: f32) -> Rgba<u8> {
    let inv = 1.0 - alpha;
    Rgba([
        (src[0] as f32 * alpha + dst[0] as f32 * inv).round() as u8,
        (src[1] as f32 * alpha + dst[1] as f32 * inv).round() as u8,
        (src[2] as f32 * alpha + dst[2] as f32 * inv).round() as u8,
        255,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_pilihan_baris_1_sd_3() {
        let mut sel = vec![2];
        assert_eq!(
            toggle_quote_selection(&mut sel, 0, MAX_QUOTE_LINES),
            Ok(true)
        );
        assert_eq!(sel, vec![0, 2]);
        assert_eq!(
            toggle_quote_selection(&mut sel, 4, MAX_QUOTE_LINES),
            Ok(true)
        );
        assert_eq!(sel, vec![0, 2, 4]);
        // Baris ke-4 ditolak
        assert!(toggle_quote_selection(&mut sel, 5, MAX_QUOTE_LINES).is_err());
        assert_eq!(
            toggle_quote_selection(&mut sel, 2, MAX_QUOTE_LINES),
            Ok(false)
        );
        assert_eq!(sel, vec![0, 4]);
        assert_eq!(
            toggle_quote_selection(&mut sel, 0, MAX_QUOTE_LINES),
            Ok(false)
        );
        // Minimal 1 baris tersisa
        assert!(toggle_quote_selection(&mut sel, 4, MAX_QUOTE_LINES).is_err());
        assert_eq!(sel, vec![4]);
    }

    #[test]
    fn format_timecode_dan_clipboard_dan_slug() {
        assert_eq!(format_timecode_label(Some(74_500)), "TC // 01:14");
        assert_eq!(format_timecode_label(None), "TC // UNSYNCED");
        assert_eq!(format_timecode_label(Some(-1)), "TC // UNSYNCED");

        let spec = QuoteCardSpec {
            title: "Malam di Stasiun".into(),
            artist: "Arsip Pita".into(),
            lines: vec![
                QuoteLine {
                    text: "Baris pertama".into(),
                    subtext: None,
                },
                QuoteLine {
                    text: "Baris kedua".into(),
                    subtext: None,
                },
            ],
            timecode_ms: Some(12_000),
            theme: QuoteTheme::Dark,
        };
        assert_eq!(
            format_quote_clipboard(&spec),
            "Baris pertama\nBaris kedua\n(Malam di Stasiun · Arsip Pita // Kaset)"
        );
        assert_eq!(
            safe_filename_slug("Malam: Di Stasiun #04!"),
            "kaset-kutipan-malam-di-stasiun-04.png"
        );
        assert_eq!(safe_filename_slug("!!!"), "kaset-kutipan-lirik.png");
    }

    #[test]
    fn render_png_valid_dark_light_cjk_emoji_teks_panjang() {
        let cases = [
            QuoteCardSpec {
                title: "Hoshimachi Signal".into(),
                artist: "Unit Satelit 09".into(),
                lines: vec![
                    QuoteLine {
                        text: "午前二時のホームで点滅する黄色い灯".into(),
                        subtext: Some("Gozen niji no hoomu de tenmetsu suru kiiroi hi".into()),
                    },
                    QuoteLine {
                        text: "Baris sangat panjang tanpa batas yang menguji word wrap kartu kutipan C-60 agar tetap rapi dan tidak pernah panic 🎵".into(),
                        subtext: Some("Terjemahan ringkas baris kedua".into()),
                    },
                ],
                timecode_ms: Some(45_000),
                theme: QuoteTheme::Dark,
            },
            QuoteCardSpec {
                title: "Static Tape 04".into(),
                artist: "Field Recorder".into(),
                lines: vec![QuoteLine {
                    text: "No timestamp metadata embedded in this plain archive.".into(),
                    subtext: None,
                }],
                timecode_ms: None,
                theme: QuoteTheme::Light,
            },
        ];

        for spec in &cases {
            let bytes = render_quote_card_png(spec).expect("render PNG harus berhasil");
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            let decoded = image::load_from_memory(&bytes).expect("decode PNG");
            assert_eq!(decoded.width(), QUOTE_WIDTH);
            assert!(decoded.height() >= MIN_QUOTE_HEIGHT);
        }
    }

    #[test]
    fn pilih_default_kutipan_lewati_instrumental_dan_kosong() {
        assert!(is_instrumental_or_empty(""));
        assert!(is_instrumental_or_empty("   "));
        assert!(is_instrumental_or_empty("♪"));
        assert!(is_instrumental_or_empty("♫ ♪ ..."));
        assert!(!is_instrumental_or_empty("Hello world"));
        assert!(!is_instrumental_or_empty("夜に駆ける"));
        assert!(!is_instrumental_or_empty("안녕하세요"));

        let lines = ["♪", "First lyric", "♫", "", "Second lyric", "♪"];
        assert_eq!(pick_default_quote_index(&lines, 0), 1);
        assert_eq!(pick_default_quote_index(&lines, 1), 1);
        assert_eq!(pick_default_quote_index(&lines, 2), 1);
        assert_eq!(pick_default_quote_index(&lines, 3), 4);
        assert_eq!(pick_default_quote_index(&lines, 5), 4);

        let all_inst = ["♪", "♫", "   "];
        assert_eq!(pick_default_quote_index(&all_inst, 1), 1);
        assert_eq!(pick_default_quote_index(&[] as &[&str], 0), 0);
    }
}
