//! Komponen UI Seasonal Events, Daily Quest, TapeStamp (Collectible),
//! AvatarWithBorder, dan halaman Profil untuk Kaset Desktop (GPUI).
//!
//! Mengikuti arah visual Tactical / Industrial Kaset (`theme.rs`) serta skema
//! data `kaset_core::seasonal_event`.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{div, px, rgb, rgba, Context, Div, Hsla, IntoElement, SharedString};
use kaset_core::seasonal_event::{
    ActiveSeasonalEvent, MAX_FEATURED_COLLECTIBLES, MILESTONE_BORDER_POINTS,
    MILESTONE_COLLECTIBLE_POINTS,
};

use crate::model::ActiveView;
use crate::{border_draw, border_spec, theme, ui, Root};

/// Katalog 6 event utama untuk pratinjau border & collectible di halaman Profil.
const CATALOG_REWARDS: &[(&str, &str, &str)] = &[
    ("winter", "2026", "18 Des – 31 Des"),
    ("spring", "2026", "20 Mar – 2 Apr"),
    ("summer", "2026", "21 Jun – 4 Jul"),
    ("fall", "2026", "18 Okt – 31 Okt"),
    ("ramadhan", "2026", "14 Hari · Indo"),
    ("lebaran", "2026", "14 Hari · Indo"),
];

/// Warna aksen per jenis event (sesuai `SeasonalEventKind::accent_hex`).
pub fn event_accent_hsla(kind_slug: &str) -> Hsla {
    match kind_slug {
        "winter" => rgb(0x7DD3FC).into(),
        "spring" => rgb(0x86EFAC).into(),
        "summer" => rgb(0xF59E0B).into(),
        "fall" => rgb(0xEA580C).into(),
        "ramadhan" => rgb(0x10B981).into(),
        "lebaran" => rgb(0xEAB308).into(),
        "dev" | "dev_voyager" | "dev_plate" => rgb(0x7C82D6).into(),
        "dev_kaori" => rgb(0xF0A94F).into(),
        _ => theme::accent(),
    }
}

/// Urai ID seperti `"border_ramadhan_2026"` atau `"collectible_winter_2026"` -> `("ramadhan", "2026")`.
pub fn parse_reward_id(id: &str) -> (&str, &str) {
    let trimmed = id
        .strip_prefix("border_")
        .or_else(|| id.strip_prefix("collectible_"))
        .unwrap_or(id);
    // Hadiah Dev tidak bertahun (`dev_voyager`, `dev_kaori`, `dev_plate`): jenisnya
    // utuh, jangan dipotong di `_` terakhir (dulu Kaori terbaca sebagai `dev`).
    if trimmed.starts_with("dev_") {
        return (trimmed, "");
    }
    match trimmed.rsplit_once('_') {
        Some((kind, year)) => (kind, year),
        None => (trimmed, ""),
    }
}

fn short_year(year: &str) -> String {
    if year.len() == 4 {
        format!("'{}", &year[2..])
    } else {
        year.to_string()
    }
}

fn format_quest_counter(id: &str, current: i64, target: i64) -> String {
    if id == "listen_15m" {
        format!("{} / {}m", current / 60_000, target / 60_000)
    } else {
        format!("{current} / {target}")
    }
}

/// Jam & mode animasi border. `t` = detik (berputar tiap 120 dtk), `on == false`
/// melukis pose diam (animasi dimatikan / Reduced Motion / tick tidak jalan).
#[derive(Clone, Copy, Debug, Default)]
pub struct BorderAnim {
    pub t: f32,
    pub on: bool,
}

impl BorderAnim {
    /// Pose diam, dipakai untuk kartu pratinjau di grid (hanya hero yang bergerak).
    pub const DIAM: Self = Self { t: 0.0, on: false };
}

