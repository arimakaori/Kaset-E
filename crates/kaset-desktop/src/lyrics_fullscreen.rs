//! Mode lirik layar penuh — panggung asimetris 2-zona.
//!
//! Overlay penuh di atas seluruh shell. State lirik tetap milik `Root`; modul
//! ini mengatur komposisi 2-zona (>= 900px), ukuran teks, Mode Redup dark room
//! bagi pengguna tema terang, serta kontrol transport & kalibrasi offset.

use gpui::{div, prelude::*, px, Context, Div, MouseButton, SharedString, Window};

use crate::audio::PlaybackStatus;
use crate::{assets, covers, lyrics, player_bar, scrollbar, theme, ui, Root};

fn fmt(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

fn size_px(idx: usize) -> (f32, f32, f32, f32) {
    match idx {
        0 => (20.0, 27.0, 13.0, 14.0),
        2 => (36.0, 49.0, 19.0, 28.0),
        _ => (28.0, 38.0, 16.0, 20.0),
    }
}

/// Chip kontrol kompak memakai `theme::LirikPalette` agar tetap tajam di
/// Terminal Malam, Terminal Kertas, maupun Mode Redup.
fn chip(id: &'static str, label: &str, on: bool, pal: theme::LirikPalette) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .h(px(26.0))
        .px_2p5()
        .flex()
        .items_center()
        .rounded(theme::r_micro())
        .font_family(theme::font_mono())
        .text_size(theme::ts_label())
        .font_weight(gpui::FontWeight::BOLD)
        .bg(if on { pal.accent } else { pal.panel })
        .border_1()
        .border_color(if on { pal.accent_ink } else { pal.line })
        .text_color(if on { pal.accent_ink } else { pal.ink_near })
        .hover(|s| {
            if on {
                s.opacity(0.9)
            } else {
                s.bg(pal.hover).text_color(pal.ink)
            }
        })
        .child(SharedString::from(label.to_string()))
}

/// Bingkai corner brackets adaptif `pal.ink` untuk sampul lagu.
fn bracketed_cover(el: Div, pal: theme::LirikPalette) -> Div {
    let siku = |atas: bool| {
        let d = div()
            .absolute()
            .w(px(12.0))
            .h(px(12.0))
            .border_color(pal.ink);
        if atas {
            d.top(px(-2.0)).left(px(-2.0)).border_t_2().border_l_2()
        } else {
            d.bottom(px(-2.0)).right(px(-2.0)).border_b_2().border_r_2()
        }
    };
    div()
        .relative()
        .p(px(2.0))
        .flex_none()
        .child(el)
        .child(siku(true))
        .child(siku(false))
}

/// Baris tombol kalibrasi offset (`-500 / -100 / 0 / +100 / +500 ms`) + aksi lirik.
fn render_calib_drawer(pal: theme::LirikPalette, root: &Root, cx: &mut Context<Root>) -> Div {
    let btn = |id: &'static str, label: &'static str, on: bool| {
        div()
            .id(id)
            .cursor_pointer()
            .h(px(26.0))
            .px_2()
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::r_micro())
            .font_family(theme::font_mono())
            .text_size(theme::ts_label())
            .font_weight(gpui::FontWeight::BOLD)
            .bg(if on { pal.accent } else { pal.bg })
            .border_1()
            .border_color(if on { pal.accent_ink } else { pal.line })
            .text_color(if on { pal.accent_ink } else { pal.ink_near })
            .hover(|s| s.bg(pal.hover).text_color(pal.ink))
            .child(label)
    };

    div()
        .w_full()
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .bg(pal.panel)
        .border_1()
        .border_color(pal.line)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(pal.ink_far)
                        .child("OFFSET SINKRONISASI"),
                )
                .child(
                    div()
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(pal.accent_text)
                        .child(SharedString::from(lyrics::label_offset(root.lyrics_offset))),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_1p5()
                .child(
                    btn("fs-off-m05", "-500", false)
                        .on_click(cx.listener(|this, _, _w, cx| this.set_lyrics_offset(-500, cx))),
                )
                .child(
                    btn("fs-off-m01", "-100", false)
                        .on_click(cx.listener(|this, _, _w, cx| this.set_lyrics_offset(-100, cx))),
                )
                .child(
                    btn("fs-off-0", "0ms", root.lyrics_offset != 0)
                        .on_click(cx.listener(|this, _, _w, cx| this.reset_lyrics_offset(cx))),
                )
                .child(
                    btn("fs-off-p01", "+100", false)
                        .on_click(cx.listener(|this, _, _w, cx| this.set_lyrics_offset(100, cx))),
                )
                .child(
                    btn("fs-off-p05", "+500", false)
                        .on_click(cx.listener(|this, _, _w, cx| this.set_lyrics_offset(500, cx))),
                ),
        )
        .child(
            div()
                .pt_2()
                .border_t_1()
                .border_color(pal.line)
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_1p5()
                .child(btn("fs-cari", "CARI LRCLIB", false).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.buka_cari_lirik(window, cx);
                    },
                )))
                .child(
                    btn("fs-impor", "IMPOR .LRC", false)
                        .on_click(cx.listener(|this, _, _w, cx| this.pick_lyrics_file(cx))),
                )
                .child(
                    btn("fs-hapus", "HAPUS", false)
                        .on_click(cx.listener(|this, _, _w, cx| this.hapus_lirik(cx))),
                ),
        )
}

