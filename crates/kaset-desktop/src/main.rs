#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

//! Kaset Desktop — UI native GPUI (Tahap 1B: Playlist, uniform_list & Audio Native).

mod anim;
mod appdata;
mod artist_view;
mod assets;
mod audio;
mod audio_panel;
mod auth_sync;
mod bidang_teks;
mod border_draw;
mod border_geom;
mod border_spec;
mod covers;
mod dialogs;
mod discord_rpc;
mod dsp_source;
mod file_picks;
mod files;
mod home_view;
mod import_dialog;
mod init;
mod kaset_deck;
mod kaset_mode;
mod keybindings;
mod library_view;
mod liked_filter;
mod lyrics;
mod lyrics_fullscreen;
mod lyrics_view;
mod media_controls;
mod mini_player;
mod mix_dialog;
mod model;
mod navigation;
mod offline_manager;
mod offline_ops;
mod os_integration;
mod otp_dialog;
mod overlay;
mod panel_actions;
mod perangkat;
#[cfg(target_os = "windows")]
mod platform;
mod playback;
mod player_bar;
mod playlist_ops;
mod pointer;
mod posisi;
mod preferences;
mod queue_panel;
mod quote_dialog;
mod right_panel;
mod scrollbar;
mod search_dropdown;
mod search_view;
mod seasonal_ui;
mod settings_view;
mod sidebar;
mod sleep_timer;
mod stats_view;
mod streaming;
mod text_input;
mod theme;
mod titlebar;
mod toasts;
mod top_bar;
mod track_list;
mod transisi;
mod ui;
mod ulang;
mod updater;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{
    deferred, div, prelude::*, px, size, App, Application, Bounds, Context, Div, FocusHandle,
    KeyDownEvent, MouseButton, ScrollHandle, SharedString, Window, WindowBounds, WindowOptions,
};

use kaset_core::import;
use kaset_core::models::RepeatMode;
use kaset_core::state::AppState;

use crate::audio::{AudioEngine, AudioSnapshot};
use crate::file_picks::jalankan_impor_csv;
use crate::model::{
    muat_playlist, ActiveView, FormOutcome, LoadResult, PlaylistRow, SearchState, SidebarForm,
    SlotPencarian, SlotRekomendasi, SlotSaran, Toast, ToastKind, TrackIndexCache, TrackRow,
    TrackSort, UpdateEvent, SIDEBAR_DEFAULT_WIDTH,
};
use crate::overlay::Overlay;
use crate::queue_panel::PanelTab;

#[cfg(target_os = "windows")]
use crate::platform::pasang_hook_titlebar;