/// Jam animasi border untuk layar yang sedang tampil. Bergerak hanya selama
/// tick animasi hidup (lagu diputar atau halaman Profil terbuka) dan pengguna
/// tidak mematikan animasi (setelan Kaset + preferensi OS).
pub fn border_anim(root: &Root) -> BorderAnim {
    BorderAnim {
        t: root.border_clock,
        on: root.animations_enabled && (root.anim_loop_alive || root.view == ActiveView::Profile),
    }
}

/// Avatar profil: foto (atau inisial) di dalam cakram, dikelilingi border
/// bergerak persis rancangan Android (`border_spec.rs` = `BorderSpec.kt`).
///
/// `size_px` = kotak total (cakram = 2/3-nya); dekorasi border meluap ±8% di
/// luar kotak tanpa mengubah tata letak. `locked` = abu-abu + gembok (pratinjau
/// border yang belum terbuka).
pub fn avatar_with_border(
    initials: &str,
    photo: Option<PathBuf>,
    equipped_border: Option<&str>,
    size_px: f32,
    anim: BorderAnim,
    locked: bool,
) -> Div {
    let disc = size_px * 2.0 / 3.0;
    let spec = equipped_border
        .filter(|s| !s.is_empty())
        .and_then(|id| border_spec::spec_for(parse_reward_id(id).0));
    let margin = size_px * border_draw::MARGIN / 120.0;
    let sisi = size_px * border_draw::SISI_KANVAS / 120.0;

    let isi = match photo {
        Some(path) => gpui::img(path)
            .w_full()
            .h_full()
            .rounded_full()
            .object_fit(gpui::ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .font_family(theme::font_mono())
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(theme::ink())
            .text_size(px((disc * 0.38).max(11.0)))
            .child(initials.to_string())
            .into_any_element(),
    };

    let cakram = div()
        .w(px(disc))
        .h(px(disc))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(0x1A1E25))
        .border_1()
        .border_color(rgb(0x2B313A))
        .flex()
        .items_center()
        .justify_center()
        .child(isi);

    div()
        .relative()
        .w(px(size_px))
        .h(px(size_px))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(cakram)
        .when_some(spec, |el, s| {
            el.child(
                div()
                    .absolute()
                    .top(px(-margin))
                    .left(px(-margin))
                    .w(px(sisi))
                    .h(px(sisi))
                    .child(border_draw::border_canvas(s, anim.t, anim.on, locked)),
            )
        })
}

