//! Overlay terpusat Tahap 5B: menu aksi, PlaylistPicker, modal edit, konfirmasi.
//!
//! Semua overlay hidup di satu field `Root::overlay`. Backdrop menutup lewat
//! klik atau `Esc` (handler root), jadi tidak ada dua overlay terbuka sekaligus
//! dan tidak perlu state boolean per dialog.
//!
//! Menu klik kanan tampil di koordinat kursor dengan clamping viewport; modal
//! (picker/edit/konfirmasi) tetap di tengah karena butuh fokus keyboard.

use gpui::{
    div, prelude::*, px, Context, Div, FocusHandle, KeyDownEvent, MouseButton, SharedString,
    Stateful, Window,
};

use kaset_core::db;

use crate::model::{ToastKind, TrackRow};
use crate::text_input;
use crate::theme;
use crate::ui;
use crate::{anim, Root};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditField {
    Name,
    Desc,
}

pub enum Overlay {
    PlaylistMenu {
        id: i64,
        name: String,
        /// Koordinat klik (px jendela); di-clamp saat render.
        pos: Option<(f32, f32)>,
    },
    TrackMenu {
        track: TrackRow,
        /// `Some(id)` kalau baris berasal dari tampilan playlist (boleh hapus).
        playlist_id: Option<i64>,
        pos: Option<(f32, f32)>,
    },
    Picker {
        track: TrackRow,
        new_name: String,
        new_caret: text_input::Caret,
        focus: FocusHandle,
        creating: bool,
    },
    EditPlaylist {
        id: i64,
        name: String,
        desc: String,
        mode: String,
        field: EditField,
        name_caret: text_input::Caret,
        desc_caret: text_input::Caret,
        name_focus: FocusHandle,
        desc_focus: FocusHandle,
    },
    ConfirmDelete {
        id: i64,
        name: String,
    },
    ConfirmClearHistory,
    /// Menu ringkas ubah/hapus foto profil (dibuka dari tombol pensil di avatar Profil).
    ProfilePhotoMenu,
    /// Modal ubah nama tampilan profil (dibuka dari tombol pensil di sebelah nama).
    EditProfileName {
        name: String,
        caret: text_input::Caret,
        focus: FocusHandle,
    },
    /// Modal Crop 1:1 interaktif untuk foto profil (lingkaran) & cover playlist (kotak).
    CropImage {
        target: crate::files::CropTarget,
        preview_path: std::path::PathBuf,
        raw_bytes: Vec<u8>,
        img_w: u32,
        img_h: u32,
        zoom: f32,
        pan_x: f32,
        pan_y: f32,
        dragging: bool,
        last_mouse: Option<(f32, f32)>,
    },
    /// Konfirmasi "Bersihkan Non-Musik" untuk playlist YouTube Liked (v1.3.0).
    /// Berisi hasil pindai (pratinjau) supaya pengguna tahu apa yang dihapus.
    BersihLiked {
        playlist_id: i64,
        mode: kaset_core::import::filter_musik::ModeFilter,
        total: usize,
        jumlah: usize,
        /// `(judul, alasan)` beberapa entri pertama.
        contoh: Vec<(String, String)>,
    },
}

pub fn backdrop(cx: &mut Context<Root>) -> Stateful<Div> {
    let mut tint = theme::bg();
    tint.a = 0.82;
    div()
        .id("overlay-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(tint)
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, _window, cx| {
            cx.stop_propagation();
            this.close_overlay(cx);
        }))
}

pub fn card() -> Stateful<Div> {
    div()
        .id("overlay-card")
        .w(px(460.0))
        .max_h(px(520.0))
        .flex()
        .flex_col()
        .gap_3()
        .p_5()
        .rounded(theme::r_micro())
        .bg(theme::panel())
        .border_1()
        .border_color(theme::line_strong())
        .shadow_lg()
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            // Klik di dalam kartu tidak boleh menutup overlay.
            cx.stop_propagation();
        })
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
}

const CONTEXT_MENU_WIDTH: f32 = 216.0;

/// Lapisan menu ter-anchor di koordinat klik, dengan clamping ke viewport.
fn menu_layer(
    konten: Stateful<Div>,
    pos: (f32, f32),
    tinggi: f32,
    window: &Window,
    cx: &mut Context<Root>,
    enabled: bool,
) -> Stateful<Div> {
    let vp = window.viewport_size();
    let max_x = (f32::from(vp.width) - CONTEXT_MENU_WIDTH - 8.0).max(8.0);
    let max_y = (f32::from(vp.height) - tinggi - 8.0).max(8.0);
    let x = pos.0.min(max_x).max(8.0);
    let y = pos.1.min(max_y).max(8.0);

    div()
        .id("overlay-dismiss")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _, _w, cx| {
                cx.stop_propagation();
                this.close_overlay(cx);
            }),
        )
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, _w, cx| {
            cx.stop_propagation();
            this.close_overlay(cx);
        }))
        .child(anim::enter(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(CONTEXT_MENU_WIDTH))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(MouseButton::Right, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    konten
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .w(px(CONTEXT_MENU_WIDTH)),
                ),
            SharedString::from("menu-in"),
            enabled,
            anim::SNAP_MS,
            3.0,
        ))
}

fn context_menu_card(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(CONTEXT_MENU_WIDTH))
        .flex()
        .flex_col()
        .py_1()
        .rounded(theme::r_micro())
        .bg(theme::panel())
        .border_1()
        .border_color(theme::line_strong())
        .shadow_lg()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
}