/// Kontrol seekbar + PREV / PLAY-PAUSE / NEXT.
fn render_transport(
    pal: theme::LirikPalette,
    root: &Root,
    playing: bool,
    pos: u64,
    total: u64,
    frac: f64,
    cx: &mut Context<Root>,
) -> Div {
    let bounds = root.fs_seek_bounds.clone();
    let seek = div()
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .h(px(22.0))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_children_prepainted({
            let slot = bounds.clone();
            move |b, _w, _cx| {
                if let Some(first) = b.first() {
                    slot.set(*first);
                }
            }
        })
        .id("fs-seek")
        .on_mouse_down(
            MouseButton::Left,
            cx.listener({
                let slot = bounds.clone();
                move |this, ev: &gpui::MouseDownEvent, _w, cx| {
                    let f = player_bar::frac_di(slot.get(), ev.position);
                    this.seek_frac_commit(f, cx);
                }
            }),
        )
        .child(
            div().w_full().h(px(4.0)).bg(pal.seg_empty).child(
                div()
                    .h_full()
                    .w(gpui::relative(frac as f32))
                    .bg(pal.seg_fill),
            ),
        );

    let nav_btn = |id: &'static str, icon_name: &'static str| {
        div()
            .id(id)
            .cursor_pointer()
            .w(px(38.0))
            .h(px(38.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::r_micro())
            .bg(pal.panel)
            .border_1()
            .border_color(pal.line)
            .hover(|s| s.bg(pal.hover))
            .child(assets::icon(icon_name, 16.0, pal.ink))
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap_2p5()
                .child(
                    div()
                        .flex_none()
                        .min_w(px(34.0))
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .text_color(pal.ink_far)
                        .child(fmt(pos)),
                )
                .child(seek)
                .child(
                    div()
                        .flex_none()
                        .min_w(px(34.0))
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .text_color(pal.ink_far)
                        .text_right()
                        .child(fmt(total)),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    nav_btn("fs-prev", "prev")
                        .tooltip(ui::tip("SEBELUMNYA", Some("SHIFT+←")))
                        .on_click(cx.listener(|this, _, _w, cx| this.tekan_prev(cx))),
                )
                .child(
                    div()
                        .id("fs-play")
                        .cursor_pointer()
                        .flex_1()
                        .h(px(40.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .rounded(theme::r_micro())
                        .bg(pal.accent)
                        .border_1()
                        .border_color(pal.accent_ink)
                        .hover(|s| s.opacity(0.9))
                        .on_click(cx.listener(|this, _, _w, cx| this.tekan_putar(cx)))
                        .child(assets::icon(
                            if playing { "pause" } else { "play" },
                            16.0,
                            pal.accent_ink,
                        ))
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(pal.accent_ink)
                                .child(if playing { "JEDA" } else { "PUTAR" }),
                        ),
                )
                .child(
                    nav_btn("fs-next", "next")
                        .tooltip(ui::tip("BERIKUTNYA", Some("SHIFT+→")))
                        .on_click(cx.listener(|this, _, _w, cx| this.tekan_next(cx))),
                ),
        )
}

/// Area baca lirik layar penuh dengan rel durasi 4px, fokus 3-tingkat,
/// timecode hover tipis, serta jeda instrumental intro & tengah lagu.
// Ukuran font dan posisi lirik dihitung di pemanggil agar layout tetap satu sumber.
#[allow(clippy::too_many_arguments)]
fn render_lyrics_stage(
    root: &Root,
    pal: theme::LirikPalette,
    fs: f32,
    lh: f32,
    fs_roman: f32,
    fs_gap: f32,
    pos: u64,
    total: u64,
    cx: &mut Context<Root>,
) -> Div {
    match &root.lyrics_state {
        lyrics::LyricsState::Idle | lyrics::LyricsState::Empty(_) => {
            div()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .p_6()
                .child(
                    div()
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(pal.accent_text)
                        .child("STATUS // LIRIK BELUM TERSEDIA"),
                )
                .child(
                    div()
                        .text_size(theme::ts_title())
                        .text_color(pal.ink_far)
                        .child("Putar lagu atau cari lirik manual dari LRCLIB."),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(chip("fs-empty-cari", "CARI LRCLIB", true, pal).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.buka_cari_lirik(window, cx);
                            }),
                        ))
                        .child(
                            chip("fs-empty-impor", "IMPOR .LRC", false, pal)
                                .on_click(cx.listener(|this, _, _w, cx| this.pick_lyrics_file(cx))),
                        ),
                )
        }
        lyrics::LyricsState::Loading => div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                div()
                    .text_size(theme::ts_label())
                    .font_family(theme::font_mono())
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(pal.accent_text)
                    .child("SYS//MEMUAT LIRIK · LRCLIB"),
            )
            .child(
                div()
                    .text_size(theme::ts_body())
                    .text_color(pal.ink_near)
                    .child("Memeriksa arsip lokal dan katalog sinkronisasi…"),
            ),
        lyrics::LyricsState::Ready(parsed) => {
            let scroll = root.lyrics_fullscreen_scroll.clone();
            let eff_pos = pos as i64 + parsed.file_offset_ms + root.lyrics_offset;
            let active = root.lyrics_active;
            let mut list = div()
                .id("lyrics-fullscreen")
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .flex()
                .flex_col()
                .gap(px(fs_gap * 0.65))
                .pl(px(32.0))
                .pr(px(40.0))
                .pt(px(88.0))
                .pb(px(120.0))
                .on_scroll_wheel(cx.listener(|this, ev: &gpui::ScrollWheelEvent, _w, cx| {
                    let d = f32::from(ev.delta.pixel_delta(px(1.0)).y);
                    if d.abs() > 0.5 {
                        this.lyrics_user_scrolled = true;
                        this.lyrics_anim = None;
                        cx.notify();
                    }
                }));

            // Banner intro instrumental sebelum baris pertama.
            if active.is_none() {
                if let Some(first) = parsed.lines.first() {
                    if let Some((remain, lit)) =
                        lyrics::interlude_state(eff_pos, 0, first.time_ms, true)
                    {
                        list = list.child(
                            div()
                                .w_full()
                                .max_w(px(920.0))
                                .flex_shrink_0()
                                .child(lyrics::render_interlude_banner(pal, true, remain, lit)),
                        );
                    }
                }
            }

            for (idx, line) in parsed.lines.iter().enumerate() {
                let aktif = parsed.is_synced && active == Some(idx);
                let dist = active.map(|a| idx.abs_diff(a));
                let roman = if root.lyrics_roman {
                    root.lyrics_roman_lines.get(idx).cloned().flatten()
                } else {
                    None
                };
                let terjemah = if root.lyrics_trans {
                    root.lyrics_trans_lines.get(idx).cloned().flatten()
                } else {
                    None
                };
                let ts = line.time_ms;
                let target = (ts - root.lyrics_offset).max(0);
                let teks_utama = if !root.lyrics_aksara {
                    roman.clone().unwrap_or_else(|| line.text.clone())
                } else {
                    line.text.clone()
                };

                let next_ms = parsed
                    .lines
                    .get(idx + 1)
                    .map(|l| l.time_ms)
                    .unwrap_or_else(|| (total as i64).max(ts + 4_000));
                let progress = if !parsed.is_synced {
                    0.0
                } else if aktif {
                    lyrics::line_progress(eff_pos, ts, next_ms)
                } else if active.is_some_and(|a| idx < a) {
                    1.0
                } else {
                    0.0
                };

                // Hierarki fokus 3-tingkat dengan warna solid (WCAG AA >= 5.3:1).
                let primary_color = if !parsed.is_synced {
                    pal.ink_near
                } else if aktif {
                    pal.ink
                } else if root.lyrics_user_scrolled || dist == Some(1) {
                    pal.ink_near
                } else {
                    pal.ink_far
                };
                let primary_weight = if aktif {
                    gpui::FontWeight::BOLD
                } else if !parsed.is_synced || dist == Some(1) {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::MEDIUM
                };
                let rom_color = if aktif || dist == Some(1) || root.lyrics_user_scrolled {
                    pal.ink_near
                } else {
                    pal.ink_far
                };
                let tr_color = if aktif {
                    pal.ink
                } else if dist == Some(1) || root.lyrics_user_scrolled {
                    pal.ink_near
                } else {
                    pal.ink_far
                };

                let grp = SharedString::from(format!("fs-grp-{idx}"));

                let rail = div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .bottom_0()
                    .w(px(4.0))
                    .overflow_hidden()
                    .bg(if aktif {
                        pal.seg_empty
                    } else {
                        pal.line.opacity(0.45)
                    })
                    .when(progress > 0.0, |el| {
                        el.child(div().w_full().h(gpui::relative(progress)).bg(if aktif {
                            pal.seg_fill
                        } else {
                            pal.ink_far.opacity(0.4)
                        }))
                    });

                let mut text_col = div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .flex_shrink_0()
                            .text_size(px(fs))
                            .line_height(px(lh))
                            .font_family(theme::font_body())
                            .font_weight(primary_weight)
                            .text_color(primary_color)
                            .when(!aktif, |el| el.hover(|s| s.text_color(pal.ink)))
                            .child(SharedString::from(teks_utama)),
                    );

                if root.lyrics_aksara {
                    if let Some(r) = roman {
                        text_col = text_col.child(
                            div()
                                .w_full()
                                .min_w(px(0.0))
                                .flex_shrink_0()
                                .text_size(px(fs_roman))
                                .font_family(theme::font_mono())
                                .line_height(px(fs_roman * 1.35))
                                .text_color(rom_color)
                                .child(SharedString::from(r)),
                        );
                    }
                }
                if let Some(t) = terjemah {
                    text_col = text_col.child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .flex_shrink_0()
                            .mt(px(2.0))
                            .pl(px(10.0))
                            .border_l(px(2.0))
                            .border_color(if aktif { pal.accent_text } else { pal.line })
                            .text_size(px((fs * 0.62).max(14.0)))
                            .line_height(px((fs * 0.88).max(20.0)))
                            .font_family(theme::font_body())
                            .text_color(tr_color)
                            .child(SharedString::from(t)),
                    );
                }

                // Baris bersih: tanpa border 4 sisi, tanpa chamfer, timecode tipis saat hover.
                // `flex_shrink_0()` + `min_h` menjaga tinggi dinamis tanpa saling tumpang tindih.
                let mut item = div()
                    .id(SharedString::from(format!("fs-lyr-{idx}")))
                    .group(grp.clone())
                    .relative()
                    .w_full()
                    .max_w(px(920.0))
                    .min_h(px(lh + 20.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_3p5()
                    .pl(px(18.0))
                    .pr(px(14.0))
                    .py(px(10.0))
                    .when(aktif, |el| el.bg(pal.accent_soft))
                    .when(!aktif, |el| el.hover(|s| s.bg(pal.hover)))
                    .child(rail)
                    .child(text_col)
                    .when(parsed.is_synced, |el| {
                        el.child(
                            div()
                                .flex_none()
                                .pt(px(6.0))
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .text_color(if aktif { pal.ink_near } else { pal.ink_far })
                                .opacity(if aktif { 0.85 } else { 0.0 })
                                .group_hover(grp, |s| s.opacity(0.85))
                                .child(SharedString::from(lyrics::fmt_ts(ts))),
                        )
                    });

                if parsed.is_synced {
                    item = item
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _w, cx| {
                            this.lyrics_user_scrolled = false;
                            this.seek_to_ms(target, cx);
                        }));
                }
                list = list.child(item);

                // Banner jeda instrumental di tengah lagu (celah >= 8.5 detik).
                if aktif {
                    if let Some(next_line) = parsed.lines.get(idx + 1) {
                        if let Some((remain, lit)) =
                            lyrics::interlude_state(eff_pos, ts, next_line.time_ms, false)
                        {
                            list =
                                list.child(div().w_full().max_w(px(920.0)).flex_shrink_0().child(
                                    lyrics::render_interlude_banner(pal, false, remain, lit),
                                ));
                        }
                    }
                }
            }

            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .overflow_hidden()
                .child(list)
                .child(scrollbar::render_free(
                    &root.lirik_fs_scroll_model,
                    &root.lyrics_fullscreen_scroll,
                    cx,
                ))
                .child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .h(px(56.0))
                        .bg(gpui::linear_gradient(
                            180.0,
                            gpui::linear_color_stop(pal.bg, 0.0),
                            gpui::linear_color_stop(pal.bg.opacity(0.0), 1.0),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(px(0.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .h(px(64.0))
                        .bg(gpui::linear_gradient(
                            0.0,
                            gpui::linear_color_stop(pal.bg, 0.0),
                            gpui::linear_color_stop(pal.bg.opacity(0.0), 1.0),
                        )),
                )
                .when(root.lyrics_user_scrolled, |el| {
                    el.child(
                        div()
                            .absolute()
                            .bottom(px(18.0))
                            .left(px(0.0))
                            .right(px(0.0))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .id("fs-kembali")
                                    .occlude()
                                    .cursor_pointer()
                                    .h(px(36.0))
                                    .px_5()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .rounded(theme::r_micro())
                                    .bg(pal.accent)
                                    .border_1()
                                    .border_color(pal.accent_ink)
                                    .shadow_lg()
                                    .text_size(theme::ts_label())
                                    .font_family(theme::font_mono())
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(pal.accent_ink)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_mouse_up(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(|this, _, _w, cx| {
                                        cx.stop_propagation();
                                        this.kembali_ke_baris_aktif(cx)
                                    }))
                                    .child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .rounded_full()
                                            .bg(pal.accent_ink),
                                    )
                                    .child("IKUTI LIRIK"),
                            ),
                    )
                })
        }
    }
}