/// Collectible badge / TapeStamp bertahun (mis. `WINTER '26`, `RAMADHAN '26`).
pub fn tape_stamp(collectible_id: &str, unlocked: bool) -> impl IntoElement {
    let (kind, year) = parse_reward_id(collectible_id);
    let accent = event_accent_hsla(kind);
    let label = if year.is_empty() {
        kind.replace('_', " ").to_ascii_uppercase()
    } else {
        format!("{} {}", kind.to_ascii_uppercase(), short_year(year))
    };

    div()
        .px(px(9.0))
        .py(px(4.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(if unlocked { accent } else { theme::line() })
        .bg(theme::panel_2())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(if unlocked {
            accent
        } else {
            theme::dim()
        }))
        .child(
            div()
                .text_xs()
                .font_family(theme::font_mono())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(if unlocked { theme::ink() } else { theme::dim() })
                .child(label),
        )
}

/// Kartu Event Aktif Tactical/Industrial untuk layar Home Desktop:
/// - Bar aksen kiri 3px (tanpa outline penuh yang mencolok)
/// - Layout 2 kolom: kiri (Event + Progress + Milestone), kanan (3 Daily Quest)
/// - Tombol cepat ke halaman Profil & Hadiah.
pub fn seasonal_event_card(event: &ActiveSeasonalEvent, cx: &mut Context<Root>) -> Div {
    let accent = event_accent_hsla(event.kind.slug());
    let pct = ((event.points.min(MILESTONE_BORDER_POINTS) as f32)
        / (MILESTONE_BORDER_POINTS as f32))
        .clamp(0.0, 1.0);

    // Kolom kiri: Header + Progress + Milestone pills
    let left_col = div()
        .flex_1()
        .min_w(px(240.0))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(accent))
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(accent)
                                .child("EVENT AKTIF // SEASONAL"),
                        )
                        .when(event.clock_unverified, |el| {
                            el.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .bg(theme::panel_3())
                                    .text_xs()
                                    .font_family(theme::font_mono())
                                    .text_color(theme::muted())
                                    .child("WAKTU PERLU SINKRON"),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_baseline()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(theme::ts_title())
                                .font_family(theme::font_display())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::ink())
                                .child(event.title.to_ascii_uppercase()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_color(theme::muted())
                                .child(format!("{} — {}", event.start_date, event.end_date)),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_color(theme::muted())
                                .child("PROGRES EVENT"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(accent)
                                .child(format!(
                                    "{} / {} PTS",
                                    event.points, MILESTONE_BORDER_POINTS
                                )),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.0))
                        .rounded(px(3.0))
                        .bg(theme::panel_3())
                        .overflow_hidden()
                        .child(div().h_full().w(gpui::relative(pct)).bg(accent)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .bg(theme::panel_2())
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_color(if event.collectible_unlocked {
                                    accent
                                } else {
                                    theme::dim()
                                })
                                .child(if event.collectible_unlocked {
                                    format!("{MILESTONE_COLLECTIBLE_POINTS} PTS · COLLECTIBLE ✓")
                                } else {
                                    format!("{MILESTONE_COLLECTIBLE_POINTS} PTS · COLLECTIBLE")
                                }),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .bg(theme::panel_2())
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_color(if event.border_unlocked {
                                    accent
                                } else {
                                    theme::dim()
                                })
                                .child(if event.border_unlocked {
                                    format!("{MILESTONE_BORDER_POINTS} PTS · BORDER ✓")
                                } else {
                                    format!("{MILESTONE_BORDER_POINTS} PTS · BORDER")
                                }),
                        ),
                ),
        )
        .child(
            div()
                .id("home-open-profile-rewards")
                .cursor_pointer()
                .text_xs()
                .font_family(theme::font_mono())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(accent)
                .hover(|s| s.text_color(theme::ink()))
                .on_click(cx.listener(|this, _, _w, cx| {
                    this.set_view(ActiveView::Profile, cx);
                }))
                .child("BUKA PROFIL & CUSTOM BORDER →"),
        );

    // Kolom kanan: 3 Daily Quest dengan checkbox geometris + counter progres
    let mut right_col = div()
        .flex_1()
        .min_w(px(260.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_xs()
                .font_family(theme::font_mono())
                .text_color(theme::muted())
                .child("DAILY QUEST HARI INI"),
        );

    for q in &event.daily_quests {
        let counter = format_quest_counter(&q.id, q.current, q.target);
        right_col = right_col.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(if q.completed { accent } else { theme::line() })
                .bg(theme::panel_2())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .min_w(px(0.0))
                        .flex_1()
                        .child(
                            div()
                                .w(px(14.0))
                                .h(px(14.0))
                                .flex_none()
                                .rounded(px(3.0))
                                .border_1()
                                .border_color(if q.completed {
                                    accent
                                } else {
                                    theme::line_strong()
                                })
                                .bg(if q.completed {
                                    accent
                                } else {
                                    rgba(0x00000000).into()
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(rgb(0x0D0F12))
                                .child(if q.completed { "✓" } else { "" }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_body())
                                .text_color(if q.completed {
                                    theme::ink()
                                } else {
                                    theme::muted()
                                })
                                .child(q.title.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .flex_none()
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_color(theme::dim())
                                .child(counter),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .bg(theme::panel_3())
                                .text_xs()
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(if q.completed { accent } else { theme::muted() })
                                .child(format!("+{}", q.points)),
                        ),
                ),
        );
    }

    div()
        .w_full()
        .flex_none()
        .rounded(px(6.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::panel())
        .overflow_hidden()
        .flex()
        .flex_row()
        .child(div().w(px(3.0)).flex_none().bg(accent))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .p(px(14.0))
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(18.0))
                .child(left_col)
                .child(right_col),
        )
}