fn context_header(category: &str, target: &str) -> Div {
    div()
        .px_3()
        .pt_1p5()
        .pb_1p5()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .text_size(theme::ts_label())
                .font_family(theme::font_mono())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(theme::accent_text())
                .child(SharedString::from(category.to_string())),
        )
        .child(
            div()
                .w_full()
                .min_w(px(0.0))
                .text_xs()
                .font_family(theme::font_body())
                .text_color(theme::muted())
                .whitespace_nowrap()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(SharedString::from(target.to_string())),
        )
}

/// Satu baris aksi ringkas di context menu. `danger` memakai warna bahaya.
pub fn menu_item(
    id: impl Into<SharedString>,
    icon_name: &str,
    label: &str,
    danger: bool,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .cursor_pointer()
        .mx_1()
        .px_2()
        .py(px(7.0))
        .rounded(theme::r_micro())
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .text_size(theme::ts_body())
        .font_family(theme::font_body())
        .text_color(if danger {
            theme::danger()
        } else {
            theme::ink()
        })
        .hover(|s| s.bg(theme::panel_2()))
        .child(crate::assets::icon(
            icon_name,
            13.0,
            if danger {
                theme::danger()
            } else {
                theme::muted()
            },
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .whitespace_nowrap()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(SharedString::from(label.to_string())),
        )
}

pub fn render(root: &Root, window: &Window, cx: &mut Context<Root>) -> Stateful<Div> {
    let Some(active) = &root.overlay else {
        return div().id("overlay-empty");
    };

    // Menu klik kanan tampil di posisi kursor, bukan di tengah layar.
    if let Overlay::PlaylistMenu {
        id,
        name,
        pos: Some(p),
    } = active
    {
        return menu_layer(
            render_playlist_menu(root, *id, name, cx),
            *p,
            126.0,
            window,
            cx,
            root.animations_enabled,
        );
    }
    if let Overlay::TrackMenu {
        track,
        playlist_id,
        pos: Some(p),
    } = active
    {
        let status = root.status_offline_track(&track.video_id);
        let tinggi = if playlist_id.is_some() { 266.0 } else { 230.0 };
        return menu_layer(
            render_track_menu(root, track, *playlist_id, status, cx),
            *p,
            tinggi,
            window,
            cx,
            root.animations_enabled,
        );
    }

    let content = match active {
        Overlay::PlaylistMenu { id, name, .. } => render_playlist_menu(root, *id, name, cx),
        Overlay::TrackMenu {
            track, playlist_id, ..
        } => render_track_menu(
            root,
            track,
            *playlist_id,
            root.status_offline_track(&track.video_id),
            cx,
        ),
        Overlay::Picker {
            track,
            new_name,
            new_caret,
            focus,
            creating,
        } => render_picker(root, track, new_name, new_caret, focus, *creating, cx),
        Overlay::EditPlaylist {
            id,
            name,
            desc,
            mode,
            field,
            name_caret,
            desc_caret,
            name_focus,
            desc_focus,
        } => render_edit(
            root,
            EditForm {
                id: *id,
                name,
                desc,
                mode,
                field: *field,
                name_caret,
                desc_caret,
                name_focus,
                desc_focus,
            },
            window,
            cx,
        ),
        Overlay::ConfirmDelete { id, name } => render_confirm_delete(root, *id, name, cx),
        Overlay::ConfirmClearHistory => render_confirm_history(root, cx),
        Overlay::ProfilePhotoMenu => render_profile_photo_menu(root, cx),
        Overlay::EditProfileName { name, caret, focus } => {
            render_edit_profile_name(root, name, caret, focus, window, cx)
        }
        Overlay::CropImage {
            target,
            preview_path,
            img_w,
            img_h,
            zoom,
            pan_x,
            pan_y,
            ..
        } => render_crop_image(
            root,
            target.clone(),
            preview_path,
            *img_w,
            *img_h,
            *zoom,
            *pan_x,
            *pan_y,
            cx,
        ),
        Overlay::BersihLiked {
            playlist_id,
            mode,
            total,
            jumlah,
            contoh,
        } => render_bersih_liked(root, *playlist_id, *mode, *total, *jumlah, contoh, cx),
    };

    backdrop(cx).child(anim::enter(
        div().child(content),
        SharedString::from("overlay-in"),
        root.animations_enabled,
        anim::MODAL_MS,
        4.0,
    ))
}

fn header(title: &str, hint: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xs()
                .font_family(theme::font_mono())
                .text_color(theme::accent_text())
                .child(SharedString::from(title.to_string())),
        )
        .child(
            div()
                .text_xs()
                .font_family(theme::font_mono())
                .text_color(theme::muted())
                .child(SharedString::from(hint.to_string())),
        )
}

fn render_playlist_menu(root: &Root, id: i64, name: &str, cx: &mut Context<Root>) -> Stateful<Div> {
    context_menu_card("playlist-context-menu")
        .child(context_header("PLAYLIST // AKSI", name))
        .child(ui::divider())
        .child(div().pt_1().flex().flex_col().child(ui::tombol_kb(
            menu_item("menu-edit", "settings", "Ubah Detail", false),
            root,
            ui::Lapisan::Modal,
            ui::Ukur::MENU,
            cx,
            move |this, window, cx| this.open_edit_playlist(id, window, cx),
        )))
        .child(div().my_1().child(ui::divider()))
        .child(ui::tombol_kb(
            menu_item("menu-delete", "close", "Hapus Playlist", true),
            root,
            ui::Lapisan::Modal,
            ui::Ukur::MENU,
            cx,
            move |this, _window, cx| this.open_confirm_delete(id, cx),
        ))
}

