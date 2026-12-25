//! Compact Mini-Player (v1.3.0 Batch 3): jendela diperkecil jadi satu dek
//! ringkas berisi cover, judul, transport, favorit, dan progress bar.
//!
//! Masuk: tombol MODE MINI di player bar atau `Ctrl+M`. Keluar: `Esc`,
//! `Ctrl+M`, atau tombol PERLUAS; ukuran jendela sebelumnya dipulihkan.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    div, prelude::*, px, size, AnyElement, Bounds, Context, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, SharedString, Size, Window,
};

use crate::audio::PlaybackStatus;
use crate::{assets, covers, theme, ui, Root};

/// Ukuran isi jendela mini (px logis).
const LEBAR: f32 = 420.0;
const TINGGI: f32 = 128.0;
const COVER: f32 = 72.0;

/// Keadaan jendela sebelum masuk mode mini.
pub(crate) struct ModeMini {
    ukuran: Size<Pixels>,
    maximized: bool,
    fullscreen: bool,
    /// Jendela mini "selalu di atas" (Windows).
    di_atas: bool,
    /// Kotak jendela normal dalam piksel layar, untuk memulihkan posisi (Windows).
    kotak: Rc<Cell<Option<Kotak>>>,
    /// `false` = sudah keluar; tugas jendela yang masih tertunda harus batal.
    aktif: Rc<Cell<bool>>,
    /// Posisi progress bar (diisi saat prepaint) untuk klik-seek.
    rel: Rc<Cell<Bounds<Pixels>>>,
}

/// x, y, lebar, tinggi.
type Kotak = [i32; 4];