/// Nama tampilan: setelan `profile.display_name` → nama akun (bila masuk) → "KASET LISTENER".
fn nama_tampil(root: &Root) -> String {
    kaset_core::db::get_setting(&root.state.db, "profile.display_name")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| root.auth.masuk().then(|| root.auth.nama().to_string()))
        .unwrap_or_else(|| "KASET LISTENER".to_string())
}

type SlotEvent = OnceLock<Mutex<Option<(Instant, Option<ActiveSeasonalEvent>)>>>;

static CACHE_BORDER: OnceLock<Mutex<Option<Option<String>>>> = OnceLock::new();
static CACHE_EVENT: SlotEvent = OnceLock::new();

/// Bersihkan cache in-memory border & event aktif (dipanggil saat border/setelan/quest berubah).
pub fn invalidasi_cache_seasonal() {
    if let Ok(mut g) = CACHE_BORDER.get_or_init(|| Mutex::new(None)).lock() {
        *g = None;
    }
    if let Ok(mut g) = CACHE_EVENT.get_or_init(|| Mutex::new(None)).lock() {
        *g = None;
    }
}

/// Border yang sedang dipasang (di-cache di memori agar tidak query SQLite di setiap frame).
pub fn border_terpasang(root: &Root) -> Option<String> {
    let slot = CACHE_BORDER.get_or_init(|| Mutex::new(None));
    if let Ok(g) = slot.lock() {
        if let Some(cached) = g.as_ref() {
            return cached.clone();
        }
    }
    let val = kaset_core::db::get_setting(
        &root.state.db,
        kaset_core::seasonal_event::SETTINGS_KEY_EQUIPPED_BORDER,
    )
    .ok()
    .flatten()
    .filter(|s| !s.trim().is_empty());
    if let Ok(mut g) = slot.lock() {
        *g = Some(val.clone());
    }
    val
}

/// Evaluasi event musiman aktif dengan TTL cache 5 detik agar render Beranda 20fps tidak
/// menembak SQLite ratusan kali per detik.
pub fn event_aktif_cached(db: &kaset_core::db::Db) -> Option<ActiveSeasonalEvent> {
    let slot = CACHE_EVENT.get_or_init(|| Mutex::new(None));
    if let Ok(g) = slot.lock() {
        if let Some((ts, ev)) = g.as_ref() {
            if ts.elapsed() < Duration::from_secs(5) {
                return ev.clone();
            }
        }
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let tz_min = chrono::Local::now().offset().local_minus_utc() / 60;
    let ev = kaset_core::seasonal_event::evaluate_seasonal_events(db, now_ms, tz_min, "id")
        .ok()
        .and_then(|res| res.active_events.into_iter().next());
    if let Ok(mut g) = slot.lock() {
        *g = Some((Instant::now(), ev.clone()));
    }
    ev
}

pub fn inisial(nama: &str) -> String {
    let i: String = nama
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    if i.is_empty() {
        "K".to_string()
    } else {
        i
    }
}

/// Nama tampil sebuah border, mis. `WINTER '26` atau `VOYAGER` (badge `DEV` terpisah).
fn nama_border(bid: &str) -> String {
    let (kind, year) = parse_reward_id(bid);
    match kind {
        "dev" | "dev_voyager" | "dev_plate" => "VOYAGER".to_string(),
        "dev_kaori" => "KAORI".to_string(),
        _ => format!("{} {}", kind.to_ascii_uppercase(), short_year(year)),
    }
}

fn is_dev_border(bid: &str) -> bool {
    matches!(
        parse_reward_id(bid).0,
        "dev" | "dev_voyager" | "dev_plate" | "dev_kaori"
    )
}

/// Buka hadiah Dev bila akun yang masuk adalah Dev. Dipanggil sekali saat
/// halaman Profil dibuka (bukan tiap render — tulis DB tiap frame boros).
pub fn sinkron_hadiah_dev(root: &Root) {
    if let Some(email) = root.auth.session.as_ref().and_then(|s| s.email.as_deref()) {
        let _ = kaset_core::seasonal_event::sync_dev_founder_rewards(&root.state.db, Some(email));
    }
}

fn judul_seksi(nomor: &str, judul: &str, ket: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .text_xs()
                .font_family(theme::font_mono())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(theme::accent_text())
                .child(format!("{nomor} // {judul}")),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme::muted())
                .child(ket.to_string()),
        )
}