fn render_track_menu(
    root: &Root,
    track: &TrackRow,
    playlist_id: Option<i64>,
    status: crate::offline_manager::StatusTrack,
    cx: &mut Context<Root>,
) -> Stateful<Div> {
    let t1 = track.clone();
    let t2 = track.clone();
    let t3 = track.clone();
    let artis_menu = track.artist.clone();
    let title = track.title.clone();
    let mut c = context_menu_card("track-context-menu")
        .child(context_header("LAGU // AKSI", &title))
        .child(ui::divider())
        .child(
            div()
                .pt_1()
                .flex()
                .flex_col()
                .child(ui::tombol_kb(
                    menu_item("tm-next", "play", "Putar Berikutnya", false),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::MENU,
                    cx,
                    move |this, _window, cx| {
                        this.enqueue_next(t1.clone(), cx);
                        this.close_overlay(cx);
                    },
                ))
                .child(ui::tombol_kb(
                    menu_item("tm-add", "queue", "Tambah ke Antrean", false),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::MENU,
                    cx,
                    move |this, _window, cx| {
                        this.enqueue_track(t2.clone(), cx);
                        this.close_overlay(cx);
                    },
                ))
                .child(ui::tombol_kb(
                    menu_item("tm-picker", "plus", "Tambah ke Playlist…", false),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::MENU,
                    cx,
                    move |this, window, cx| this.open_picker(t3.clone(), window, cx),
                ))
                .child(ui::tombol_kb(
                    menu_item("tm-artis", "user", "Lihat Artis", false),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::MENU,
                    cx,
                    move |this, _window, cx| {
                        this.close_overlay(cx);
                        this.buka_artis(&artis_menu, cx);
                    },
                )),
        );

    let t_offline = track.clone();
    match status {
        crate::offline_manager::StatusTrack::Mengunduh => {
            c = c.child(ui::tombol_kb(
                menu_item("tm-unduh", "close", "Batalkan Unduhan", false),
                root,
                ui::Lapisan::Modal,
                ui::Ukur::MENU,
                cx,
                move |this, _window, cx| {
                    this.batal_unduh_track(&t_offline, cx);
                    this.close_overlay(cx);
                },
            ));
        }
        crate::offline_manager::StatusTrack::Tersimpan => {
            c = c
                .child(div().my_1().child(ui::divider()))
                .child(ui::tombol_kb(
                    menu_item("tm-unduh", "close", "Hapus Unduhan", true),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::MENU,
                    cx,
                    move |this, _window, cx| {
                        this.hapus_unduhan_track(&t_offline, cx);
                        this.close_overlay(cx);
                    },
                ));
        }
        crate::offline_manager::StatusTrack::Belum => {
            c = c.child(ui::tombol_kb(
                menu_item("tm-unduh", "download", "Unduh Offline", false),
                root,
                ui::Lapisan::Modal,
                ui::Ukur::MENU,
                cx,
                move |this, _window, cx| {
                    this.unduh_track(&t_offline, cx);
                    this.close_overlay(cx);
                },
            ));
        }
    }

    if let Some(pid) = playlist_id {
        let t4 = track.clone();
        if !matches!(status, crate::offline_manager::StatusTrack::Tersimpan) {
            c = c.child(div().my_1().child(ui::divider()));
        }
        c = c.child(ui::tombol_kb(
            menu_item("tm-remove", "close", "Hapus dari Playlist", true),
            root,
            ui::Lapisan::Modal,
            ui::Ukur::MENU,
            cx,
            move |this, _window, cx| {
                this.remove_track_from_playlist(pid, &t4, cx);
                this.close_overlay(cx);
            },
        ));
    }

    c
}

fn render_picker(
    root: &Root,
    track: &TrackRow,
    new_name: &str,
    new_caret: &text_input::Caret,
    focus: &FocusHandle,
    creating: bool,
    cx: &mut Context<Root>,
) -> Stateful<Div> {
    let title = track.title.clone();
    let mut c = card()
        .child(header("TAMBAH KE PLAYLIST", &title))
        .child(ui::divider());

    if root.load.playlists.is_empty() {
        c = c.child(ui::label("Belum ada playlist."));
    }

    for pl in &root.load.playlists {
        let pid = pl.id;
        let t = track.clone();
        let name = pl.name.clone();
        let count = pl.track_count;
        c = c.child(ui::tombol_kb(
            div()
                .id(SharedString::from(format!("pick-{}", pl.id)))
                .cursor_pointer()
                .px_3()
                .py_2()
                .flex()
                .flex_row()
                .justify_between()
                .text_sm()
                .font_family(theme::font_body())
                .text_color(theme::ink())
                .hover(|s| s.bg(theme::panel_2()))
                .child(SharedString::from(name))
                .child(
                    div()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .text_color(theme::muted())
                        .child(SharedString::from(format!("{count} LAGU"))),
                ),
            root,
            ui::Lapisan::Modal,
            // `px_3 py_2`, tanpa border.
            ui::Ukur::Pad {
                x: 12.0,
                y: 8.0,
                border: 0.0,
            },
            cx,
            move |this, _w, cx| this.pick_playlist(pid, &t, cx),
        ));
    }

    c = c.child(ui::divider());

    if creating {
        let f = focus.clone();
        c = c.child(
            div()
                .id("picker-new-input")
                .track_focus(focus)
                .flex()
                .flex_row()
                .items_center()
                .overflow_hidden()
                .cursor_text()
                .px_3()
                .py_2()
                .text_sm()
                .font_family(theme::font_body())
                .bg(theme::bg())
                .border_1()
                .border_color(theme::accent())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, _, window, cx| {
                        f.focus(window);
                        cx.notify();
                    }),
                )
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    this.picker_key(ev, window, cx)
                }))
                .child(crate::bidang_teks::isi(
                    cx.entity(),
                    new_name,
                    *new_caret,
                    true,
                    root.picker_tampil.clone(),
                    "Nama playlist baru…",
                    akses_picker,
                )),
        );
        c = c.child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(ui::tombol_kb(
                    ui::primary("picker-create", "BUAT & TAMBAH"),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::PRIMARY,
                    cx,
                    |this, _w, cx| this.picker_create(cx),
                ))
                .child(ui::tombol_kb(
                    ui::ghost("picker-cancel", "BATAL"),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::GHOST,
                    cx,
                    |this, _w, cx| this.close_overlay(cx),
                )),
        );
    } else {
        c = c.child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(ui::tombol_kb(
                    ui::ghost("picker-new", "+ PLAYLIST BARU"),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::GHOST,
                    cx,
                    |this, window, cx| this.picker_start_new(window, cx),
                ))
                .child(ui::tombol_kb(
                    ui::ghost("picker-close", "TUTUP"),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::GHOST,
                    cx,
                    |this, _w, cx| this.close_overlay(cx),
                )),
        );
    }

    c
}