struct Root {
    rt: Arc<tokio::runtime::Runtime>,
    state: Arc<AppState>,
    /// Lanjut-posisi antar sesi.
    posisi: posisi::StatusPosisi,
    /// Putar ulang otomatis (Repeat) yang gagal: percobaan ulang berbatas.
    ulang: ulang::KebijakanUlang,
    /// Unduhan offline (Phase 4B-2B): worker paralel maks 2 di runtime ini.
    offline: offline_manager::OfflineManager,
    /// Snapshot beku untuk render; diperbarui hanya saat versi berubah.
    offline_snap: offline_manager::OfflineSnapshot,
    offline_versi: u64,
    /// Konfirmasi 2-klik "HAPUS SEMUA UNDUHAN" (hindari salah pencet).
    offline_confirm: Option<Instant>,
    audio: Arc<AudioEngine>,
    play_gen: Arc<AtomicU64>,
    load: LoadResult,
    selected_playlist: Option<PlaylistRow>,
    tracks: Vec<TrackRow>,
    tracks_error: Option<String>,
    selected_track: Option<TrackRow>,
    current_index: Option<usize>,
    audio_snap: AudioSnapshot,
    /// Cermin status antrean untuk UI (dibaca dari QueueManager, di-cache agar
    /// tidak perlu meng-clone seluruh antrean tiap frame).
    shuffle_on: bool,
    repeat_mode: RepeatMode,
    /// Fokus keyboard untuk bar pencarian (GPUI 0.2.2 belum punya widget teks).
    search_focus: gpui::FocusHandle,
    search_query: String,
    /// Kata kunci milik hasil yang sedang tampil (judul halaman hasil).
    hasil_untuk: String,
    /// Caret + anchor seleksi untuk input teks universal.
    search_caret: text_input::Caret,
    search_state: SearchState,
    /// Hasil dari thread tokio; diambil (poll) oleh loop UI di `new`.
    search_result: SlotPencarian,
    search_gen: Arc<AtomicU64>,
    search_note: Option<String>,
    /// Form sidebar (buat playlist / impor tautan YouTube).
    form_mode: SidebarForm,
    form_focus: gpui::FocusHandle,
    form_input: String,
    form_caret: text_input::Caret,
    form_status: Option<String>,
    form_ok: bool,
    form_loading: bool,
    form_result: Arc<Mutex<Option<FormOutcome>>>,
    // Panel kanan 2-tab (Tahap 5B).
    panel_open: bool,
    panel_tab: PanelTab,
    lyrics_state: lyrics::LyricsState,
    lyrics_gen: Arc<AtomicU64>,
    lyrics_result: Arc<Mutex<Option<(u64, lyrics::LyricsState)>>>,
    lyrics_active: Option<usize>,
    lyrics_scroll: ScrollHandle,
    /// User menggulir manual: auto-scroll berhenti sampai ia klik baris/kembali.
    lyrics_user_scrolled: bool,
    /// Tampilkan teks aksara asli; kalau false, baris latin jadi teks utama.
    lyrics_aksara: bool,
    /// Progres pencocokan CSV (selesai, total) — dipoll loop UI.
    form_progress: Arc<Mutex<(usize, usize)>>,
    // Tahap 5A: tema runtime, fokus root, mute, toast.
    theme_mode: theme::Mode,
    root_focus: FocusHandle,
    root_focused: bool,
    /// B6: fokus terakhir dipindah lewat keyboard (`Tab`). Cincin fokus dan
    /// aktivasi `Enter`/`Spasi` pada tombol hanya berlaku saat ini `true`;
    /// klik mouse mengembalikannya ke `false` supaya `Spasi` tetap play/pause.
    fokus_kb: bool,
    /// B6: status `modal_aktif()` pada render sebelumnya (deteksi buka/tutup).
    modal_tadi: bool,
    mute_last: f32,
    toast: Option<Toast>,
    // Tahap 5B: koleksi, favorit, antrean, overlay.
    view: ActiveView,
    fav_ids: HashSet<String>,
    /// Enam lagu terakhir (dedupe) untuk Home; di-cache agar render 30 fps
    /// tidak membaca SQLite tiap frame.
    home_recent: Vec<TrackRow>,
    queue_items: Vec<TrackRow>,
    user_queue_items: Vec<TrackRow>,
    queue_active: Option<usize>,
    overlay: Option<Overlay>,
    // Tahap 5C: cover, dialog native, lirik pro, layar penuh.
    covers: covers::CoverCache,
    /// Jendela baris yang terlihat; prefetch cover dibatasi ke sini.
    cover_window: (usize, usize),
    queue_window: (usize, usize),
    /// Scroll handler + draggable scrollbar antrean.
    queue_scroll: gpui::UniformListScrollHandle,
    queue_scroll_model: Rc<scrollbar::Model>,
    /// Cache urutan filter+sort; tick animasi 30 fps tidak boleh menghitung ulang 479 lagu.
    track_index_cache: RefCell<Option<TrackIndexCache>>,
    tracks_rev: u64,
    pick_queue: files::PickQueue,
    lyrics_offset: i64,
    lyrics_tools: bool,
    lyrics_roman: bool,
    lyrics_trans: bool,
    lyrics_trans_loading: bool,
    lyrics_roman_lines: Vec<Option<String>>,
    lyrics_trans_lines: Vec<Option<String>>,
    trans_result: lyrics::TranslationSlot,
    lyrics_search_open: bool,
    lyrics_search_input: String,
    lyrics_search_focus: FocusHandle,
    lyrics_search_caret: text_input::Caret,
    lyrics_search_tampil: std::rc::Rc<bidang_teks::Keadaan>,
    import_nama_tampil: std::rc::Rc<bidang_teks::Keadaan>,
    search_tampil: std::rc::Rc<bidang_teks::Keadaan>,
    track_filter_tampil: std::rc::Rc<bidang_teks::Keadaan>,
    pl_filter_tampil: std::rc::Rc<bidang_teks::Keadaan>,
    form_tampil: std::rc::Rc<bidang_teks::Keadaan>,
    mix_tampil: std::rc::Rc<bidang_teks::Keadaan>,
    picker_tampil: std::rc::Rc<bidang_teks::Keadaan>,
    edit_nama_tampil: std::rc::Rc<bidang_teks::Keadaan>,
    edit_desc_tampil: std::rc::Rc<bidang_teks::Keadaan>,
    lyrics_search_loading: bool,
    lyrics_search_msg: Option<String>,
    lyrics_search_results: Vec<kaset_core::lyrics::lrclib::KandidatLirik>,
    lyrics_search_gen: Arc<AtomicU64>,
    lyrics_search_result: lyrics::SearchSlot,
    lyrics_fullscreen: bool,
    lyrics_fullscreen_scroll: ScrollHandle,
    /// Animasi gulir halus menuju baris aktif (cubic-out).
    lyrics_anim: Option<lyrics::LyricScrollAnim>,
    lyrics_anim_seq: u64,
    /// Scrollbar draggable untuk daftar lirik inline & layar penuh.
    lirik_scroll_model: Rc<scrollbar::FreeModel>,
    lirik_fs_scroll_model: Rc<scrollbar::FreeModel>,
    fs_seek_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    // Tahap 5D-1: settings, review impor, smart shuffle, sleep timer.
    accent_visual: bool,
    /// `GARIS AKSEN`: hairline kuning di atas judul halaman.
    accent_lines: bool,
    settings_diag: Option<settings_view::Diag>,
    /// Ringkasan statistik terakhir (dimuat saat halaman dibuka).
    stats: Option<kaset_core::db::stats::Statistik>,
    stats_range: kaset_core::db::stats::Rentang,
    stats_err: Option<String>,
    stats_reset_open: bool,
    stats_arsip_mode: bool,
    stats_bulan_arsip: Vec<String>,
    stats_bulan_aktif: Option<String>,
    stats_rekap: Option<kaset_core::db::stats::RekapBulanan>,
    recap_remote_cfg: kaset_core::remote_config::RecapRemoteConfig,
    /// Modal mix playlist aktif.
    mix: Option<mix_dialog::MixState>,
    /// View sebelum DEK KASET (untuk Esc/TUTUP).
    kaset_prev: ActiveView,
    /// Bridge tray/SMTC (None di OS non-Windows atau saat inisialisasi gagal).
    os: Option<os_integration::OsBridge>,
    /// Snapshot terakhir yang dikirim ke OS, supaya tidak spam update.
    os_pelacak: media_controls::Pelacak,
    /// `Some` = jendela sedang dalam mode Mini-Player.
    mini: Option<mini_player::ModeMini>,
    /// Tampilkan strip lirik dua baris di mini-player (default mati, persisten).
    mini_lyrics: bool,
    /// Worker Discord Rich Presence (background thread, non-blocking).
    rpc: discord_rpc::DiscordRpc,
    rpc_enabled: bool,
    /// Riwayat pencarian (DB) untuk dropdown.
    /// Dropdown profil di top bar.
    profile_menu: bool,
    /// Sesi Google + status sinkronisasi Supabase (Tahap 7B).
    pub auth: auth_sync::AuthState,
    pub auth_rx: Option<std::sync::mpsc::Receiver<auth_sync::AuthEvent>>,
    /// Hasil hapus riwayat cloud: `None` = tidak ada job, `Some` = menunggu.
    hapus_riwayat_rx: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    auth_boot: bool,
    /// Klien HTTP bersama untuk unduh stream (reuse koneksi TCP/TLS antar lagu).
    http_client: reqwest::Client,
    /// Cache URL stream lagu berikutnya (D1: prefetch).
    prefetch: Arc<Mutex<kaset_core::prefetch::PrefetchCache>>,
    /// `video_id` yang terakhir dicoba di-prefetch (guard anti resolve ulang).
    prefetch_id: Option<String>,
    /// Prefetch tidak boleh jalan sebelum waktu ini (debounce 8 dtk per lagu).
    prefetch_siap_pada: Option<Instant>,
    /// Generasi prefetch: dinaikkan tiap ganti lagu/pause agar hasil yang
    /// masih terbang dibuang, bukan disimpan setelah konteksnya basi.
    prefetch_gen: Arc<AtomicU64>,
    /// Debounce + guard auto-sync Supabase (D1).
    sync_sched: kaset_core::sync_guard::SyncScheduler,
    /// Waktu terakhir auto-pull saat jendela kembali aktif (cooldown 60 dtk).
    last_focus_sync: Option<Instant>,
    /// Dialog login Email OTP 6 digit (D2).
    pub otp: Option<otp_dialog::OtpState>,
    /// Bahasa UI aktif (D3). Sumber tunggal: `kaset_core::i18n`.
    bahasa: kaset_core::i18n::Bahasa,
    /// Latar grid Endfield (D3).
    grid_bg: bool,
    /// Info rilis terbaru + status alur pembaruan.
    update_info: Option<kaset_core::pembaruan_rilis::InfoPembaruan>,
    update_status: Option<String>,
    update_busy: bool,
    update_manual: bool,
    update_rx: Option<std::sync::mpsc::Receiver<UpdateEvent>>,
    /// Backdrop popover ditutup paksa (dropdown cari disembunyikan).
    search_force_closed: bool,
    /// Popover create di header sidebar.
    create_menu: bool,
    /// Mode Lirik Lebar mengambil alih sidebar + area tengah.
    lyrics_open: bool,
    /// Drag volume aktif (dipantau handler root).
    vol_drag: bool,
    /// Preferensi audio engine (normalisasi, EQ, SFX dek).
    audio_cfg: kaset_core::audio_dsp::AudioSettings,
    /// Sambungan gapless/crossfade ke lagu berikutnya.
    transisi: transisi::StatusTransisi,
    /// Panel AUDIO ENGINE terbuka (modal).
    audio_panel_open: bool,
    /// Band EQ yang sedang diseret mouse.
    eq_drag: Option<usize>,
    eq_bounds: audio_panel::BatasRel,
    /// Lebar sidebar kiri (px), di-persist di SQLite settings (`ui.sidebar_width`).
    sidebar_width: f32,
    sidebar_resizing: bool,
    sidebar_handle_hover: bool,
    /// Rekomendasi Home (cache sesi).
    home_recs: Vec<TrackRow>,
    home_recs_loading: bool,
    home_recs_gen: Arc<AtomicU64>,
    home_recs_slot: SlotRekomendasi,
    /// Halaman Profil Artis (v1.3.0): nama, tab, profil, dan slot hasil.
    artis: artist_view::ArtisState,
    /// Lagu yang sedang di-resolve (klik putar → audio Playing/gagal).
    resolving_track_id: Option<String>,
    /// Playlist sumber lagu aktif (untuk penanda equalizer di sidebar).
    playing_source: Option<i64>,
    /// Kursor di atas slider volume (label persen + hint ↑/↓).
    /// Hover baris lagu TIDAK lagi disimpan di sini: pakai `group_hover`
    /// GPUI supaya tidak ada state/`cx.notify()` khusus hover.
    vol_hover: bool,
    /// Fase denyut skeleton; naik tiap tick poll 250 ms.
    pulse_tick: u64,
    /// Animasi taktis Endfield (Tahap 7C).
    animations_enabled: bool,
    anim_phase: f32,
    /// Jam animasi Profile Border (detik, berputar tiap 120 dtk; semua periode gerak membagi 120).
    border_clock: f32,
    /// Sudut + kecepatan reel DEK KASET.
    reel: kaset_deck::MotorReel,
    anim_loop_alive: bool,
    /// Panel kanan menampilkan NOW PLAYING (bukan antrean/lirik).
    right_now_playing: bool,
    /// Cache `saved_track_ids` perlu dihitung ulang.
    saved_dirty: bool,
    /// Filter nama playlist (sidebar).
    pl_filter: String,
    pl_filter_caret: text_input::Caret,
    pl_filter_open: bool,
    /// Filter judul/artis di dalam halaman playlist.
    track_filter: String,
    track_filter_caret: text_input::Caret,
    track_filter_open: bool,
    track_filter_focus: gpui::FocusHandle,
    /// Urutan tampilan lagu di playlist/favorit.
    track_sort: TrackSort,
    track_sort_desc: bool,
    sort_menu_open: bool,
    sort_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    /// Klik fisik ditahan sesaat setelah overlay/popover ditutup supaya
    /// mouse-up tidak menembus ke baris di belakangnya.
    suppress_click_until: Option<Instant>,
    /// Toast sementara khusus fullscreen lirik (bukan toast global).
    lyrics_fs_toast: Option<(String, Instant)>,
    /// Bahasa terjemahan lirik (id/en) dan menu ⋯ lirik.
    lyrics_lang: String,
    lyrics_menu_open: bool,
    /// Ukuran teks fullscreen (0=S, 1=M, 2=L) dan mode redup.
    lyrics_fs_size: usize,
    lyrics_dim: bool,
    /// Preferensi stiker label Dek Kaset: `true` = COVER full-bleed, `false` = PITA.
    kaset_label_cover: bool,
    /// State dialog Stiker Kutipan Lirik C-60 (bila terbuka).
    quote_dialog: Option<quote_dialog::QuoteDialogState>,
    /// Urutkan playlist: true = terbaru diputar dulu.
    sort_recent: bool,
    /// Timestamp putar terakhir per playlist (persist di settings JSON).
    last_played: std::collections::HashMap<i64, i64>,
    /// `video_id` yang sudah ada di playlist mana pun (ikon + / ✓).
    saved_track_ids: std::collections::HashSet<String>,
    /// Bounds Search Bar (untuk klik-luar menutup dropdown).
    search_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    /// Bounds dropdown saran agar klik di dalamnya tidak dianggap "klik luar".
    search_drop_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    /// Scrollbar taktis daftar lagu + model drag-nya.
    pl_scroll: gpui::UniformListScrollHandle,
    /// Daftar lagu sebagai view ter-cache (POLISH-UIUX B9); dibuat saat
    /// pertama dirender.
    track_list: Option<gpui::Entity<track_list::TrackList>>,
    pl_scroll_model: std::rc::Rc<scrollbar::Model>,
    /// Caret untuk input nama pada dialog Mix.
    mix_caret: text_input::Caret,
    seek_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    vol_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    seek_drag: bool,
    seek_preview: Option<f64>,
    seek_hover: Option<f64>,
    search_hist: Vec<String>,
    hist_loaded: bool,
    /// Saran katalog untuk query yang sedang diketik.
    suggest_items: Vec<String>,
    suggest_gen: Arc<AtomicU64>,
    suggest_slot: SlotSaran,
    suggest_due: Option<Instant>,
    suggest_mark: String,
    /// Akumulator delta mendengar yang belum dicatat ke DB.
    listen_ms: i64,
    listen_id: Option<String>,
    listen_last: Instant,
    import: Option<import_dialog::ImportJob>,
    import_focus: FocusHandle,
    pub yt_liked_syncing: bool,
    /// Mode filter YouTube Liked (MATI/SEIMBANG/KETAT), disimpan di SQLite.
    pub yt_liked_mode: kaset_core::import::filter_musik::ModeFilter,
    pub yt_liked_status: Option<String>,
    pub yt_liked_error: Option<String>,
    pub yt_liked_rx: Option<std::sync::mpsc::Receiver<auth_sync::AuthEvent>>,
    pub yt_liked_reauth_attempted: bool,
    shuffle_pintar: bool,
    saran_ids: HashSet<String>,
    sleep_deadline: Option<Instant>,
    sleep_end_of_track: bool,
    sleep_menu_open: bool,
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.pulihkan_fokus(window, cx);