/// Kartu ringkas profil untuk Pengaturan: avatar + border bergerak, nama, dan
/// satu tombol menuju halaman Profil (tempat foto, border, & badge diatur).
pub fn profile_summary_card(root: &Root, cx: &mut Context<Root>) -> Div {
    let rewards = kaset_core::seasonal_event::get_profile_rewards(&root.state.db);
    let nama = nama_tampil(root);
    let border = rewards
        .equipped_border
        .as_deref()
        .map(nama_border)
        .unwrap_or_else(|| "DEFAULT".to_string());
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_4()
        .child(avatar_with_border(
            &inisial(&nama),
            root.auth.avatar(),
            rewards.equipped_border.as_deref(),
            84.0,
            border_anim(root),
            false,
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(160.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(theme::ts_head())
                        .font_family(theme::font_display())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme::ink())
                        .child(nama),
                )
                .child(
                    div()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .text_color(theme::muted())
                        .child(format!(
                            "BORDER: {border}  ·  {} BORDER  ·  {} COLLECTIBLE",
                            rewards.unlocked_borders.len(),
                            rewards.unlocked_collectibles.len()
                        )),
                ),
        )
        .child(
            ui::cta("set-atur-profil", "ATUR PROFIL")
                .on_click(cx.listener(|this, _, _w, cx| this.set_view(ActiveView::Profile, cx))),
        )
}