// Callback dan state input diteruskan terpisah agar pemanggil tetap ringkas.
#[allow(clippy::too_many_arguments)]
fn input_box(
    id: &str,
    value: &str,
    caret: &text_input::Caret,
    placeholder: &'static str,
    focused: bool,
    handle: FocusHandle,
    tampil: std::rc::Rc<crate::bidang_teks::Keadaan>,
    akses: crate::bidang_teks::Akses,
    cx: &mut Context<Root>,
    on_click: impl Fn(&mut Root, &mut gpui::Window, &mut Context<Root>) + 'static,
    on_key: impl Fn(&mut Root, &KeyDownEvent, &mut gpui::Window, &mut Context<Root>) + 'static,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(id.to_string()))
        .track_focus(&handle)
        .cursor_text()
        .min_h(px(36.0))
        .flex()
        .flex_row()
        .items_center()
        .px_3()
        .py_2()
        .text_size(theme::ts_body())
        .font_family(theme::font_body())
        .rounded(theme::r_micro())
        .bg(theme::panel_2())
        .border_1()
        .border_color(if focused {
            theme::accent()
        } else {
            theme::line()
        })
        .overflow_hidden()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                on_click(this, window, cx);
            }),
        )
        .on_key_down(cx.listener(move |this, ev, window, cx| {
            cx.stop_propagation();
            on_key(this, ev, window, cx);
        }))
        .child(crate::bidang_teks::isi(
            cx.entity(),
            value,
            *caret,
            focused,
            tampil,
            placeholder,
            akses,
        ))
}

fn akses_picker(r: &mut Root) -> Option<(&mut String, &mut text_input::Caret)> {
    match r.overlay.as_mut() {
        Some(Overlay::Picker {
            new_name,
            new_caret,
            ..
        }) => Some((new_name, new_caret)),
        _ => None,
    }
}

fn akses_edit_profil_nama(r: &mut Root) -> Option<(&mut String, &mut text_input::Caret)> {
    match r.overlay.as_mut() {
        Some(Overlay::EditProfileName { name, caret, .. }) => Some((name, caret)),
        _ => None,
    }
}

fn akses_edit_nama(r: &mut Root) -> Option<(&mut String, &mut text_input::Caret)> {
    match r.overlay.as_mut() {
        Some(Overlay::EditPlaylist {
            name, name_caret, ..
        }) => Some((name, name_caret)),
        _ => None,
    }
}

fn akses_edit_desc(r: &mut Root) -> Option<(&mut String, &mut text_input::Caret)> {
    match r.overlay.as_mut() {
        Some(Overlay::EditPlaylist {
            desc, desc_caret, ..
        }) => Some((desc, desc_caret)),
        _ => None,
    }
}

/// Tombol pilihan mode cover dengan status aktif. Memakai tombol kecil yang
/// sudah ada supaya tampilan tetap Endfield tanpa komponen baru.
///
/// B6: bisa dijangkau `Tab` dan dijalankan dengan `Enter`/`Spasi`. Klik mouse
/// mengembalikan fokus ke input (lihat `Root::edit_kembalikan_fokus`).
fn mode_chip(
    root: &Root,
    id: &'static str,
    teks: &'static str,
    aktif: bool,
    cx: &mut Context<Root>,
    aksi: impl Fn(&mut Root, &mut Context<Root>) + 'static,
) -> Stateful<Div> {
    let (tombol, ukur) = if aktif {
        (ui::primary(id, teks), ui::Ukur::PRIMARY)
    } else {
        (ui::ghost(id, teks), ui::Ukur::GHOST)
    };
    ui::tombol_kb(
        tombol,
        root,
        ui::Lapisan::Modal,
        ukur,
        cx,
        move |this, window, cx| {
            this.edit_kembalikan_fokus(window);
            aksi(this, cx);
        },
    )
}