pub fn render(root: &Root, window: &Window, cx: &mut Context<Root>) -> Div {
    let (title, artist, video_id) = match &root.selected_track {
        Some(t) => (t.title.clone(), t.artist.clone(), t.video_id.clone()),
        None => ("Belum ada lagu".into(), String::new(), String::new()),
    };
    let playing = matches!(root.audio_snap.status, PlaybackStatus::Playing);
    let total = root
        .selected_track
        .as_ref()
        .and_then(|t| t.duration_ms)
        .unwrap_or(0);
    let pos = match total {
        0 => root.audio_snap.position_ms,
        t => root.audio_snap.position_ms.min(t),
    };
    let frac = if total > 0 {
        (pos as f64 / total as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (fs, lh, fs_roman, fs_gap) = size_px(root.lyrics_fs_size);
    let dim = root.lyrics_dim;
    let pal = theme::lirik_palette(dim);
    let wide = f32::from(window.viewport_size().width) >= 900.0;
    let has_non_latin = match &root.lyrics_state {
        lyrics::LyricsState::Ready(p) => lyrics::has_non_latin_script(p),
        _ => false,
    };
    let (status, synced) = match &root.lyrics_state {
        lyrics::LyricsState::Ready(p) if p.is_synced => ("LRCLIB · TERSINKRON", true),
        lyrics::LyricsState::Ready(_) => ("TEKS POLOS", false),
        lyrics::LyricsState::Loading => ("MEMUAT", false),
        lyrics::LyricsState::Empty(_) => ("KOSONG", false),
        lyrics::LyricsState::Idle => ("SIAP", false),
    };

    let mut body = div()
        .w_full()
        .h_full()
        .flex()
        .flex_col()
        .relative()
        .occlude()
        .bg(pal.bg)
        .text_color(pal.ink);

    // Wash ambient atas: mode gelap & Mode Redup memakai tint cover ter-clamp,
    // Terminal Kertas memakai kertas hangat agar kontras >= 5.3:1.
    let use_cover_tint = dim || theme::mode() == theme::Mode::Dark;
    let tint = if use_cover_tint && !video_id.is_empty() {
        root.covers
            .ambient(&video_id)
            .map(|w| gpui::Hsla { a: 1.0, ..w })
            .unwrap_or(pal.tint)
    } else {
        pal.tint
    };
    body = body.child(
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .bottom(px(0.0))
            .bg(gpui::linear_gradient(
                180.0,
                gpui::linear_color_stop(tint.opacity(if dim { 0.72 } else { 0.88 }), 0.0),
                gpui::linear_color_stop(pal.bg.opacity(0.0), 0.56),
            )),
    );

    // Top bar ringkas (h 48px): badge FS // 2-ZONA + toggle tampilan + ESC.
    let topbar = div()
        .w_full()
        .min_h(px(48.0))
        .flex_shrink_0()
        .px_5()
        .py_2()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .bg(pal.panel.opacity(0.92))
        .border_b_1()
        .border_color(pal.line)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2p5()
                .child(
                    div()
                        .px_2()
                        .py(px(2.0))
                        .rounded(theme::r_micro())
                        .bg(pal.accent)
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(pal.accent_ink)
                        .child("FS // 2-ZONA"),
                )
                .when(wide, |el| {
                    el.child(
                        div()
                            .text_size(theme::ts_label())
                            .font_family(theme::font_mono())
                            .text_color(pal.ink_far)
                            .child(if synced {
                                "TITIK BACA 34%"
                            } else {
                                "MODE BACA"
                            }),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                .child(
                    chip(
                        "fs-dim",
                        if dim { "REDUP: ON" } else { "MODE REDUP" },
                        dim,
                        pal,
                    )
                    .on_click(cx.listener(|this, _, _w, cx| {
                        this.lyrics_dim = !this.lyrics_dim;
                        cx.notify();
                    })),
                )
                .when(has_non_latin, |el| {
                    el.child(
                        chip("fs-aksara", "AKSARA", root.lyrics_aksara, pal)
                            .on_click(cx.listener(|this, _, _w, cx| this.toggle_aksara(cx))),
                    )
                    .child(
                        chip("fs-roman", "LATIN", root.lyrics_roman, pal)
                            .on_click(cx.listener(|this, _, _w, cx| this.toggle_roman(cx))),
                    )
                })
                .child(
                    chip(
                        "fs-trans",
                        if !root.lyrics_trans {
                            "TERJEMAH: OFF"
                        } else if root.lyrics_lang == "en" {
                            "TERJEMAH: EN"
                        } else {
                            "TERJEMAH: ID"
                        },
                        root.lyrics_trans,
                        pal,
                    )
                    .on_click(cx.listener(|this, _, _w, cx| {
                        // OFF -> ID -> EN -> OFF
                        if !this.lyrics_trans {
                            this.toggle_terjemahan(cx);
                        } else if this.lyrics_lang == "id" {
                            this.set_lyrics_lang("en", cx);
                        } else {
                            this.toggle_terjemahan(cx);
                        }
                    })),
                )
                .children([("S", 0usize), ("M", 1), ("L", 2)].map(|(l, i)| {
                    chip(
                        match i {
                            0 => "fs-size-s",
                            1 => "fs-size-m",
                            _ => "fs-size-l",
                        },
                        l,
                        root.lyrics_fs_size == i,
                        pal,
                    )
                    .on_click(cx.listener(move |this, _, _w, cx| {
                        this.set_lyrics_fs_size(i, cx);
                    }))
                }))
                .when(
                    matches!(&root.lyrics_state, lyrics::LyricsState::Ready(p) if !p.lines.is_empty()),
                    |el| {
                        el.child(
                            chip("fs-quote", "KUTIP", false, pal)
                                .on_click(cx.listener(|this, _, _w, cx| {
                                    this.open_quote_dialog(cx);
                                })),
                        )
                    },
                )
                .child(
                    chip("fs-tutup", "TUTUP [ESC]", false, pal)
                        .tooltip(ui::tip("TUTUP LIRIK FULLSCREEN", Some("F / ESC")))
                        .on_click(cx.listener(|this, _, _w, cx| this.toggle_fullscreen_lyrics(cx))),
                ),
        );

    body = body.child(topbar);

    // Toast sementara (terjemahan / galat).
    if let Some((pesan, at)) = &root.lyrics_fs_toast {
        if at.elapsed() < std::time::Duration::from_millis(3500) {
            body = body.child(
                div()
                    .absolute()
                    .top(px(62.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .rounded(theme::r_micro())
                            .bg(pal.panel)
                            .border_1()
                            .border_color(pal.accent_text)
                            .text_size(theme::ts_label())
                            .font_family(theme::font_mono())
                            .text_color(pal.ink)
                            .child(SharedString::from(pesan.clone())),
                    ),
            );
        }
    }

    let lyrics_stage = render_lyrics_stage(root, pal, fs, lh, fs_roman, fs_gap, pos, total, cx);

    if wide {
        // Tata letak Asimetris 2-Zona (>= 900px).
        let left_anchor = div()
            .id("fs-left-anchor")
            .w(px(350.0))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .p_6()
            .flex()
            .flex_col()
            .justify_between()
            .gap_5()
            .border_r_1()
            .border_color(pal.line)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(div().flex().child(bracketed_cover(
                        covers::art(180.0, &video_id, &title, &root.covers),
                        pal,
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(26.0))
                                    .line_height(px(30.0))
                                    .font_family(theme::font_display())
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(pal.ink)
                                    .child(SharedString::from(title)),
                            )
                            .child(
                                div()
                                    .text_size(theme::ts_body())
                                    .font_family(theme::font_body())
                                    .text_color(pal.ink_near)
                                    .child(SharedString::from(artist)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(7.0)).h(px(7.0)).bg(if synced {
                                pal.accent_text
                            } else {
                                pal.ink_far
                            }))
                            .child(
                                div()
                                    .text_size(theme::ts_label())
                                    .font_family(theme::font_mono())
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(if synced { pal.accent_text } else { pal.ink_far })
                                    .child(status),
                            )
                            .when(synced && root.lyrics_offset != 0, |el| {
                                el.child(
                                    div()
                                        .text_size(theme::ts_label())
                                        .font_family(theme::font_mono())
                                        .text_color(pal.ink_far)
                                        .child(SharedString::from(format!(
                                            "· {}",
                                            lyrics::label_offset(root.lyrics_offset)
                                        ))),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                chip(
                                    "fs-calib",
                                    if root.lyrics_tools {
                                        "KALIBRASI OFFSET ▾"
                                    } else {
                                        "KALIBRASI OFFSET ▸"
                                    },
                                    root.lyrics_tools,
                                    pal,
                                )
                                .on_click(cx.listener(
                                    |this, _, _w, cx| {
                                        this.lyrics_tools = !this.lyrics_tools;
                                        cx.notify();
                                    },
                                )),
                            )
                            .when(root.lyrics_tools, |el| {
                                el.child(render_calib_drawer(pal, root, cx))
                            }),
                    ),
            )
            .child(render_transport(pal, root, playing, pos, total, frac, cx));

        body = body.child(
            div()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .flex()
                .flex_row()
                .child(left_anchor)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(lyrics_stage),
                ),
        );
    } else {
        // Tata letak sempit (< 900px): header ringkas + panggung lirik penuh + transport bawah.
        let compact_head = div()
            .w_full()
            .flex_shrink_0()
            .px_4()
            .py_2p5()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(pal.line)
            .child(covers::art(52.0, &video_id, &title, &root.covers))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(theme::ts_title())
                            .font_family(theme::font_display())
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(pal.ink)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .line_clamp(1)
                            .child(SharedString::from(title)),
                    )
                    .child(
                        div()
                            .text_size(theme::ts_label())
                            .font_family(theme::font_mono())
                            .text_color(pal.ink_far)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .line_clamp(1)
                            .child(SharedString::from(format!("{artist} · {status}"))),
                    ),
            )
            .child(
                chip("fs-calib", "KALIBRASI", root.lyrics_tools, pal).on_click(cx.listener(
                    |this, _, _w, cx| {
                        this.lyrics_tools = !this.lyrics_tools;
                        cx.notify();
                    },
                )),
            );

        body = body
            .child(compact_head)
            .when(root.lyrics_tools, |el| {
                el.child(div().p_3().child(render_calib_drawer(pal, root, cx)))
            })
            .child(lyrics_stage)
            .child(
                div()
                    .flex_shrink_0()
                    .w_full()
                    .px_4()
                    .py_3()
                    .bg(pal.panel)
                    .border_t_1()
                    .border_color(pal.line)
                    .child(render_transport(pal, root, playing, pos, total, frac, cx)),
            );
    }

    // Panel cari LRCLIB; digambar paling akhir agar berada di atas semua lapisan.
    let panel_cari = root.lyrics_search_open.then(|| {
        div()
            .absolute()
            .top(px(64.0))
            .left(px(0.0))
            .right(px(0.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .id("fs-cari-panel")
                    .occlude()
                    .w(px(520.0))
                    .max_h(px(420.0))
                    .overflow_y_scroll()
                    .rounded(theme::r_micro())
                    .bg(theme::panel())
                    .border_1()
                    .border_color(theme::line_strong())
                    .child(lyrics::render_search(root, window, cx)),
            )
    });

    body.children(panel_cari)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ukuran_font_s_m_l_sesuai_referensi() {
        assert_eq!(size_px(0), (20.0, 27.0, 13.0, 14.0));
        assert_eq!(size_px(1), (28.0, 38.0, 16.0, 20.0));
        assert_eq!(size_px(2), (36.0, 49.0, 19.0, 28.0));
    }
}