/// Halaman **Pengaturan Profil** (`ActiveView::Profile`) — satu tempat untuk
/// foto profil, border, dan badge (collectible), Desktop & Android sama:
/// - Hero: foto di dalam border bergerak
/// - 01 Foto profil (ganti / pakai foto Google)
/// - 02 Profile border (pratinjau di fotomu; terkunci = abu-abu + gembok)
/// - 03 Collectible showcase (maks 3 badge dipajang).
pub fn render_profile_page(root: &Root, cx: &mut Context<Root>) -> gpui::Stateful<Div> {
    let rewards = kaset_core::seasonal_event::get_profile_rewards(&root.state.db);
    let nama = nama_tampil(root);
    let initials = inisial(&nama);
    let foto = root.auth.avatar();
    let anim = border_anim(root);
    let equipped = rewards.equipped_border.clone();

    let mut featured_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
    if rewards.featured_collectibles.is_empty() {
        featured_row = featured_row.child(
            div()
                .text_xs()
                .font_family(theme::font_mono())
                .text_color(theme::muted())
                .child("BELUM ADA COLLECTIBLE DIPAJANG (PILIH HINGGA 3 DI BAWAH)"),
        );
    } else {
        for cid in &rewards.featured_collectibles {
            featured_row = featured_row.child(tape_stamp(cid, true));
        }
    }

    let nama_edit = nama.clone();
    let hero = div()
        .w_full()
        .p(px(20.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::panel())
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(24.0))
        .child(
            div()
                .id("prof-avatar-edit")
                .relative()
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _w, cx| {
                    this.open_profile_photo_menu(cx);
                }))
                .child(avatar_with_border(
                    &initials,
                    foto.clone(),
                    equipped.as_deref(),
                    144.0,
                    anim,
                    false,
                ))
                .child(
                    div()
                        .absolute()
                        .right(px(0.0))
                        .bottom(px(0.0))
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded_full()
                        .bg(theme::panel_2())
                        .border_1()
                        .border_color(theme::accent())
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|s| s.bg(theme::panel_3()))
                        .child(crate::assets::icon("edit", 14.0, theme::ink())),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(200.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(theme::ts_head())
                                .font_family(theme::font_display())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::ink())
                                .child(nama.clone()),
                        )
                        .child(
                            div()
                                .id("prof-edit-name-btn")
                                .w(px(28.0))
                                .h(px(28.0))
                                .rounded(px(5.0))
                                .cursor_pointer()
                                .bg(theme::panel_2())
                                .border_1()
                                .border_color(theme::line())
                                .hover(|s| s.border_color(theme::accent()))
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_edit_profile_name(nama_edit.clone(), window, cx);
                                }))
                                .child(crate::assets::icon("edit", 13.0, theme::muted())),
                        ),
                )
                .when_some(root.auth.email().map(str::to_string), |el, e| {
                    el.child(
                        div()
                            .text_xs()
                            .font_family(theme::font_mono())
                            .text_color(theme::muted())
                            .child(e),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .text_color(theme::muted())
                        .child(format!(
                            "BORDER AKTIF: {}  ·  {} BORDER  ·  {} COLLECTIBLE",
                            equipped
                                .as_deref()
                                .map(nama_border)
                                .unwrap_or_else(|| "DEFAULT".to_string()),
                            rewards.unlocked_borders.len(),
                            rewards.unlocked_collectibles.len()
                        )),
                )
                .child(featured_row),
        );

    // 01 // PROFILE BORDERS — pratinjau di foto sendiri
    let mut katalog: Vec<(String, String)> = CATALOG_REWARDS
        .iter()
        .map(|&(kind, year, desc)| (format!("border_{kind}_{year}"), desc.to_string()))
        .collect();
    for (bid, desc) in [
        (
            kaset_core::seasonal_event::BORDER_DEV_VOYAGER,
            "Border Eksklusif Dev",
        ),
        (
            kaset_core::seasonal_event::BORDER_DEV_KAORI,
            "Border Eksklusif Dev",
        ),
    ] {
        if rewards.unlocked_borders.iter().any(|b| b == bid) {
            katalog.push((bid.to_string(), desc.to_string()));
        }
    }

    let mut borders_grid = div().flex().flex_row().flex_wrap().gap(px(10.0));
    let tanpa_aktif = equipped.is_none();
    let status_none: String = (if tanpa_aktif {
        "TERPASANG"
    } else {
        "TANPA BORDER"
    })
    .to_string();
    borders_grid = borders_grid.child(
        kartu_border(
            "prof-border-none".into(),
            avatar_with_border(&initials, foto.clone(), None, 96.0, BorderAnim::DIAM, false),
            "DEFAULT".into(),
            status_none,
            "Cakram polos".into(),
            tanpa_aktif,
            true,
            false,
            theme::accent(),
        )
        .when(!tanpa_aktif, |el| {
            el.on_click(cx.listener(|this, _, _w, cx| {
                let _ = kaset_core::seasonal_event::set_equipped_border(&this.state.db, None);
                invalidasi_cache_seasonal();
                cx.notify();
            }))
        }),
    );
    for (bid, desc) in katalog {
        let unlocked = rewards.unlocked_borders.iter().any(|b| b == &bid);
        let active = equipped.as_deref() == Some(bid.as_str());
        let (kind, _) = parse_reward_id(&bid);
        let accent = event_accent_hsla(kind);
        let status = if active {
            "TERPASANG"
        } else if unlocked {
            "KLIK PASANG"
        } else {
            "TERKUNCI · 100 PTS"
        };
        let bid_click = bid.clone();
        let kartu = kartu_border(
            format!("prof-{bid}"),
            avatar_with_border(
                &initials,
                foto.clone(),
                Some(&bid),
                96.0,
                BorderAnim::DIAM,
                !unlocked,
            ),
            nama_border(&bid),
            status.into(),
            desc,
            active,
            unlocked,
            is_dev_border(&bid),
            accent,
        );
        borders_grid = borders_grid.child(if unlocked && !active {
            kartu
                .on_click(cx.listener(move |this, _, _w, cx| {
                    let _ = kaset_core::seasonal_event::set_equipped_border(
                        &this.state.db,
                        Some(&bid_click),
                    );
                    invalidasi_cache_seasonal();
                    cx.notify();
                }))
                .into_any_element()
        } else {
            kartu.into_any_element()
        });
    }

    // 03 // COLLECTIBLE SHOWCASE
    let mut koleksi: Vec<String> = CATALOG_REWARDS
        .iter()
        .map(|&(kind, year, _)| format!("collectible_{kind}_{year}"))
        .collect();
    for cid in [
        kaset_core::seasonal_event::COLLECTIBLE_DEV_PLATE,
        kaset_core::seasonal_event::COLLECTIBLE_DEV_KAORI,
    ] {
        if rewards.unlocked_collectibles.iter().any(|c| c == cid) {
            koleksi.push(cid.to_string());
        }
    }
    let mut collectibles_grid = div().flex().flex_row().flex_wrap().gap(px(10.0));
    for cid in koleksi {
        let unlocked = rewards.unlocked_collectibles.iter().any(|c| c == &cid);
        let featured = rewards.featured_collectibles.iter().any(|f| f == &cid);
        let (kind, _) = parse_reward_id(&cid);
        let accent = event_accent_hsla(kind);
        let cid_click = cid.clone();

        let mut item = div()
            .id(SharedString::from(format!("prof-{cid}")))
            .p(px(10.0))
            .min_h(px(44.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(if featured { accent } else { theme::line() })
            .bg(theme::panel())
            .flex()
            .flex_col()
            .gap(px(6.0))
            .opacity(if unlocked { 1.0 } else { 0.7 })
            .child(tape_stamp(&cid, unlocked))
            .child(
                div()
                    .text_xs()
                    .font_family(theme::font_mono())
                    .text_color(if featured {
                        accent
                    } else if unlocked {
                        theme::muted()
                    } else {
                        theme::dim()
                    })
                    .child(if featured {
                        "DIPAJANG ✓"
                    } else if unlocked {
                        "KLIK PAJANG"
                    } else {
                        "TERKUNCI · 40 PTS"
                    }),
            );

        if unlocked {
            item = item
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _w, cx| {
                    let mut cur = kaset_core::seasonal_event::get_profile_rewards(&this.state.db)
                        .featured_collectibles;
                    if let Some(pos) = cur.iter().position(|x| x == &cid_click) {
                        cur.remove(pos);
                    } else if cur.len() < MAX_FEATURED_COLLECTIBLES {
                        cur.push(cid_click.clone());
                    }
                    let _ =
                        kaset_core::seasonal_event::set_featured_collectibles(&this.state.db, &cur);
                    cx.notify();
                }));
        }

        collectibles_grid = collectibles_grid.child(item);
    }

    div()
        .id("profile-scroll")
        .flex_1()
        .h_full()
        .overflow_y_scroll()
        .p_6()
        .flex()
        .flex_col()
        .gap_6()
        .child(hero)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(judul_seksi(
                    "01",
                    "PROFILE BORDERS",
                    "Pilih border — pratinjaunya langsung memakai fotomu",
                ))
                .child(borders_grid),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(judul_seksi(
                    "02",
                    "COLLECTIBLE SHOWCASE",
                    "Pajang hingga 3 TapeStamp bertahun di kartu profilmu",
                ))
                .child(collectibles_grid),
        )
}