        // Mode mini: hanya dek ringkas; fokus & shortcut tetap di `root`.
        if self.mini.is_some() {
            return div()
                .id("root")
                .size_full()
                .flex()
                .flex_col()
                .bg(theme::bg())
                .text_color(theme::ink())
                .track_focus(&self.root_focus)
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    this.tangani_tombol(ev, window, cx)
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _w, cx| {
                        if this.fokus_kb {
                            this.fokus_kb = false;
                            cx.notify();
                        }
                    }),
                )
                .child(mini_player::render(self, cx))
                .into_any_element();
        }

        let mut root = div()
            .id("root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::bg())
            .text_color(theme::ink())
            .track_focus(&self.root_focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                this.tangani_tombol(ev, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                    this.tangani_mouse_down(ev, window, cx)
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _w, cx| {
                this.tangani_mouse_move(ev, cx)
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _w, cx| this.lepas_mouse(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _w, cx| this.lepas_mouse(cx)),
            )
            .child(latar_grid(self.grid_bg))
            .child(top_bar::render(self, window, cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .min_h(px(0.0))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                            let b = this.search_bounds.get();
                            if this.search_focus.is_focused(window) && !b.contains(&ev.position) {
                                this.root_focus.focus(window);
                                cx.notify();
                            }
                        }),
                    )
                    .child(if self.lyrics_open {
                        div().into_any_element()
                    } else {
                        self.render_sidebar(window, cx).into_any_element()
                    })
                    .child(if self.lyrics_open {
                        div().into_any_element()
                    } else {
                        let menyala = self.sidebar_resizing || self.sidebar_handle_hover;
                        div()
                            .id("sidebar-resize-handle")
                            .w(px(6.0))
                            .h_full()
                            .flex_shrink_0()
                            .cursor_col_resize()
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_hover(cx.listener(|this, hovered: &bool, _w, cx| {
                                if this.sidebar_handle_hover != *hovered {
                                    this.sidebar_handle_hover = *hovered;
                                    cx.notify();
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, ev: &gpui::MouseDownEvent, _w, cx| {
                                    cx.stop_propagation();
                                    if ev.click_count >= 2 {
                                        this.sidebar_width = SIDEBAR_DEFAULT_WIDTH;
                                        this.sidebar_resizing = false;
                                        this.simpan_sidebar_width();
                                    } else {
                                        this.sidebar_resizing = true;
                                    }
                                    cx.notify();
                                }),
                            )
                            .child(div().w(px(if menyala { 2.0 } else { 1.0 })).h_full().bg(
                                if menyala {
                                    theme::accent()
                                } else {
                                    theme::line()
                                },
                            ))
                            .into_any_element()
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .px_4()
                            .pt_3()
                            .pb_2()
                            .gap_3()
                            .child(anim::enter(
                                div()
                                    .w_full()
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .child(if self.lyrics_open {
                                        anim::enter(
                                            div()
                                                .w_full()
                                                .h_full()
                                                .flex()
                                                .flex_col()
                                                .child(lyrics_view::render(self, window, cx)),
                                            SharedString::from("lyrics-wide"),
                                            self.animations_enabled,
                                            anim::TRANSITION_MS,
                                            4.0,
                                        )
                                    } else if self.view == ActiveView::Home
                                        && matches!(self.search_state, SearchState::Idle)
                                    {
                                        home_view::render(self, cx).into_any_element()
                                    } else if self.view == ActiveView::Kaset {
                                        kaset_mode::render(self, window.viewport_size(), cx)
                                            .into_any_element()
                                    } else if self.view == ActiveView::Stats {
                                        stats_view::render(self, cx).into_any_element()
                                    } else if self.view == ActiveView::Profile {
                                        seasonal_ui::render_profile_page(self, cx)
                                            .into_any_element()
                                    } else if self.view == ActiveView::Settings {
                                        settings_view::render(self, cx).into_any_element()
                                    } else if self.view == ActiveView::Artist
                                        && matches!(self.search_state, SearchState::Idle)
                                    {
                                        self.render_artist(window, cx).into_any_element()
                                    } else if matches!(self.search_state, SearchState::Idle) {
                                        self.render_library(window, cx).into_any_element()
                                    } else {
                                        div()
                                            .id("search-results-scroll")
                                            .flex_1()
                                            .min_h(px(0.0))
                                            .flex()
                                            .flex_col()
                                            .overflow_y_scroll()
                                            .child(self.render_search_results(cx))
                                            .into_any_element()
                                    }),
                                SharedString::from(self.view_key()),
                                self.animations_enabled,
                                160,
                                6.0,
                            )),
                    )
                    .when(self.panel_open, |el| {
                        el.child(right_panel::render(self, window, cx))
                    }),
            )
            .child(player_bar::render(
                self,
                f32::from(window.viewport_size().width),
                cx,
            ));

        // Layer popover teratas: backdrop hanya untuk menu. Dropdown cari tidak
        // memakai backdrop supaya klik di mana pun tetap sampai ke targetnya
        // (fokus search dilepas oleh handler root `on_mouse_down`).
        let menu_open = self.profile_menu || self.create_menu || self.sort_menu_open;
        let drop = search_dropdown::render(self, window, cx);
        if menu_open || drop.is_some() {
            let mut layer = div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .w_full()
                .h_full();
            if menu_open {
                layer = layer.child(
                    div()
                        .id("popover-backdrop")
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .w_full()
                        .h_full()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _w, cx| {
                            cx.stop_propagation();
                            this.profile_menu = false;
                            this.create_menu = false;
                            this.sort_menu_open = false;
                            this.tahan_klik();
                            cx.notify();
                        })),
                );
            }
            if self.profile_menu {
                layer = layer.child(
                    div()
                        .id("profile-popover")
                        .absolute()
                        .top(px(54.0))
                        .left(px(12.0))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(top_bar::profile_menu(self, cx)),
                );
            }
            if self.create_menu {
                layer = layer.child(
                    div()
                        .id("create-popover")
                        .absolute()
                        .top(px(150.0))
                        .left(px(16.0))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(top_bar::menu_buat(self, cx)),
                );
            }
            if let Some(drop) = drop {
                let b = self.search_bounds.get();
                let lebar_ok = f32::from(b.size.width).is_finite() && b.size.width > px(1.0);
                let tinggi_ok = f32::from(b.size.height).is_finite() && b.size.height > px(1.0);
                if lebar_ok && tinggi_ok {
                    let slot = self.search_drop_bounds.clone();
                    layer = layer.child(
                        div()
                            .on_children_prepainted(move |bb, _w, _cx| {
                                if let Some(first) = bb.first() {
                                    slot.set(*first);
                                }
                            })
                            .id("search-popover")
                            .absolute()
                            .top(b.origin.y + b.size.height + px(6.0))
                            .left(b.origin.x)
                            .w(b.size.width)
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                            .child(drop),
                    );
                } else {
                    self.search_drop_bounds.set(gpui::Bounds::default());
                }
            } else {
                self.search_drop_bounds.set(gpui::Bounds::default());
            }
            if self.sort_menu_open {
                let b = self.sort_bounds.get();
                layer = layer.child(
                    div()
                        .id("sort-popover")
                        .absolute()
                        .top(b.origin.y + b.size.height + px(6.0))
                        .left(b.origin.x)
                        .w(px(220.0))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(self.render_sort_menu(cx)),
                );
            }
            root = root.child(deferred(layer).with_priority(10));
        }

        if self.lyrics_fullscreen {
            root = root.child(
                deferred(
                    div()
                        .id("lyrics-fs-layer")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .child(anim::enter(
                            lyrics_fullscreen::render(self, window, cx),
                            SharedString::from("lyrics-fs"),
                            self.animations_enabled,
                            anim::TRANSITION_MS,
                            4.0,
                        )),
                )
                .with_priority(30),
            );
        }

        if self.quote_dialog.is_some() {
            root = root.child(deferred(quote_dialog::render(self, cx)).with_priority(40));
        }

        if self.otp.is_some() {
            root = root.child(deferred(otp_dialog::render(self, cx)).with_priority(26));
        }

        if self.mix.is_some() {
            root = root.child(deferred(mix_dialog::render(self, cx)).with_priority(25));
        }

        if self.import.is_some() {
            root = root.child(deferred(import_dialog::render(self, cx)).with_priority(25));
        }

        if self.audio_panel_open {
            root = root.child(deferred(audio_panel::render(self, cx)).with_priority(24));
        }

        if self.sleep_menu_open {
            root = root.child(
                deferred(
                    div()
                        .id("sleep-popover")
                        .absolute()
                        .bottom(px(104.0))
                        .right(px(16.0))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(self.render_sleep_menu(cx)),
                )
                .with_priority(15),
            );
        }

        if self.overlay.is_some() {
            root = root.child(deferred(overlay::render(self, window, cx)).with_priority(20));
        }

        if let Some(t) = &self.toast {
            let color = match t.kind {
                ToastKind::Ok => theme::ok(),
                ToastKind::Danger => theme::danger(),
                ToastKind::Info => theme::accent(),
            };
            let sisa = (1.0
                - t.at.elapsed().as_millis() as f32 / t.durasi().as_millis().max(1) as f32)
                .clamp(0.0, 1.0);
            let ada_urungkan = t.urungkan.is_some();
            let kartu = ui::toast(&t.message, color)
                .max_w(px(520.0))
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .when(ada_urungkan, |el| {
                    el.child(
                        div()
                            .id("toast-urungkan")
                            .flex_none()
                            .px_2()
                            .py_0p5()
                            .rounded(theme::r_micro())
                            .border_1()
                            .border_color(theme::line_strong())
                            .cursor_pointer()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::accent_text())
                            .hover(|s| s.bg(theme::accent()).text_color(theme::accent_ink()))
                            .tooltip(ui::tip("URUNGKAN", Some("CTRL+Z")))
                            .on_click(cx.listener(|this, _, _w, cx| this.jalankan_urungkan(cx)))
                            .child("URUNGKAN"),
                    )
                })
                .relative()
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .h(px(2.0))
                        .w(gpui::relative(sisa))
                        .bg(color),
                );
            // Di atas player bar, supaya tidak menutupi volume & tombol panel.
            root = root.child(div().absolute().bottom(px(88.0)).right(px(12.0)).child(
                anim::enter(
                    kartu,
                    SharedString::from("toast-in"),
                    self.animations_enabled,
                    anim::MODAL_MS,
                    8.0,
                ),
            ));
        }

        root.into_any_element()
    }
}

