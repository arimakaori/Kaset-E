//! Aksi panel kanan & lirik: buka/tutup panel antrean/lirik, lirik lebar, layar penuh,
//! dan pemuatan lirik.

use std::sync::Arc;

use gpui::Context;

use kaset_core::db;
use kaset_core::lyrics::lrc::parse_lrc;
use kaset_core::lyrics::translate::{calculate_lyrics_hash, get_cached_translation};

use crate::model::{ToastKind, TrackRow};
use crate::queue_panel::PanelTab;
use crate::{lyrics, Root};

/// Sama dengan `src/lib/kasetlyric.ts`; satu URL, tanpa konfigurasi.
const KASETLYRIC_URL: &str = "https://arimakaori.github.io/kasetlyric/";

impl Root {
    /// Tombol pintas KasetLyric: buka web lirik di browser default.
    pub(crate) fn buka_kasetlyric(&mut self, cx: &mut Context<Self>) {
        match open::that(KASETLYRIC_URL) {
            Ok(_) => self.show_toast(
                self.t(kaset_core::i18n::Kunci::KasetLyricTip),
                ToastKind::Info,
            ),
            Err(e) => self.show_toast(format!("Gagal membuka browser: {e}"), ToastKind::Danger),
        }
        cx.notify();
    }

    /// Buka/tutup panel kanan pada tab tertentu.
    pub(crate) fn buka_lirik_lebar(&mut self, cx: &mut Context<Self>) {
        self.lyrics_open = true;
        self.lyrics_user_scrolled = false;
        if let Some(i) = self.lyrics_active {
            // Buka di tengah lagu = langsung posisikan baris aktif ~32% layar.
            self.gulir_ke_baris(false, i, false, cx);
        }
        if let Some(track) = self.selected_track.clone() {
            if matches!(self.lyrics_state, lyrics::LyricsState::Idle) {
                self.muat_lirik(&track, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn tutup_lirik_lebar(&mut self, cx: &mut Context<Self>) {
        self.lyrics_open = false;
        cx.notify();
    }

    pub(crate) fn toggle_lyrics(&mut self, cx: &mut Context<Self>) {
        if self.lyrics_open {
            self.tutup_lirik_lebar(cx);
        } else {
            self.buka_lirik_lebar(cx);
        }
    }

    pub(crate) fn toggle_queue_panel(&mut self, cx: &mut Context<Self>) {
        if self.panel_open && !self.right_now_playing && self.panel_tab == PanelTab::Queue {
            self.right_now_playing = true;
            cx.notify();
            return;
        }
        self.refresh_queue();
        self.panel_open = true;
        self.right_now_playing = false;
        self.panel_tab = PanelTab::Queue;
        cx.notify();
    }

    /// Muat lirik di background; hasil dibaca loop poll lewat `lyrics_result`.
    pub(crate) fn muat_lirik(&mut self, track: &TrackRow, cx: &mut Context<Self>) {
        let gen = lyrics::gen_naik(&self.lyrics_gen);
        self.lyrics_state = lyrics::LyricsState::Loading;
        self.lyrics_active = None;
        // Offset sinkronisasi tersimpan per lagu.
        self.lyrics_offset = db::lyrics::get_lyrics(&self.state.db, &track.video_id)
            .ok()
            .flatten()
            .map(|l| l.offset_ms)
            .unwrap_or(0);
        cx.notify();

        let state = Arc::clone(&self.state);
        let slot = Arc::clone(&self.lyrics_result);
        let video_id = track.video_id.clone();
        let title = track.title.clone();
        let artist = track.artist.clone();
        let durasi = track.duration_ms.map(|d| d as f64 / 1000.0);
        self.rt.spawn(async move {
            let hasil = lyrics::muat(&state, &video_id, &title, &artist, durasi).await;
            if let Ok(mut g) = slot.lock() {
                *g = Some((gen, hasil));
            }
        });
    }

    /// Muat lirik dari cache SQLite saja (tanpa jaringan) untuk strip mini-player.
    /// Terjemahan juga hanya diambil dari cache lokal; tidak ada request baru.
    pub(crate) fn muat_lirik_lokal(&mut self, track: &TrackRow, cx: &mut Context<Self>) {
        let cache = db::lyrics::get_lyrics(&self.state.db, &track.video_id)
            .ok()
            .flatten();
        let Some(item) = cache else {
            self.lyrics_offset = 0;
            return;
        };
        self.lyrics_offset = item.offset_ms;
        let parsed = parse_lrc(&item.lrc);
        if parsed.lines.is_empty() {
            return;
        }

        self.lyrics_active = None;
        self.lyrics_user_scrolled = false;
        self.lyrics_roman_lines = if self.lyrics_roman {
            lyrics::hitung_roman(&parsed)
        } else {
            Vec::new()
        };
        self.lyrics_trans_lines.clear();
        self.lyrics_trans_loading = false;
        if self.lyrics_trans {
            let lines: Vec<String> = parsed.lines.iter().map(|l| l.text.clone()).collect();
            let hash = calculate_lyrics_hash(&lines);
            if let Ok(Some(cached)) =
                get_cached_translation(&self.state.db, &track.video_id, &self.lyrics_lang, &hash)
            {
                self.lyrics_trans_lines = cached.lines;
            }
        }
        self.lyrics_state = lyrics::LyricsState::Ready(parsed);
        self.recompute_active(cx);
        cx.notify();
    }

    pub(crate) fn toggle_fullscreen_lyrics(&mut self, cx: &mut Context<Self>) {
        self.lyrics_fullscreen = !self.lyrics_fullscreen;
        self.lyrics_user_scrolled = false;
        if self.lyrics_fullscreen {
            if let (Some(i), lyrics::LyricsState::Ready(p)) =
                (self.lyrics_active, &self.lyrics_state)
            {
                if i < p.lines.len() {
                    self.gulir_ke_baris(true, i, false, cx);
                }
            }
            if let Some(t) = self.selected_track.clone() {
                if matches!(self.lyrics_state, lyrics::LyricsState::Idle) {
                    self.muat_lirik(&t, cx);
                }
            }
        }
        cx.notify();
    }
}