/// Kartu pilih border: pratinjau avatar di atas, nama + status + keterangan di bawah.
/// Status ditulis sebagai teks (bukan hanya warna); terpasang = garis aksen 2px.
#[allow(clippy::too_many_arguments)]
fn kartu_border(
    id: String,
    avatar: Div,
    nama: String,
    status: String,
    ket: String,
    active: bool,
    unlocked: bool,
    is_dev: bool,
    accent: Hsla,
) -> gpui::Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .relative()
        .w(px(168.0))
        .p(px(12.0))
        .rounded(px(6.0))
        .border_color(if active { accent } else { theme::line() })
        .when(active, |el| el.border_2())
        .when(!active, |el| el.border_1())
        .bg(theme::panel())
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .when(unlocked && !active, |el| {
            el.cursor_pointer().hover(|s| s.bg(theme::panel_2()))
        })
        .when(is_dev, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(6.0))
                    .right(px(6.0))
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(accent)
                    .text_size(px(9.0))
                    .font_family(theme::font_mono())
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(accent)
                    .child("DEV"),
            )
        })
        .child(div().py(px(10.0)).child(avatar))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(3.0))
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme::ink())
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(nama),
                )
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .text_color(if active || unlocked {
                            accent
                        } else {
                            theme::muted()
                        })
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(status),
                )
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .text_xs()
                        .text_color(theme::muted())
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(ket),
                ),
        )
}