/// Simpan pilihan mode cover. Pindah dari `custom` juga menghapus file lama
/// supaya tidak ada cover yatim yang masih tampil di tempat lain.
pub fn set_cover_mode(root: &mut Root, id: i64, mode: &str, cx: &mut Context<Root>) {
    let mode = kaset_core::cover_gen::normalisasi_mode(mode);
    let lama = root
        .load
        .playlists
        .iter()
        .find(|p| p.id == id)
        .and_then(|p| p.cover_path.clone());
    let path = if mode == "custom" { None } else { Some(None) };
    if let Err(e) = db::playlist::update_details(&root.state.db, id, None, None, Some(mode), path) {
        root.show_toast(
            format!("Gagal mengganti mode cover: {e}"),
            ToastKind::Danger,
        );
        cx.notify();
        return;
    }
    if mode != "custom" {
        if let (Some(old), Some(dir)) = (lama, kaset_core::paths::playlist_covers_dir()) {
            kaset_core::playlist_cover::remove(&dir, &old);
        }
    }
    root.load = crate::model::muat_playlist(&root.state);
    root.saved_dirty = true;
    if root.selected_playlist.as_ref().map(|p| p.id) == Some(id) {
        if let Some(row) = root.load.playlists.iter().find(|p| p.id == id).cloned() {
            root.selected_playlist = Some(row);
        }
    }
    if let Some(Overlay::EditPlaylist { mode: m, .. }) = root.overlay.as_mut() {
        *m = mode.to_string();
    }
    root.jadwalkan_auto_sync();
    root.show_toast(
        match mode {
            "generative" => "Cover generatif aktif",
            "custom" => "Pilih file cover",
            _ => "Cover mosaik otomatis",
        },
        ToastKind::Info,
    );
    cx.notify();
}

/// Isi form edit playlist; dikelompokkan agar `render_edit` tidak menerima
/// delapan parameter terpisah.
struct EditForm<'a> {
    id: i64,
    name: &'a str,
    desc: &'a str,
    mode: &'a str,
    field: EditField,
    name_caret: &'a text_input::Caret,
    desc_caret: &'a text_input::Caret,
    name_focus: &'a FocusHandle,
    desc_focus: &'a FocusHandle,
}

fn render_edit(
    root: &Root,
    form: EditForm<'_>,
    window: &Window,
    cx: &mut Context<Root>,
) -> Stateful<Div> {
    let EditForm {
        id,
        name,
        desc,
        mode,
        field,
        name_caret,
        desc_caret,
        name_focus,
        desc_focus,
    } = form;
    // B6: selama mode keyboard (fokus ada di tombol modal) input terakhir tidak lagi
    // disorot lewat `field`; sorotan hanya mengikuti fokus sebenarnya.
    let kb = root.fokus_kb;
    let name_focused = name_focus.is_focused(window)
        || (!kb && !desc_focus.is_focused(window) && field == EditField::Name);
    let desc_focused = desc_focus.is_focused(window)
        || (!kb && !name_focus.is_focused(window) && field == EditField::Desc);
    let nf = name_focus.clone();
    let df = desc_focus.clone();

    card()
        .child(header("UBAH PLAYLIST", "Nama wajib, bio opsional"))
        .child(ui::divider())
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(ui::label("NAMA PLAYLIST"))
                .child(
                    div()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .text_color(theme::muted())
                        .child(SharedString::from(format!("{}/60", name.chars().count()))),
                ),
        )
        .child(input_box(
            "edit-name",
            name,
            name_caret,
            "Nama playlist…",
            name_focused,
            name_focus.clone(),
            root.edit_nama_tampil.clone(),
            akses_edit_nama,
            cx,
            move |this, window, cx| this.edit_focus(EditField::Name, &nf, window, cx),
            |this, ev, window, cx| this.edit_key(EditField::Name, ev, window, cx),
        ))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(ui::label("BIO / DESKRIPSI"))
                .child(
                    div()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .text_color(theme::muted())
                        .child(SharedString::from(format!("{}/180", desc.chars().count()))),
                ),
        )
        .child(input_box(
            "edit-desc",
            desc,
            desc_caret,
            "Tambahkan bio atau deskripsi…",
            desc_focused,
            desc_focus.clone(),
            root.edit_desc_tampil.clone(),
            akses_edit_desc,
            cx,
            move |this, window, cx| this.edit_focus(EditField::Desc, &df, window, cx),
            |this, ev, window, cx| this.edit_key(EditField::Desc, ev, window, cx),
        ))
        .child(ui::divider())
        .child(ui::label("COVER PLAYLIST"))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(mode_chip(
                    root,
                    "edit-mode-auto",
                    "AUTO (MOSAIK)",
                    mode == "auto",
                    cx,
                    move |this, cx| set_cover_mode(this, id, "auto", cx),
                ))
                .child(mode_chip(
                    root,
                    "edit-mode-custom",
                    "CUSTOM (FILE)",
                    mode == "custom",
                    cx,
                    move |this, cx| {
                        set_cover_mode(this, id, "custom", cx);
                        this.pick_playlist_cover(id, cx);
                    },
                ))
                .child(mode_chip(
                    root,
                    "edit-mode-gen",
                    "GENERATIF (POLA)",
                    mode == "generative",
                    cx,
                    move |this, cx| set_cover_mode(this, id, "generative", cx),
                )),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(ui::tombol_kb(
                            ui::ghost("edit-cover-pick", "PILIH COVER"),
                            root,
                            ui::Lapisan::Modal,
                            ui::Ukur::GHOST,
                            cx,
                            move |this, window, cx| {
                                this.edit_kembalikan_fokus(window);
                                this.pick_playlist_cover(id, cx)
                            },
                        ))
                        .child(ui::tombol_kb(
                            ui::ghost("edit-cover-clear", "HAPUS COVER"),
                            root,
                            ui::Lapisan::Modal,
                            ui::Ukur::GHOST,
                            cx,
                            move |this, window, cx| {
                                this.edit_kembalikan_fokus(window);
                                this.hapus_cover_playlist(id, cx)
                            },
                        )),
                )
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .text_xs()
                        .font_family(theme::font_mono())
                        .text_color(theme::muted())
                        .child("PNG/JPG/WEBP · 512x512 · GENERATIF OTOMATIS"),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .pt_2()
                .child(ui::tombol_kb(
                    ui::cta("edit-save", "SIMPAN"),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::CTA,
                    cx,
                    move |this, _window, cx| this.save_edit_playlist(id, cx),
                ))
                .child(ui::tombol_kb(
                    ui::ghost("edit-cancel", "BATAL")
                        .flex_none()
                        .h(px(36.0))
                        .px_4()
                        .py_0()
                        .rounded(px(3.0))
                        .flex()
                        .items_center()
                        .justify_center(),
                    root,
                    ui::Lapisan::Modal,
                    // `px_4 py_0 border_1`, tinggi tetap 36 px.
                    ui::Ukur::Pad {
                        x: 16.0,
                        y: 0.0,
                        border: 1.0,
                    },
                    cx,
                    |this, _window, cx| this.close_overlay(cx),
                )),
        )
}