/// Latar grid taktis dengan *soft top-fade*: garis hanya di 260 px atas dan
/// memudar lewat gradien warna `bg`, bukan garis yang menabrak teks.
fn latar_grid(aktif: bool) -> Div {
    let mut g = div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .w_full()
        .h(px(260.0))
        .overflow_hidden();
    if !aktif {
        return g;
    }
    const LANGKAH: f32 = 28.0;
    let warna = theme::grid_line();

    let mut i = 0;
    while i as f32 * LANGKAH <= 260.0 {
        g = g.child(
            div()
                .absolute()
                .top(px(i as f32 * LANGKAH))
                .left(px(0.0))
                .w_full()
                .h(px(1.0))
                .bg(warna),
        );
        i += 1;
    }
    let mut j = 0;
    while j as f32 * LANGKAH <= 2400.0 {
        g = g.child(
            div()
                .absolute()
                .left(px(j as f32 * LANGKAH))
                .top(px(0.0))
                .w(px(1.0))
                .h_full()
                .bg(warna),
        );
        j += 1;
    }

    // Fade ke warna latar: transparan di atas, solid di bawah 260 px.
    let mut pudar = theme::bg();
    pudar.a = 0.0;
    g.child(
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .bg(gpui::linear_gradient(
                180.0,
                gpui::linear_color_stop(pudar, 0.0),
                gpui::linear_color_stop(theme::bg(), 1.0),
            )),
    )
}

