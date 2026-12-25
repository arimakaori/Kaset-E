//! Sidebar kiri: daftar playlist, form buat/impor, dan pengiriman form-nya.

use std::sync::Arc;

use gpui::{div, prelude::*, px, Context, Div, KeyDownEvent, MouseButton, SharedString, Window};

use kaset_core::{db, import};

use crate::audio::PlaybackStatus;
use crate::model::{muat_playlist, ActiveView, FormOutcome, PlaylistRow, SidebarForm};
use crate::{anim, assets, covers, text_input, theme, ui, Root};

impl Root {
    pub(crate) fn open_form(&mut self, mode: SidebarForm, cx: &mut Context<Self>) {
        tracing::debug!(?mode, "form sidebar dibuka");
        self.form_mode = mode;
        self.form_input.clear();
        self.form_status = None;
        self.form_ok = true;
        self.form_loading = false;
        if let Ok(mut p) = self.form_progress.lock() {
            *p = (0, 0);
        }
        cx.notify();
    }

    fn submit_form(&mut self, cx: &mut Context<Self>) {
        match self.form_mode {
            SidebarForm::None => {}
            SidebarForm::NewPlaylist => {
                let name = self.form_input.trim().to_string();
                if name.is_empty() {
                    self.form_ok = false;
                    self.form_status = Some("Nama playlist belum diisi.".into());
                    cx.notify();
                    return;
                }
                match db::playlist::create(&self.state.db, &name) {
                    Ok(pl) => {
                        tracing::info!(playlist_id = pl.id, name = %pl.name, "playlist dibuat");
                        self.load = muat_playlist(&self.state);
                        self.saved_dirty = true;
                        self.jadwalkan_auto_sync();
                        let row = self.load.playlists.iter().find(|p| p.id == pl.id).cloned();
                        self.form_status = Some(format!("Playlist \"{}\" dibuat.", pl.name));
                        self.form_ok = true;
                        self.form_mode = SidebarForm::None;
                        self.form_input.clear();
                        if let Some(row) = row {
                            self.select_playlist(row, cx);
                        }
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "gagal membuat playlist");
                        self.form_ok = false;
                        self.form_status = Some(format!("Gagal membuat playlist: {e}"));
                    }
                }
                cx.notify();
            }
            SidebarForm::ImportYt => {
                let input = self.form_input.trim().to_string();
                if input.is_empty() {
                    self.form_ok = false;
                    self.form_status = Some("Tempel tautan playlist YouTube dulu.".into());
                    cx.notify();
                    return;
                }
                // Validasi tautan sinkron: cepat, tanpa I/O, pesannya jelas.
                let tautan = match import::tautan::parse(&input) {
                    Ok(t) => t,
                    Err(e) => {
                        self.form_ok = false;
                        self.form_status = Some(format!("{e}"));
                        cx.notify();
                        return;
                    }
                };

                self.form_loading = true;
                self.form_ok = true;
                self.form_status = Some("Mengambil daftar lagu dari YouTube…".into());
                cx.notify();

                let state = Arc::clone(&self.state);
                let slot = Arc::clone(&self.form_result);
                self.rt.spawn(async move {
                    let outcome = async {
                        let hasil = import::ytplaylist::ambil(&tautan.url).await?;
                        if hasil.lagu.is_empty() {
                            return Err(kaset_core::error::AppError::invalid(
                                "playlist itu tidak berisi lagu yang bisa diimpor",
                            ));
                        }
                        let nama = hasil.judul.trim();
                        let nama = if nama.is_empty() {
                            "Playlist YouTube"
                        } else {
                            nama
                        };
                        // Pakai playlist yang namanya sudah ada (impor ulang = gabung,
                        // bukan bikin duplikat dengan nama sama).
                        let target = db::playlist::list(&state.db)
                            .ok()
                            .and_then(|v| v.into_iter().find(|p| p.name.eq_ignore_ascii_case(nama)))
                            .map(|p| p.id);
                        let simpan =
                            db::playlist::impor_lagu(&state.db, target, nama, &hasil.lagu)?;
                        Ok::<_, kaset_core::error::AppError>((
                            simpan.playlist_id,
                            format!(
                                "\"{nama}\" diimpor: {} lagu ({} dobel, {} dilewati).",
                                simpan.ditambahkan,
                                simpan.dobel + hasil.dobel,
                                hasil.dilewati
                            ),
                        ))
                    }
                    .await;

                    let out = match outcome {
                        Ok((id, message)) => {
                            tracing::info!(playlist_id = id, "impor playlist YouTube selesai");
                            FormOutcome {
                                ok: true,
                                message,
                                playlist_id: Some(id),
                            }
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "impor playlist YouTube gagal");
                            FormOutcome {
                                ok: false,
                                message: format!("Impor gagal: {e}"),
                                playlist_id: None,
                            }
                        }
                    };
                    if let Ok(mut g) = slot.lock() {
                        *g = Some(out);
                    }
                });
            }
        }
    }

    fn render_sidebar_form(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let placeholder = match self.form_mode {
            SidebarForm::ImportYt => "Tempel tautan YouTube (Ctrl+V)",
            _ => "Nama playlist baru",
        };
        let focused = self.form_focus.is_focused(window);
        let submit_label = match self.form_mode {
            SidebarForm::ImportYt => "IMPOR",
            _ => "BUAT",
        };

        div()
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .min_w(px(0.0))
            .overflow_hidden()
            .child(
                div()
                    .id("sidebar-form-input")
                    .track_focus(&self.form_focus)
                    .w_full()
                    .h(px(34.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .px_2()
                    .gap_1()
                    .text_xs()
                    .cursor_text()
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
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.form_focus.focus(window);
                            this.form_caret.koreksi(&this.form_input);
                            cx.notify();
                        }),
                    )
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        cx.stop_propagation();
                        use text_input::Aksi;
                        let aksi = text_input::kunci(
                            &mut this.form_input,
                            &mut this.form_caret,
                            &ev.keystroke,
                            400,
                        );
                        match aksi {
                            Aksi::Kirim => this.submit_form(cx),
                            Aksi::Batal => {
                                this.form_mode = SidebarForm::None;
                                this.form_input.clear();
                                this.form_caret = text_input::Caret::default();
                                cx.notify();
                            }
                            Aksi::Salin(t) | Aksi::Potong(t) => {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(t));
                                this.form_ok = true;
                                cx.notify();
                            }
                            Aksi::Tempel => {
                                if let Some(t) = cx.read_from_clipboard().and_then(|i| i.text()) {
                                    text_input::sisip(
                                        &mut this.form_input,
                                        &mut this.form_caret,
                                        t.trim(),
                                        400,
                                    );
                                    this.form_ok = true;
                                }
                                cx.notify();
                            }
                            Aksi::Berubah => {
                                this.form_ok = true;
                                cx.notify();
                            }
                            Aksi::Diam => {
                                let _ = window;
                            }
                        }
                    }))
                    .child(crate::bidang_teks::isi(
                        cx.entity(),
                        &self.form_input,
                        self.form_caret,
                        focused,
                        self.form_tampil.clone(),
                        placeholder,
                        |r| Some((&mut r.form_input, &mut r.form_caret)),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_1()
                    .child(
                        div()
                            .id("sidebar-form-submit")
                            .cursor_pointer()
                            .flex_1()
                            .py_1()
                            .text_xs()
                            .text_center()
                            .bg(theme::accent())
                            .text_color(theme::accent_ink())
                            .on_click(cx.listener(|this, _, _window, cx| this.submit_form(cx)))
                            .child(submit_label),
                    )
                    .child(
                        div()
                            .id("sidebar-form-cancel")
                            .cursor_pointer()
                            .px_2()
                            .py_1()
                            .text_xs()
                            .border_1()
                            .border_color(theme::line())
                            .text_color(theme::muted())
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.form_mode = SidebarForm::None;
                                this.form_input.clear();
                                cx.notify();
                            }))
                            .child("BATAL"),
                    ),
            )
            .when(self.form_mode == SidebarForm::ImportYt, |el| {
                let busy = self.yt_liked_syncing;
                let mode = self.yt_liked_mode;
                el.child(
                    div()
                        .pt_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .id("sidebar-yt-liked-sync")
                                .cursor_pointer()
                                .w_full()
                                .py_1()
                                .px_2()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_center()
                                .border_1()
                                .border_color(theme::accent())
                                .text_color(theme::accent_text())
                                .hover(|s| s.bg(theme::panel_2()))
                                .on_click(cx.listener(|this, _, _w, cx| {
                                    this.mulai_sync_youtube_liked(cx);
                                }))
                                .child(if busy {
                                    "MENYINKRONKAN LIKED…"
                                } else {
                                    "SINKRONKAN YOUTUBE LIKED"
                                }),
                        )
                        .child(
                            div()
                                .id("sidebar-yt-liked-filter")
                                .cursor_pointer()
                                .w_full()
                                .px_2()
                                .py_1()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_center()
                                .border_1()
                                .border_color(if mode.aktif() {
                                    theme::accent()
                                } else {
                                    theme::line()
                                })
                                .text_color(if mode.aktif() {
                                    theme::accent_text()
                                } else {
                                    theme::muted()
                                })
                                .hover(|s| s.bg(theme::panel_2()))
                                .on_click(cx.listener(|this, _, _w, cx| {
                                    this.siklus_filter_yt_liked(cx);
                                }))
                                .child(SharedString::from(format!("FILTER: {}", mode.label()))),
                        ),
                )
            })
    }

    pub(crate) fn render_sidebar(&self, _window: &Window, cx: &mut Context<Self>) -> Div {
        if self.lyrics_open {
            return div().w(px(0.0)).h_full();
        }
        let mut panel = div()
            .w(px(self.sidebar_width))
            .flex_shrink_0()
            .min_w(px(0.0))
            .h_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(theme::panel());

        panel = panel.child(
            div()
                .w_full()
                .min_w(px(0.0))
                .px_3()
                .pt_3()
                .pb_2()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_color(theme::accent_text())
                                .child("KOLEKSI"),
                        )
                        .child(
                            div()
                                .relative()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .id("pl-filter-btn")
                                        .w(px(26.0))
                                        .h(px(26.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(theme::r_micro())
                                        .cursor_pointer()
                                        .when(self.pl_filter_open, |el| el.bg(theme::panel_2()))
                                        .hover(|s| s.bg(theme::panel_2()))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(|this, _, _w, cx| {
                                            this.pl_filter_open = !this.pl_filter_open;
                                            if !this.pl_filter_open {
                                                this.pl_filter.clear();
                                            }
                                            cx.notify();
                                        }))
                                        .child(assets::icon(
                                            "search",
                                            15.0,
                                            if self.pl_filter_open {
                                                theme::accent_text()
                                            } else {
                                                theme::muted()
                                            },
                                        )),
                                )
                                .child(
                                    div()
                                        .id("pl-sort-btn")
                                        .h(px(26.0))
                                        .px_2()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap_1()
                                        .rounded(theme::r_micro())
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme::panel_2()))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(|this, _, _w, cx| {
                                            this.sort_recent = !this.sort_recent;
                                            let _ = db::set_setting(
                                                &this.state.db,
                                                "ui.sidebar_sort_mode",
                                                if this.sort_recent { "terbaru" } else { "az" },
                                            );
                                            this.simpan_preferensi_koleksi();
                                            cx.notify();
                                        }))
                                        .child(assets::icon(
                                            "sort",
                                            13.0,
                                            if self.sort_recent {
                                                theme::accent_text()
                                            } else {
                                                theme::muted()
                                            },
                                        ))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(theme::font_mono())
                                                .text_color(if self.sort_recent {
                                                    theme::accent_text()
                                                } else {
                                                    theme::muted()
                                                })
                                                .child(if self.sort_recent {
                                                    "TERBARU"
                                                } else {
                                                    "A–Z"
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("pl-plus-btn")
                                        .w(px(26.0))
                                        .h(px(26.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(theme::r_micro())
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme::panel_2()))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(|this, _, _w, cx| {
                                            this.create_menu = !this.create_menu;
                                            cx.notify();
                                        }))
                                        .child(assets::icon("plus", 15.0, theme::accent_text())),
                                ),
                        ),
                )
                .when(self.pl_filter_open, |el| {
                    el.child(
                        div()
                            .px_2()
                            .py_1()
                            .flex()
                            .flex_row()
                            .items_center()
                            .overflow_hidden()
                            .cursor_text()
                            .bg(theme::bg())
                            .border_1()
                            .border_color(theme::line())
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .text_sm()
                            .font_family(theme::font_body())
                            .text_color(if self.pl_filter.is_empty() {
                                theme::muted()
                            } else {
                                theme::ink()
                            })
                            .child(crate::bidang_teks::isi(
                                cx.entity(),
                                &self.pl_filter,
                                self.pl_filter_caret,
                                true,
                                self.pl_filter_tampil.clone(),
                                "Filter playlist…",
                                |r| Some((&mut r.pl_filter, &mut r.pl_filter_caret)),
                            )),
                    )
                }),
        );
        panel = panel.child(ui::divider());

        panel = panel.child(ui::divider());

        // Koleksi: favorit + riwayat.
        let fav_active = self.view.is_favorites();
        panel = panel.child(
            div()
                .id("nav-favorites")
                .cursor_pointer()
                .mx_2()
                .min_w(px(0.0))
                .overflow_hidden()
                .px_3()
                .py_2()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .border_l(px(3.0))
                .border_color(if fav_active {
                    theme::accent()
                } else {
                    theme::panel()
                })
                .when(fav_active, |el| el.bg(theme::panel_2()))
                .when(!fav_active, |el| el.hover(|s| s.bg(theme::panel_2())))
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.open_collection(ActiveView::Favorites, cx)
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_sm()
                        .font_family(theme::font_body())
                        .text_color(theme::ink())
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(assets::icon(
                            "heart-filled",
                            13.0,
                            if fav_active {
                                theme::accent_text()
                            } else {
                                theme::heart()
                            },
                        ))
                        .child("FAVORIT"),
                )
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .text_color(theme::muted())
                        .child(SharedString::from(format!("{}", self.fav_ids.len()))),
                ),
        );

        panel = panel.child(ui::divider());

        if self.form_mode != SidebarForm::None {
            panel = panel.child(self.render_sidebar_form(_window, cx));
        }

        if let Some(status) = &self.form_status {
            panel = panel.child(
                div()
                    .px_4()
                    .pb_2()
                    .text_xs()
                    .font_family(theme::font_mono())
                    .text_color(if self.form_ok {
                        theme::muted()
                    } else {
                        theme::danger()
                    })
                    .child(SharedString::from(status.clone())),
            );
        }

        if self.form_loading {
            panel = panel.child(
                div()
                    .px_4()
                    .pb_2()
                    .text_xs()
                    .font_family(theme::font_mono())
                    .text_color(theme::accent_text())
                    .child("BEKERJA…"),
            );
        }

        panel = panel.child(div().px_4().pt_2().pb_1().child(ui::label(format!(
            "PLAYLIST // {}",
            self.load.playlists.len()
        ))));

        match &self.load.error {
            Some(err) => panel.child(
                div()
                    .p_4()
                    .text_xs()
                    .text_color(theme::danger())
                    .child(SharedString::from(format!("Gagal membaca database: {err}"))),
            ),
            None => {
                if self.load.playlists.is_empty() {
                    panel.child(ui::empty_state(
                        "BELUM ADA PLAYLIST",
                        "Buat playlist baru atau impor dari YouTube.",
                    ))
                } else {
                    let selected_id = if self.view.is_playlist() {
                        self.selected_playlist.as_ref().map(|p| p.id)
                    } else {
                        None
                    };
                    let mut list = div()
                        .id("playlist-list")
                        .flex_1()
                        .min_h(px(0.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .pb_2();

                    let mut daftar: Vec<PlaylistRow> = self
                        .load
                        .playlists
                        .iter()
                        .filter(|p| {
                            self.pl_filter.is_empty()
                                || p.name
                                    .to_lowercase()
                                    .contains(&self.pl_filter.to_lowercase())
                        })
                        .cloned()
                        .collect();
                    if self.sort_recent {
                        daftar.sort_by(|a, b| {
                            let la = self.last_played.get(&a.id).copied().unwrap_or(0);
                            let lb = self.last_played.get(&b.id).copied().unwrap_or(0);
                            lb.cmp(&la).then_with(|| b.id.cmp(&a.id))
                        });
                    } else {
                        daftar.sort_by_key(|a| a.name.to_lowercase());
                    }

                    for pl in &daftar {
                        let is_selected = selected_id == Some(pl.id);
                        let is_source = self.playing_source == Some(pl.id);
                        let source_playing =
                            is_source && matches!(self.audio_snap.status, PlaybackStatus::Playing);
                        let is_yt_liked = pl.source_id.as_deref() == Some("youtube:LL");
                        let pl_clone = pl.clone();
                        let pl_menu = pl.clone();
                        let pl_menu2 = pl.clone();

                        list = list.child(
                            div()
                                .id(SharedString::from(format!("pl-{}", pl.id)))
                                .mx_2()
                                .mb_0p5()
                                .relative()
                                .flex()
                                .flex_row()
                                .items_center()
                                .rounded(theme::r_micro())
                                .border_1()
                                .border_color(if is_selected {
                                    theme::line_strong()
                                } else {
                                    gpui::transparent_black()
                                })
                                .when(is_selected, |el| el.bg(theme::panel_2()))
                                .when(!is_selected, |el| {
                                    el.hover(|s| s.bg(theme::panel_2()).border_color(theme::line()))
                                })
                                .when(is_selected || source_playing, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .left(px(0.0))
                                            .top(px(7.0))
                                            .bottom(px(7.0))
                                            .w(px(3.0))
                                            .rounded(px(2.0))
                                            .bg(theme::accent()),
                                    )
                                })
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(
                                        move |this, ev: &gpui::MouseDownEvent, _window, cx| {
                                            let pos = (
                                                f32::from(ev.position.x),
                                                f32::from(ev.position.y),
                                            );
                                            this.open_playlist_menu_at(&pl_menu, pos, cx)
                                        },
                                    ),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("pl-open-{}", pl.id)))
                                        .cursor_pointer()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .pl_3()
                                        .pr_1p5()
                                        .py_1p5()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2p5()
                                        .on_click(cx.listener(move |this, _, _window, cx| {
                                            this.select_playlist(pl_clone.clone(), cx);
                                        }))
                                        .child(
                                            div()
                                                .flex_none()
                                                .rounded(theme::r_micro())
                                                .overflow_hidden()
                                                .border_1()
                                                .border_color(theme::line())
                                                .child(covers::playlist_cover(
                                                    34.0,
                                                    pl.id,
                                                    &pl.name,
                                                    pl.cover_path.as_deref(),
                                                    &pl.cover_ids,
                                                    &pl.cover_mode,
                                                    &self.covers,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .line_clamp(1)
                                                .text_sm()
                                                .font_family(theme::font_body())
                                                .font_weight(if is_selected {
                                                    gpui::FontWeight::SEMIBOLD
                                                } else {
                                                    gpui::FontWeight::NORMAL
                                                })
                                                .text_color(theme::ink())
                                                .child(SharedString::from(pl.name.clone())),
                                        )
                                        .when(is_yt_liked, |el| {
                                            el.child(
                                                div()
                                                    .flex_none()
                                                    .px_1()
                                                    .py(px(1.0))
                                                    .rounded(px(3.0))
                                                    .bg(theme::accent_soft())
                                                    .border_1()
                                                    .border_color(theme::line_strong())
                                                    .text_size(theme::ts_label())
                                                    .font_family(theme::font_mono())
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .text_color(theme::accent_text())
                                                    .child("YT"),
                                            )
                                        })
                                        .when(is_source, |el| {
                                            el.child(anim::equalizer_bars(
                                                self.anim_phase,
                                                source_playing && self.animations_enabled,
                                                theme::accent(),
                                            ))
                                        })
                                        .child(
                                            div()
                                                .flex_none()
                                                .px_1p5()
                                                .py(px(1.0))
                                                .rounded(theme::r_micro())
                                                .bg(theme::bg())
                                                .border_1()
                                                .border_color(theme::line())
                                                .text_size(theme::ts_label())
                                                .font_family(theme::font_mono())
                                                .text_color(if is_selected || is_source {
                                                    theme::accent_text()
                                                } else {
                                                    theme::muted()
                                                })
                                                .child(SharedString::from(format!(
                                                    "{}",
                                                    pl.track_count
                                                ))),
                                        ),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("pl-menu-{}", pl.id)))
                                        .cursor_pointer()
                                        .flex_none()
                                        .w(px(22.0))
                                        .h(px(24.0))
                                        .mr_1()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(theme::r_micro())
                                        .text_xs()
                                        .font_family(theme::font_mono())
                                        .text_color(theme::muted())
                                        .hover(|s| s.bg(theme::panel_3()).text_color(theme::ink()))
                                        .on_click(cx.listener(
                                            move |this, ev: &gpui::ClickEvent, _window, cx| {
                                                let pos = match ev {
                                                    gpui::ClickEvent::Mouse(m) => (
                                                        f32::from(m.down.position.x),
                                                        f32::from(m.down.position.y),
                                                    ),
                                                    gpui::ClickEvent::Keyboard(_) => (24.0, 96.0),
                                                };
                                                this.open_playlist_menu_at(&pl_menu2, pos, cx)
                                            },
                                        ))
                                        .child(assets::icon("more", 14.0, theme::muted())),
                                ),
                        );
                    }
                    panel.child(list)
                }
            }
        }
        .child(ui::divider())
        .child(
            div()
                .px_4()
                .py_2()
                .text_xs()
                .font_family(theme::font_mono())
                .text_color(theme::muted())
                .child(SharedString::from(format!(
                    "{} PLAYLIST · {} FAV",
                    self.load.playlists.len(),
                    self.fav_ids.len()
                ))),
        )
    }
}