fn render_confirm_delete(
    root: &Root,
    id: i64,
    name: &str,
    cx: &mut Context<Root>,
) -> Stateful<Div> {
    card()
        .child(header("HAPUS PLAYLIST", name))
        .child(
            div()
                .text_sm()
                .font_family(theme::font_body())
                .text_color(theme::ink())
                .child("Playlist dan daftar lagunya akan dihapus. Lagu tetap ada di library."),
        )
        .child(ui::divider())
        .child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap_2()
                .child(ui::tombol_kb(
                    ui::ghost("del-cancel", "BATAL"),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::GHOST,
                    cx,
                    |this, _w, cx| this.close_overlay(cx),
                ))
                .child(ui::tombol_kb(
                    div()
                        .id("del-confirm")
                        .cursor_pointer()
                        .px_4()
                        .py_1()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .bg(theme::danger())
                        .text_color(theme::accent_ink())
                        .hover(|s| s.opacity(0.85))
                        .child("HAPUS"),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::PRIMARY,
                    cx,
                    move |this, _w, cx| this.delete_playlist(id, cx),
                )),
        )
}

fn render_confirm_history(root: &Root, cx: &mut Context<Root>) -> Stateful<Div> {
    card()
        .child(header(
            "BERSIHKAN RIWAYAT",
            "Semua riwayat putar dan statistik akan dihapus dari perangkat dan cloud",
        ))
        .child(ui::divider())
        .child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap_2()
                .child(ui::tombol_kb(
                    ui::ghost("hist-cancel", "BATAL"),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::GHOST,
                    cx,
                    |this, _w, cx| this.close_overlay(cx),
                ))
                .child(ui::tombol_kb(
                    div()
                        .id("hist-confirm")
                        .cursor_pointer()
                        .px_4()
                        .py_1()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .bg(theme::danger())
                        .text_color(theme::accent_ink())
                        .hover(|s| s.opacity(0.85))
                        .child("HAPUS"),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::PRIMARY,
                    cx,
                    |this, _w, cx| this.clear_history(cx),
                )),
        )
}

fn render_profile_photo_menu(root: &Root, cx: &mut Context<Root>) -> Stateful<Div> {
    let has_custom = root.auth.avatar().is_some();
    let masuk = root.auth.masuk();
    card()
        .child(header(
            "FOTO PROFIL",
            "Pilih foto baru atau hapus foto kustom yang terpasang.",
        ))
        .child(ui::divider())
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    ui::cta(
                        "prof-menu-ganti",
                        if has_custom {
                            "GANTI FOTO"
                        } else {
                            "PILIH FOTO"
                        },
                    )
                    .on_click(cx.listener(|this, _, _w, cx| {
                        this.close_overlay(cx);
                        let gen = crate::auth_sync::auth_gen_sekarang();
                        let uid = this.auth.session.as_ref().map(|s| s.user_id.clone());
                        crate::files::pick_avatar(this.pick_queue.clone(), gen, uid);
                        cx.notify();
                    })),
                )
                .when(has_custom, |el| {
                    el.child(
                        ui::ghost(
                            "prof-menu-hapus",
                            if masuk {
                                "HAPUS FOTO (PAKAI FOTO GOOGLE)"
                            } else {
                                "HAPUS FOTO"
                            },
                        )
                        .on_click(cx.listener(|this, _, _w, cx| {
                            this.close_overlay(cx);
                            this.reset_avatar_google(cx);
                        })),
                    )
                }),
        )
        .child(div().flex().flex_row().justify_end().child(ui::tombol_kb(
            ui::ghost("prof-menu-tutup", "TUTUP"),
            root,
            ui::Lapisan::Modal,
            ui::Ukur::GHOST,
            cx,
            |this, _w, cx| this.close_overlay(cx),
        )))
}