/// Catat interaksi harian (like / tambah lagu ke playlist) untuk Daily Quest #3.
pub fn catat_interaksi_harian(db: &kaset_core::db::Db) {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let tz_min = chrono::Local::now().offset().local_minus_utc() / 60;
    let _ = kaset_core::seasonal_event::record_daily_interaction(db, now_ms, tz_min);
    invalidasi_cache_seasonal();
}

/// Ambil slug musim aktif untuk ikon/tema jendela (`None` bila nonaktif).
pub fn aktif_season_slug(db: &kaset_core::db::Db) -> Option<String> {
    let cfg = kaset_core::seasonal_event::load_seasonal_settings(db);
    if !cfg.enabled || !cfg.theme_override {
        return None;
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let tz_min = chrono::Local::now().offset().local_minus_utc() / 60;
    kaset_core::seasonal_event::evaluate_seasonal_events(db, now_ms, tz_min, "id")
        .ok()
        .and_then(|res| res.active_events.into_iter().next())
        .map(|ev| ev.kind.slug().to_string())
}

impl Root {
    /// Terapkan ikon jendela/taskbar musiman pada HWND utama (Windows).
    #[cfg(target_os = "windows")]
    pub(crate) fn aktifkan_icon_musiman_window(&self, window: &gpui::Window) {
        let slug = aktif_season_slug(&self.state.db);
        crate::platform::pasang_icon_musiman(window, slug.as_deref());
    }

    #[cfg(not(target_os = "windows"))]
    pub(crate) fn aktifkan_icon_musiman_window(&self, _window: &gpui::Window) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_event_biasa_terurai_jadi_jenis_dan_tahun() {
        assert_eq!(parse_reward_id("border_winter_2026"), ("winter", "2026"));
        assert_eq!(
            parse_reward_id("collectible_ramadhan_2026"),
            ("ramadhan", "2026")
        );
    }

    #[test]
    fn id_dev_tetap_utuh_dan_tidak_bertabrakan() {
        assert_eq!(parse_reward_id("border_dev_voyager"), ("dev_voyager", ""));
        assert_eq!(parse_reward_id("border_dev_kaori"), ("dev_kaori", ""));
        assert_eq!(parse_reward_id("collectible_dev_plate"), ("dev_plate", ""));
        assert_eq!(parse_reward_id("collectible_dev_kaori"), ("dev_kaori", ""));
    }

    #[test]
    fn border_dev_punya_spek_sendiri() {
        let v = crate::border_spec::spec_for(parse_reward_id("border_dev_voyager").0).unwrap();
        let k = crate::border_spec::spec_for(parse_reward_id("border_dev_kaori").0).unwrap();
        assert_eq!(v.id, "dev_voyager");
        assert_eq!(k.id, "dev_kaori");
    }

    #[test]
    fn nama_border_dan_inisial() {
        assert_eq!(nama_border("border_winter_2026"), "WINTER '26");
        assert_eq!(nama_border("border_dev_voyager"), "VOYAGER");
        assert_eq!(nama_border("border_dev_kaori"), "KAORI");
        assert!(is_dev_border("border_dev_voyager"));
        assert!(is_dev_border("border_dev_kaori"));
        assert!(!is_dev_border("border_winter_2026"));
        assert_eq!(inisial("kaset listener"), "KL");
        assert_eq!(inisial("   "), "K");
    }
}