/// Pasang panic hook persisten di awal `main()` agar panic pada build rilis
/// (yang memakai `windows_subsystem = "windows"` tanpa console) tetap tercatat
/// lengkap dengan timestamp, versi, lokasi, pesan, dan backtrace ke `crash.log`.
fn pasang_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(path) = appdata::crash_log_path() {
            let _ = tulis_crash_log(&path, info);
        }
        prev(info);
    }));
}

fn tulis_crash_log(
    path: &std::path::Path,
    info: &std::panic::PanicHookInfo<'_>,
) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let timestamp = chrono::Local::now().to_rfc3339();
    let versi = env!("CARGO_PKG_VERSION");
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let thread = std::thread::current()
        .name()
        .unwrap_or("<unnamed>")
        .to_string();
    let pesan = if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "<payload bukan string>".to_string()
    };
    let lokasi = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "<lokasi tidak diketahui>".to_string());
    let bt = std::backtrace::Backtrace::force_capture();

    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(
        file,
        "============================================================\n\
         [CRASH] {timestamp} | Kaset v{versi} ({os}/{arch}) | thread={thread}\n\
         Location: {lokasi}\n\
         Message : {pesan}\n\
         Backtrace:\n{bt}\n"
    )?;
    file.flush()
}

fn main() {
    pasang_panic_hook();

    // WAJIB paling awal: dua provider rustls (ring + aws-lc-rs) terkompilasi di
    // workspace ini, jadi rustls tak bisa menebak default dan panic di worker
    // tokio ("Could not automatically determine the process-level
    // CryptoProvider"). Pilih aws-lc-rs — sama dengan yang dipakai reqwest di
    // kaset-core. `let _ =` karena error hanya berarti sudah dipasang duluan.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "kaset_desktop=debug,kaset_core=info,warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("gagal memulai runtime tokio"),
    );

    let data_dir = appdata::data_dir().expect("folder APPDATA/HOME tidak ditemukan");
    // WAJIB sebelum AppState/upgrade_resolver: resolver yt-dlp mencari (dan
    // mengunduh) binary ke folder data lewat `kaset_core::paths`. Di aplikasi
    // Tauri ini di-set di setup plugin (lihat src-tauri/src/lib.rs); di GPUI
    // kita set di sini. Tanpa ini, yt-dlp gagal dengan "tidak bisa menentukan
    // folder data aplikasi".
    kaset_core::paths::set_data_dir(data_dir.clone());
    let state = Arc::new(AppState::new(data_dir).expect("gagal inisialisasi AppState"));
    let load = muat_playlist(&state);

    // Upgrade resolver yt-dlp (prefer AAC) di background segera saat startup.
    {
        let state_bg = Arc::clone(&state);
        rt.spawn(async move {
            state_bg.upgrade_resolver_prefer_aac().await;
        });
    }

    // Katalog YouTube Music live juga di-upgrade di background (Tahap 3).
    // Tidak memblokir UI; pencarian akan menunggu kalau masih mock.
    {
        let state_bg = Arc::clone(&state);
        rt.spawn(async move {
            let live = state_bg.upgrade_catalog().await;
            tracing::info!(live, "katalog YouTube Music siap");
        });
    }

    // Jalur CLI untuk menguji pipeline lirik tanpa GUI:
    // `kaset-desktop --lyrics <video_id> <judul> <artis>`.
    if let Some(pos) = std::env::args().position(|a| a == "--lyrics") {
        let args: Vec<String> = std::env::args().collect();
        let video_id = args.get(pos + 1).expect("butuh video_id").clone();
        let judul = args.get(pos + 2).expect("butuh judul").clone();
        let artis = args.get(pos + 3).expect("butuh artis").clone();
        if !state.catalog_is_live() {
            rt.block_on(state.upgrade_catalog());
        }
        match rt.block_on(lyrics::muat(&state, &video_id, &judul, &artis, None)) {
            lyrics::LyricsState::Ready(p) => {
                println!(
                    "siap synced={} baris={} offset={}",
                    p.is_synced,
                    p.lines.len(),
                    p.file_offset_ms
                );
                let idx = p.active_index(30_000, 0);
                println!(
                    "contoh baris aktif @30s: {:?}",
                    idx.map(|i| p.lines[i].text.clone())
                );
            }
            lyrics::LyricsState::Empty(m) => println!("kosong: {m}"),
            _ => println!("state tak terduga"),
        }
        return;
    }

    // Jalur CLI untuk impor CSV tanpa GUI (dipakai untuk uji cepat / otomasi):
    // `kaset-desktop --import-csv <path>`. Keluar setelah selesai.
    if let Some(pos) = std::env::args().position(|a| a == "--import-csv") {
        let path = std::env::args()
            .nth(pos + 1)
            .expect("pakai: kaset-desktop --import-csv <path.csv>");
        let isi = std::fs::read_to_string(&path).expect("gagal membaca berkas CSV");
        let daftar = import::dedupe(import::parse_csv(&isi).expect("CSV tidak dikenali"));
        let nama = std::path::Path::new(&path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Impor Spotify")
            .to_string();
        if !state.catalog_is_live() {
            rt.block_on(state.upgrade_catalog());
        }
        println!("mencocokkan {} lagu dari {nama}...", daftar.len());
        let out = rt.block_on(jalankan_impor_csv(&state, &nama, &daftar, None));
        println!("ok={} {}", out.ok, out.message);
        return;
    }

    let audio = Arc::new(AudioEngine::new());

    Application::new()
        .with_assets(assets::KasetAssets)
        .run(move |cx: &mut App| {
            theme::register_fonts(cx);
            let bounds = Bounds::centered(None, size(px(1100.0), px(720.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| {
                    // Judul window = nama app di taskbar + target yang bisa dikenali
                    // alat otomasi (window gpui default-nya tanpa judul).
                    window.set_window_title("Kaset");
                    #[cfg(target_os = "windows")]
                    {
                        let slug = seasonal_ui::aktif_season_slug(&state.db);
                        platform::pasang_icon_musiman(window, slug.as_deref());
                    }
                    #[cfg(target_os = "windows")]
                    pasang_hook_titlebar(window);
                    let root = cx.new(|cx| {
                        // Simpan posisi putar saat keluar lewat tray.
                        cx.on_app_quit(|this: &mut Root, _| {
                            this.simpan_posisi_akhir();
                            async {}
                        })
                        .detach();
                        // Auto-pull saat jendela kembali fokus (cooldown 60 dtk).
                        cx.observe_window_activation(window, |this: &mut Root, window, cx| {
                            if !window.is_window_active()
                                || this.auth.session.is_none()
                                || !this.auth_boot
                            {
                                return;
                            }
                            let now = Instant::now();
                            let boleh = this
                                .last_focus_sync
                                .map(|t| {
                                    now.saturating_duration_since(t) >= Duration::from_secs(60)
                                })
                                .unwrap_or(true);
                            if boleh {
                                this.last_focus_sync = Some(now);
                                this.sinkron_sekarang(cx);
                            }
                        })
                        .detach();
                        Root::new(
                            Arc::clone(&rt),
                            Arc::clone(&state),
                            Arc::clone(&audio),
                            load,
                            cx,
                        )
                    });
                    // Tombol × / Alt+F4: simpan posisi sebelum jendela dibongkar.
                    let lemah = root.downgrade();
                    window.on_window_should_close(cx, move |_, cx| {
                        let _ = lemah.update(cx, |this, _| this.simpan_posisi_akhir());
                        true
                    });
                    root
                },
            )
            .unwrap();
            cx.activate(true);
        });
}