fn render_edit_profile_name(
    root: &Root,
    name: &str,
    caret: &text_input::Caret,
    focus: &FocusHandle,
    window: &Window,
    cx: &mut Context<Root>,
) -> Stateful<Div> {
    let focused = focus.is_focused(window);
    let trimmed = name.trim();
    let valid = !trimmed.is_empty() && trimmed.len() <= 60;
    let nf = focus.clone();
    card()
        .child(header(
            "UBAH NAMA TAMPILAN",
            "Nama ini tampil di Beranda, Profil, Pengaturan, dan saat Mabar.",
        ))
        .child(ui::divider())
        .child(input_box(
            "prof-name-input",
            name,
            caret,
            "Nama tampilan…",
            focused,
            focus.clone(),
            root.edit_nama_tampil.clone(),
            akses_edit_profil_nama,
            cx,
            move |_this, window, cx| {
                nf.focus(window);
                cx.notify();
            },
            |this, ev, _window, cx| this.profile_name_key(ev, cx),
        ))
        .child(
            div()
                .text_xs()
                .font_family(theme::font_mono())
                .text_color(if valid {
                    theme::muted()
                } else {
                    theme::danger()
                })
                .child(if trimmed.is_empty() {
                    "Nama tampilan tidak boleh kosong".to_string()
                } else {
                    format!("{}/60 karakter", trimmed.chars().count())
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap_2()
                .child(ui::tombol_kb(
                    ui::ghost("prof-name-cancel", "BATAL"),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::GHOST,
                    cx,
                    |this, _w, cx| this.close_overlay(cx),
                ))
                .child(ui::cta("prof-name-save", "SIMPAN").on_click(cx.listener(
                    |this, _, _w, cx| {
                        this.save_profile_name(cx);
                    },
                ))),
        )
}

fn clamp_crop_pan(img_w: u32, img_h: u32, zoom: f32, pan_x: f32, pan_y: f32) -> (f32, f32) {
    let vp = 260.0_f32;
    let min_dim = img_w.min(img_h).max(1) as f32;
    let side = min_dim / zoom.clamp(1.0, 4.0);
    let scale = vp / side;
    let disp_w = img_w.max(1) as f32 * scale;
    let disp_h = img_h.max(1) as f32 * scale;
    let max_px = ((disp_w - vp) * 0.5).max(0.0);
    let max_py = ((disp_h - vp) * 0.5).max(0.0);
    (pan_x.clamp(-max_px, max_px), pan_y.clamp(-max_py, max_py))
}

#[allow(clippy::too_many_arguments)]
fn render_crop_image(
    root: &Root,
    target: crate::files::CropTarget,
    preview_path: &std::path::Path,
    img_w: u32,
    img_h: u32,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    cx: &mut Context<Root>,
) -> Stateful<Div> {
    let vp = 260.0_f32;
    let is_avatar = matches!(target, crate::files::CropTarget::Avatar { .. });
    let min_dim = img_w.min(img_h).max(1) as f32;
    let z = zoom.clamp(1.0, 4.0);
    let scale = vp / (min_dim / z);
    let disp_w = img_w.max(1) as f32 * scale;
    let disp_h = img_h.max(1) as f32 * scale;
    let (px_clamped, py_clamped) = clamp_crop_pan(img_w, img_h, z, pan_x, pan_y);
    let left = (vp - disp_w) * 0.5 + px_clamped;
    let top = (vp - disp_h) * 0.5 + py_clamped;
    let zoom_pct = ((z - 1.0) / 3.0).clamp(0.0, 1.0);

    let viewport = div()
        .id("crop-viewport")
        .relative()
        .w(px(vp))
        .h(px(vp))
        .overflow_hidden()
        .bg(gpui::rgb(0x090A0D))
        .border_1()
        .border_color(theme::line_strong())
        .cursor_grab()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &gpui::MouseDownEvent, _w, cx| {
                if let Some(Overlay::CropImage {
                    dragging,
                    last_mouse,
                    ..
                }) = &mut this.overlay
                {
                    *dragging = true;
                    *last_mouse = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                    cx.notify();
                }
            }),
        )
        .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _w, cx| {
            if let Some(Overlay::CropImage {
                dragging: true,
                last_mouse,
                img_w,
                img_h,
                zoom,
                pan_x,
                pan_y,
                ..
            }) = &mut this.overlay
            {
                let cur = (f32::from(ev.position.x), f32::from(ev.position.y));
                if let Some(prev) = *last_mouse {
                    let (nx, ny) = clamp_crop_pan(
                        *img_w,
                        *img_h,
                        *zoom,
                        *pan_x + (cur.0 - prev.0),
                        *pan_y + (cur.1 - prev.1),
                    );
                    *pan_x = nx;
                    *pan_y = ny;
                }
                *last_mouse = Some(cur);
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _w, cx| {
                if let Some(Overlay::CropImage {
                    dragging,
                    last_mouse,
                    ..
                }) = &mut this.overlay
                {
                    *dragging = false;
                    *last_mouse = None;
                    cx.notify();
                }
            }),
        )
        .on_scroll_wheel(cx.listener(|this, ev: &gpui::ScrollWheelEvent, _w, cx| {
            if let Some(Overlay::CropImage {
                img_w,
                img_h,
                zoom,
                pan_x,
                pan_y,
                ..
            }) = &mut this.overlay
            {
                let dy = f32::from(ev.delta.pixel_delta(px(16.0)).y);
                let step = if dy > 0.0 {
                    0.15
                } else if dy < 0.0 {
                    -0.15
                } else {
                    0.0
                };
                if step != 0.0 {
                    *zoom = (*zoom + step).clamp(1.0, 4.0);
                    let (nx, ny) = clamp_crop_pan(*img_w, *img_h, *zoom, *pan_x, *pan_y);
                    *pan_x = nx;
                    *pan_y = ny;
                    cx.notify();
                }
            }
        }))
        .child(
            gpui::img(preview_path.to_path_buf())
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(disp_w))
                .h(px(disp_h))
                .object_fit(gpui::ObjectFit::Fill),
        )
        // Overlay panduan lingkaran (Foto Profil) atau kotak 1:1 (Cover Playlist)
        .child(
            div()
                .absolute()
                .inset_0()
                .border_2()
                .border_color(theme::accent())
                .when(is_avatar, |el| el.rounded_full()),
        );

    let zoom_controls = div()
        .w(px(vp))
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            ui::ghost("crop-zoom-out", "−").on_click(cx.listener(|this, _, _w, cx| {
                if let Some(Overlay::CropImage {
                    img_w,
                    img_h,
                    zoom,
                    pan_x,
                    pan_y,
                    ..
                }) = &mut this.overlay
                {
                    *zoom = (*zoom - 0.25).clamp(1.0, 4.0);
                    let (nx, ny) = clamp_crop_pan(*img_w, *img_h, *zoom, *pan_x, *pan_y);
                    *pan_x = nx;
                    *pan_y = ny;
                    cx.notify();
                }
            })),
        )
        .child(
            div()
                .id("crop-zoom-track")
                .flex_1()
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(theme::panel_3())
                .overflow_hidden()
                .cursor_pointer()
                .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _w, cx| {
                    let _ = ev;
                    if let Some(Overlay::CropImage {
                        img_w,
                        img_h,
                        zoom,
                        pan_x,
                        pan_y,
                        ..
                    }) = &mut this.overlay
                    {
                        *zoom = if *zoom < 3.5 {
                            (*zoom + 0.5).clamp(1.0, 4.0)
                        } else {
                            1.0
                        };
                        let (nx, ny) = clamp_crop_pan(*img_w, *img_h, *zoom, *pan_x, *pan_y);
                        *pan_x = nx;
                        *pan_y = ny;
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(zoom_pct))
                        .bg(theme::accent()),
                ),
        )
        .child(
            ui::ghost("crop-zoom-in", "+").on_click(cx.listener(|this, _, _w, cx| {
                if let Some(Overlay::CropImage {
                    img_w,
                    img_h,
                    zoom,
                    pan_x,
                    pan_y,
                    ..
                }) = &mut this.overlay
                {
                    *zoom = (*zoom + 0.25).clamp(1.0, 4.0);
                    let (nx, ny) = clamp_crop_pan(*img_w, *img_h, *zoom, *pan_x, *pan_y);
                    *pan_x = nx;
                    *pan_y = ny;
                    cx.notify();
                }
            })),
        )
        .child(
            div()
                .w(px(38.0))
                .text_xs()
                .font_family(theme::font_mono())
                .text_color(theme::muted())
                .child(format!("{z:.1}×")),
        );

    card()
        .child(header(
            if is_avatar {
                "CROP FOTO PROFIL 1:1"
            } else {
                "CROP COVER PLAYLIST 1:1"
            },
            "Seret untuk geser posisi · scroll atau tombol −/+ untuk zoom.",
        ))
        .child(ui::divider())
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .child(viewport)
                .child(zoom_controls),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap_2()
                .child(ui::tombol_kb(
                    ui::ghost("crop-cancel", "BATAL"),
                    root,
                    ui::Lapisan::Modal,
                    ui::Ukur::GHOST,
                    cx,
                    |this, _w, cx| this.close_overlay(cx),
                ))
                .child(
                    ui::cta("crop-save", "SIMPAN")
                        .on_click(cx.listener(|this, _, _w, cx| this.terapkan_crop_aktif(cx))),
                ),
        )
}