fn waktu(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Panggilan Win32 untuk hal yang tidak disediakan GPUI 0.2.2 (restore dari
/// maximize, posisi, selalu-di-atas). Semuanya dipanggil dari task foreground
/// di luar `update`, supaya `WM_SIZE` yang menyusul tidak menabrak GPUI.
#[cfg(target_os = "windows")]
mod jendela {
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, IsZoomed, SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE,
    };

    pub(super) fn gagang(window: &Window) -> Option<isize> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
            _ => None,
        }
    }

    pub(super) fn pulihkan_dari_maximize(hwnd: isize) {
        let h = hwnd as HWND;
        unsafe {
            if IsZoomed(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
        }
    }

    pub(super) fn kotak(hwnd: isize) -> Option<super::Kotak> {
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let ok = unsafe { GetWindowRect(hwnd as HWND, &mut r) };
        (ok != 0).then_some([r.left, r.top, r.right - r.left, r.bottom - r.top])
    }

    pub(super) fn pasang_kotak(hwnd: isize, k: super::Kotak) {
        unsafe {
            SetWindowPos(
                hwnd as HWND,
                std::ptr::null_mut(),
                k[0],
                k[1],
                k[2],
                k[3],
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub(super) fn selalu_di_atas(hwnd: isize, aktif: bool) {
        let posisi = if aktif { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            SetWindowPos(
                hwnd as HWND,
                posisi,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod jendela {
    use gpui::Window;

    pub(super) fn gagang(_window: &Window) -> Option<isize> {
        None
    }
    pub(super) fn pulihkan_dari_maximize(_hwnd: isize) {}
    pub(super) fn kotak(_hwnd: isize) -> Option<super::Kotak> {
        None
    }
    pub(super) fn pasang_kotak(_hwnd: isize, _k: super::Kotak) {}
    pub(super) fn selalu_di_atas(_hwnd: isize, _aktif: bool) {}
}

/// Jeda agar operasi jendela GPUI yang tertunda (fullscreen/resize) selesai.
const JEDA_JENDELA: Duration = Duration::from_millis(80);

impl Root {
    pub(crate) fn masuk_mini(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mini.is_some() {
            return;
        }
        self.lepas_mouse(cx);
        self.profile_menu = false;
        self.create_menu = false;
        self.sort_menu_open = false;
        self.sleep_menu_open = false;

        let fullscreen = window.is_fullscreen();
        let maximized = window.is_maximized();
        // `window_bounds` memberi ukuran *normal* walau sedang maximize/fullscreen.
        let ukuran = window.window_bounds().get_bounds().size;
        let kotak: Rc<Cell<Option<Kotak>>> = Rc::default();
        let aktif = Rc::new(Cell::new(true));
        self.mini = Some(ModeMini {
            ukuran,
            maximized,
            fullscreen,
            di_atas: true,
            kotak: Rc::clone(&kotak),
            aktif: Rc::clone(&aktif),
            rel: Rc::default(),
        });
        if self.mini_lyrics && matches!(self.lyrics_state, crate::lyrics::LyricsState::Idle) {
            if let Some(track) = self.selected_track.clone() {
                self.muat_lirik_lokal(&track, cx);
            }
        }
        if fullscreen {
            window.toggle_fullscreen();
        }
        let hwnd = jendela::gagang(window);
        cx.spawn_in(window, async move |_, cx| {
            if fullscreen || maximized {
                cx.background_executor().timer(JEDA_JENDELA).await;
            }
            if !aktif.get() {
                return;
            }
            if let Some(h) = hwnd {
                jendela::pulihkan_dari_maximize(h);
                kotak.set(jendela::kotak(h));
            }
            let _ = cx.update(|window, _| window.resize(size(px(LEBAR), px(TINGGI))));
            if let Some(h) = hwnd {
                jendela::selalu_di_atas(h, true);
            }
        })
        .detach();
        self.root_focus.focus(window);
        cx.notify();
    }

    pub(crate) fn keluar_mini(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mini) = self.mini.take() else {
            return;
        };
        mini.aktif.set(false);
        let hwnd = jendela::gagang(window);
        let (ukuran, maximized, fullscreen) = (mini.ukuran, mini.maximized, mini.fullscreen);
        let kotak = mini.kotak.get();
        cx.spawn_in(window, async move |this, cx| {
            // Sudah masuk mode mini lagi: biarkan jendelanya.
            let batal = |this: &gpui::WeakEntity<Root>, cx: &mut gpui::AsyncWindowContext| {
                this.read_with(cx, |root, _| root.mini.is_some())
                    .unwrap_or(true)
            };
            if batal(&this, cx) {
                return;
            }
            let mut dipulihkan = false;
            if let Some(h) = hwnd {
                jendela::selalu_di_atas(h, false);
                jendela::pulihkan_dari_maximize(h);
                if let Some(k) = kotak {
                    jendela::pasang_kotak(h, k);
                    dipulihkan = true;
                }
            }
            if !dipulihkan {
                let _ = cx.update(|window, _| window.resize(ukuran));
            }
            if !(maximized || fullscreen) {
                return;
            }
            // Maximize/fullscreen sesudah ukuran normal terpasang, supaya ukuran
            // normal jendela tidak tertinggal di ukuran mini.
            cx.background_executor().timer(JEDA_JENDELA).await;
            if batal(&this, cx) {
                return;
            }
            let _ = cx.update(|window, _| {
                if fullscreen {
                    if !window.is_fullscreen() {
                        window.toggle_fullscreen();
                    }
                } else if !window.is_maximized() {
                    window.zoom_window();
                }
            });
        })
        .detach();
        self.root_focus.focus(window);
        cx.notify();
    }

    fn toggle_pin_mini(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mini) = self.mini.as_mut() else {
            return;
        };
        mini.di_atas = !mini.di_atas;
        let di_atas = mini.di_atas;
        if let Some(h) = jendela::gagang(window) {
            cx.spawn(async move |_, _| jendela::selalu_di_atas(h, di_atas))
                .detach();
        }
        cx.notify();
    }

    /// Nyalakan/matikan strip lirik mini; pilihan disimpan permanen.
    fn toggle_mini_lyrics(&mut self, cx: &mut Context<Self>) {
        if self.mini.is_none() {
            return;
        }
        self.mini_lyrics = !self.mini_lyrics;
        let _ = kaset_core::db::set_setting(
            &self.state.db,
            "mini.lyrics",
            if self.mini_lyrics { "1" } else { "0" },
        );
        if self.mini_lyrics && matches!(self.lyrics_state, crate::lyrics::LyricsState::Idle) {
            if let Some(track) = self.selected_track.clone() {
                self.muat_lirik_lokal(&track, cx);
            }
        }
        cx.notify();
    }

    /// Shortcut saat mode mini aktif (subset shortcut global).
    pub(crate) fn tombol_mini(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &ev.keystroke;
        let m = &ks.modifiers;
        if ks.key == "escape" || (m.control && ks.key == "m") {
            self.keluar_mini(window, cx);
            return;
        }
        if m.shift && ks.key == "left" {
            self.tekan_prev(cx);
            return;
        }
        if m.shift && ks.key == "right" {
            self.tekan_next(cx);
            return;
        }
        if m.control || m.alt || m.platform {
            return;
        }
        match ks.key.as_str() {
            // Ditahan (key repeat) tidak boleh men-toggle berulang.
            "space" if !ev.is_held => self.tekan_putar(cx),
            "left" => self.seek_delta(-5000, cx),
            "right" => self.seek_delta(5000, cx),
            "up" => self.nudge_volume(0.05, cx),
            "down" => self.nudge_volume(-0.05, cx),
            "m" => self.toggle_mute(cx),
            _ => {}
        }
    }
}

/// Tombol ikon kotak yang ikut urutan `Tab`.
#[allow(clippy::too_many_arguments)]
fn tombol(
    id: &'static str,
    ikon: &'static str,
    warna: gpui::Hsla,
    utama: bool,
    root: &Root,
    cx: &mut Context<Root>,
    aksi: fn(&mut Root, &mut Window, &mut Context<Root>),
) -> gpui::Stateful<gpui::Div> {
    let el = div()
        .id(id)
        .flex_none()
        .w(px(if utama { 36.0 } else { 32.0 }))
        .h(px(32.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::r_micro())
        .cursor_pointer()
        .when(utama, |el| el.bg(theme::accent()).hover(|s| s.opacity(0.9)))
        .when(!utama, |el| el.hover(|s| s.bg(theme::panel_2())))
        .child(assets::icon(ikon, 17.0, warna));
    ui::tombol_kb(el, root, ui::Lapisan::Dasar, ui::Ukur::Tetap, cx, aksi)
}

/// Strip lirik dua baris untuk mini-player: baris aktif + baris berikutnya.
///
/// Menghormati pengaturan lirik yang ada: AKSARA (teks asli/latin), LATIN
/// (romanisasi inline di baris aktif), TERJEMAH (baris terjemahan aktif
/// menggantikan pratinjau baris berikutnya), dan offset sinkronisasi.
/// Hanya membaca state lirik yang sudah dimuat; tidak memicu request.
fn render_lirik(root: &Root) -> gpui::Div {
    use kaset_core::i18n::Kunci;
    use kaset_core::lyrics::lrc::ParsedLyrics;

    let dasar = div()
        .flex_none()
        .w_full()
        .h(px(32.0))
        .min_w(px(0.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(2.0));

    let placeholder = |teks: &'static str| {
        div()
            .flex()
            .items_center()
            .min_w(px(0.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .line_clamp(1)
            .text_size(theme::ts_body())
            .line_height(px(15.0))
            .font_family(theme::font_body())
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme::muted())
            .child(SharedString::from(teks))
    };

    let parsed: &ParsedLyrics = match &root.lyrics_state {
        crate::lyrics::LyricsState::Ready(p) => p,
        crate::lyrics::LyricsState::Loading => {
            return dasar.child(placeholder(root.t(Kunci::Memuat)))
        }
        _ => return dasar.child(placeholder(root.t(Kunci::LirikMiniKosong))),
    };

    let compact = parsed.compact_lines(root.audio_snap.position_ms as i64, root.lyrics_offset);
    if compact.active.is_none() && compact.next.is_none() {
        return dasar.child(placeholder(root.t(Kunci::LirikMiniKosong)));
    }

    // Teks utama mengikuti AKSARA/LATIN seperti tampilan lirik lain.
    let teks_baris = |idx: usize| -> (String, Option<String>) {
        let line = &parsed.lines[idx];
        let roman: Option<String> = if root.lyrics_roman {
            root.lyrics_roman_lines
                .get(idx)
                .cloned()
                .flatten()
                .or_else(|| line.romanized.clone())
        } else {
            None
        };
        let utama = if root.lyrics_aksara {
            line.text.clone()
        } else {
            roman.clone().unwrap_or_else(|| line.text.clone())
        };
        let roman_inline = if root.lyrics_aksara {
            roman.filter(|r| !r.trim().is_empty() && r.as_str() != line.text.as_str())
        } else {
            None
        };
        (utama, roman_inline)
    };

    let (teks_aktif, roman_aktif, ada_aktif) = match compact.active {
        Some(idx) => {
            let (utama, roman) = teks_baris(idx);
            (utama, roman, true)
        }
        None => ("♪".to_string(), None, false),
    };

    let terjemah_aktif = compact.active.and_then(|idx| {
        if root.lyrics_trans {
            root.lyrics_trans_lines
                .get(idx)
                .cloned()
                .flatten()
                .filter(|t| !t.trim().is_empty())
        } else {
            None
        }
    });

    let mut baris_aktif = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .min_w(px(0.0))
        .overflow_hidden()
        .child(
            div()
                .min_w(px(0.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .line_clamp(1)
                .text_size(theme::ts_body())
                .line_height(px(15.0))
                .font_family(theme::font_body())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(if ada_aktif {
                    theme::ink()
                } else {
                    theme::muted()
                })
                .child(SharedString::from(teks_aktif)),
        );
    if let Some(roman) = roman_aktif {
        baris_aktif = baris_aktif.child(
            div()
                .min_w(px(0.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .line_clamp(1)
                .text_size(theme::ts_label())
                .line_height(px(15.0))
                .font_family(theme::font_mono())
                .text_color(theme::muted())
                .child(SharedString::from(roman)),
        );
    }

    let teks_kedua = terjemah_aktif.or_else(|| compact.next.map(|idx| teks_baris(idx).0));
    let mut strip = dasar.child(baris_aktif);
    if let Some(teks) = teks_kedua {
        strip = strip.child(
            div()
                .min_w(px(0.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .line_clamp(1)
                .text_size(theme::ts_meta())
                .line_height(px(14.0))
                .font_family(theme::font_body())
                .text_color(theme::muted())
                .child(SharedString::from(teks)),
        );
    }
    strip
}

pub(crate) fn render(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let Some(mini) = root.mini.as_ref() else {
        return div().into_any_element();
    };
    let lirik_on = root.mini_lyrics;
    let ukuran_sampul = if lirik_on { 64.0 } else { COVER };
    let memutar = matches!(root.audio_snap.status, PlaybackStatus::Playing);
    let lagu = root.selected_track.as_ref();
    let total = lagu.and_then(|t| t.duration_ms).unwrap_or(0);
    let posisi = match total {
        0 => root.audio_snap.position_ms,
        t => root.audio_snap.position_ms.min(t),
    };
    let frac = if total > 0 {
        (posisi as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let judul = lagu.map_or_else(|| "Belum ada lagu".to_string(), |t| t.title.clone());
    let artis = match &root.audio_snap.status {
        PlaybackStatus::Error(_) => "GAGAL MEMUTAR".to_string(),
        _ if root.resolving_track_id.is_some() => "MEMUAT…".to_string(),
        _ => lagu.map_or_else(
            || "Pilih lagu untuk mulai".to_string(),
            |t| t.artist.clone(),
        ),
    };
    let favorit = lagu.is_some_and(|t| root.fav_ids.contains(&t.video_id));

    let sampul = div()
        .flex_none()
        .w(px(ukuran_sampul))
        .h(px(ukuran_sampul))
        .border_1()
        .border_color(theme::line_strong())
        .overflow_hidden()
        .map(|el| match lagu {
            Some(t) => el.child(covers::art(
                ukuran_sampul,
                &t.video_id,
                &t.title,
                &root.covers,
            )),
            None => el.bg(theme::panel_2()),
        });

    let nama_artis = ui::tombol_kb(
        div()
            .id("mini-artis")
            .cursor_pointer()
            .min_w(px(0.0))
            .text_size(theme::ts_label())
            .font_family(theme::font_body())
            .text_color(theme::muted())
            .whitespace_nowrap()
            .overflow_hidden()
            .hover(|s| s.text_color(theme::accent_text()))
            .child(SharedString::from(artis)),
        root,
        ui::Lapisan::Dasar,
        ui::Ukur::Pad {
            x: 0.0,
            y: 0.0,
            border: 0.0,
        },
        cx,
        |this, window, cx| {
            if let Some(t) = this.selected_track.clone() {
                this.keluar_mini(window, cx);
                this.buka_artis(&t.artist, cx);
            }
        },
    );

    let kontrol = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(tombol(
            "mini-prev",
            "prev",
            theme::ink(),
            false,
            root,
            cx,
            |this, _w, cx| this.tekan_prev(cx),
        ))
        .child(tombol(
            "mini-play",
            if memutar { "pause" } else { "play" },
            theme::accent_ink(),
            true,
            root,
            cx,
            |this, _w, cx| this.tekan_putar(cx),
        ))
        .child(tombol(
            "mini-next",
            "next",
            theme::ink(),
            false,
            root,
            cx,
            |this, _w, cx| this.tekan_next(cx),
        ))
        .child(tombol(
            "mini-fav",
            if favorit { "heart-filled" } else { "heart" },
            if favorit {
                theme::heart()
            } else {
                theme::muted()
            },
            false,
            root,
            cx,
            |this, _w, cx| {
                if let Some(t) = this.selected_track.clone() {
                    this.toggle_favorite(&t, cx);
                }
            },
        ))
        .child(
            tombol(
                "mini-lyrics",
                "lyrics",
                if root.mini_lyrics {
                    theme::accent_text()
                } else {
                    theme::muted()
                },
                false,
                root,
                cx,
                |this, _w, cx| this.toggle_mini_lyrics(cx),
            )
            .tooltip(ui::tip(
                root.t(if root.mini_lyrics {
                    kaset_core::i18n::Kunci::LirikMiniSembunyi
                } else {
                    kaset_core::i18n::Kunci::LirikMiniTampil
                }),
                None,
            )),
        )
        .child(div().flex_1())
        .when(cfg!(target_os = "windows"), |el| {
            el.child(tombol(
                "mini-pin",
                "pin",
                if mini.di_atas {
                    theme::accent_text()
                } else {
                    theme::muted()
                },
                false,
                root,
                cx,
                |this, window, cx| this.toggle_pin_mini(window, cx),
            ))
        })
        .child(tombol(
            "mini-expand",
            "expand",
            theme::muted(),
            false,
            root,
            cx,
            |this, window, cx| this.keluar_mini(window, cx),
        ));

    let info = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .justify_between()
        .h(px(ukuran_sampul))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_col()
                .min_w(px(0.0))
                .overflow_hidden()
                .child(
                    div()
                        .text_size(theme::ts_body())
                        .font_family(theme::font_body())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::ink())
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .line_clamp(1)
                        .child(SharedString::from(judul)),
                )
                .child(div().flex().flex_row().min_w(px(0.0)).child(nama_artis)),
        )
        .child(kontrol);

    let teks_waktu = |teks: String| {
        div()
            .flex_none()
            .text_size(theme::ts_label())
            .font_family(theme::font_mono())
            .text_color(theme::muted())
            .child(SharedString::from(teks))
    };
    let slot = Rc::clone(&mini.rel);
    let slot_klik = Rc::clone(&mini.rel);
    let progres = div()
        .flex_1()
        .h(px(14.0))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_children_prepainted(move |b, _w, _cx| {
            if let Some(r) = b.first() {
                slot.set(*r);
            }
        })
        .id("mini-seek")
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                let f = crate::player_bar::frac_di(slot_klik.get(), ev.position);
                this.seek_fraction(f, cx);
            }),
        )
        .child(
            div()
                .w_full()
                .h(px(4.0))
                .bg(theme::seg_empty())
                .child(div().h_full().w(gpui::relative(frac)).bg(theme::seg_fill())),
        );

    let baris_atas = div()
        .flex()
        .flex_row()
        .gap_3()
        .items_center()
        .child(sampul)
        .child(info);
    let baris_waktu = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(teks_waktu(waktu(posisi)))
        .child(progres)
        .child(teks_waktu(if total > 0 {
            waktu(total)
        } else {
            "--:--".into()
        }));

    let (pad_x, pad_y, jarak) = if lirik_on {
        (12.0, 3.0, 3.0)
    } else {
        (12.0, 12.0, 8.0)
    };
    let mut dek = div()
        .flex_1()
        .flex()
        .flex_col()
        .justify_between()
        .px(px(pad_x))
        .py(px(pad_y))
        .gap(px(jarak))
        .bg(theme::panel())
        .border_t_2()
        .border_color(theme::accent())
        .child(baris_atas);
    if lirik_on {
        dek = dek.child(render_lirik(root));
    }
    dek.child(baris_waktu).into_any_element()
}