fn render_bersih_liked(
    root: &Root,
    playlist_id: i64,
    mode: kaset_core::import::filter_musik::ModeFilter,
    total: usize,
    jumlah: usize,
    contoh: &[(String, String)],
    cx: &mut Context<Root>,
) -> Stateful<Div> {
    let mut c = card()
        .child(header(
            "BERSIHKAN NON-MUSIK",
            &format!(
                "{jumlah} dari {total} entri YouTube Liked tertangkap · filter {}",
                mode.label()
            ),
        ))
        .child(ui::divider());
    for (i, (judul, alasan)) in contoh.iter().enumerate() {
        c = c.child(
            div()
                .id(SharedString::from(format!("bersih-ex-{i}")))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_sm()
                        .font_family(theme::font_body())
                        .text_color(theme::ink())
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(SharedString::from(judul.clone())),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .text_color(theme::accent_text())
                        .child(SharedString::from(alasan.to_uppercase())),
                ),
        );
    }
    if jumlah > contoh.len() {
        c = c.child(ui::label(format!(
            "+ {} entri lainnya",
            jumlah - contoh.len()
        )));
    }
    c = c.child(ui::divider()).child(
        div()
            .text_xs()
            .font_family(theme::font_body())
            .text_color(theme::muted())
            .child(
                "Hanya dihapus dari playlist ini, bukan dari akun YouTube. \
                     Bisa diurungkan lewat tombol URUNGKAN atau Ctrl+Z.",
            ),
    );
    c.child(
        div()
            .flex()
            .flex_row()
            .justify_end()
            .gap_2()
            .child(ui::tombol_kb(
                ui::ghost("bersih-batal", "BATAL"),
                root,
                ui::Lapisan::Modal,
                ui::Ukur::GHOST,
                cx,
                |this, _w, cx| this.close_overlay(cx),
            ))
            .child(ui::tombol_kb(
                div()
                    .id("bersih-konfirmasi")
                    .cursor_pointer()
                    .px_4()
                    .py_1()
                    .text_xs()
                    .font_family(theme::font_mono())
                    .bg(theme::danger())
                    .text_color(theme::accent_ink())
                    .hover(|s| s.opacity(0.85))
                    .child(SharedString::from(format!("HAPUS {jumlah} ENTRI"))),
                root,
                ui::Lapisan::Modal,
                ui::Ukur::PRIMARY,
                cx,
                move |this, _w, cx| this.jalankan_bersihkan_liked(playlist_id, mode, cx),
            )),
    )
}

/// Simpan nama/deskripsi playlist (dipanggil dari `Root::save_edit_playlist`).
pub fn simpan_detail(root: &Root, id: i64, name: &str, desc: &str) -> Result<(), String> {
    let desc_opt = if desc.trim().is_empty() {
        None
    } else {
        Some(desc.trim())
    };
    db::playlist::update_details(
        &root.state.db,
        id,
        Some(name.trim()),
        Some(desc_opt),
        None,
        None,
    )
    .map_err(|e| e.to_string())
}
