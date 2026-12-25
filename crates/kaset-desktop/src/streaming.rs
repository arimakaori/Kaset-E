//! Resolusi stream & mulai pemutaran: `start_playback`, prefetch lagu berikutnya, mirror
//! video, dan helper URL googlevideo.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::Context;

use kaset_core::db;
use kaset_core::models::{Quality, Track};
use kaset_core::state::AppState;

use crate::audio::PlaybackStatus;
use crate::model::{muat_recent, ActiveView, TrackRow};
use crate::{audio, lyrics, Root};

/// Ambil satu rentang; mengembalikan (status, total_len, body, via_query_range).
pub(crate) async fn ambil_rentang(
    client: &reqwest::Client,
    url: &str,
    ua: Option<&str>,
    start: u64,
    end: u64,
) -> Result<(reqwest::StatusCode, Option<u64>, Vec<u8>, bool), String> {
    if is_googlevideo_url(url) {
        let ranged_url = with_range_query(url, start, end);
        let mut req = client
            .get(&ranged_url)
            .header(reqwest::header::ACCEPT, "*/*");
        if let Some(ua) = ua {
            req = req.header(reqwest::header::USER_AGENT, ua);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("koneksi gagal: {e}"))?;
        let status = resp.status();
        if status != reqwest::StatusCode::NOT_FOUND && status != reqwest::StatusCode::BAD_REQUEST {
            let total = extract_clen_from_url(url);
            let bytes = if status.is_success() {
                resp.bytes()
                    .await
                    .map(|b| b.to_vec())
                    .map_err(|e| format!("baca potongan terputus: {e}"))?
            } else {
                Vec::new()
            };
            return Ok((status, total, bytes, true));
        }
    }

    let mut req = client
        .get(url)
        .header(reqwest::header::RANGE, format!("bytes={start}-{end}"))
        .header(reqwest::header::ACCEPT, "*/*");
    if let Some(ua) = ua {
        req = req.header(reqwest::header::USER_AGENT, ua);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("koneksi gagal: {e}"))?;
    let status = resp.status();
    let total = if status == reqwest::StatusCode::PARTIAL_CONTENT {
        resp.headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|cr| cr.rsplit('/').next())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|t| *t > 0)
    } else {
        resp.content_length().filter(|cl| *cl > 0)
    };
    let bytes = if status.is_success() {
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| format!("baca potongan terputus: {e}"))?
    } else {
        Vec::new()
    };
    Ok((status, total, bytes, false))
}

impl Root {
    /// Mulai memutar `track`. Tidak menyentuh cursor antrean — pemanggil yang
    /// mengatur, supaya navigasi NEXT/PREV dari QueueManager tidak di-jump ulang.
    pub(crate) fn start_playback(&mut self, track: TrackRow, cx: &mut Context<Self>) {
        self.mulai_putar(track, 0, cx);
    }

    /// Seperti [`Root::start_playback`], tapi mulai dari `mulai_ms`.
    pub(crate) fn mulai_putar(
        &mut self,
        mut track: TrackRow,
        mulai_ms: u64,
        cx: &mut Context<Self>,
    ) {
        if track.duration_ms.unwrap_or(0) == 0 {
            track.duration_ms = self.durasi_tersimpan(&track.video_id);
        }
        self.posisi.tunggu = (mulai_ms > 0).then(|| (track.video_id.clone(), mulai_ms));
        // Putaran otomatis (repeat) boleh dicoba ulang kalau gagal; mulai manual
        // membersihkan sisa percobaan sebelumnya.
        self.ulang.mulai();
        let gen = self.play_gen.fetch_add(1, Ordering::SeqCst) + 1;
        self.transisi.lepas();
        // URL lagu ini mungkin sudah disiapkan prefetch — pakai kalau masih valid
        // supaya perpindahan lagu tidak menunggu InnerTube.
        let prefetched = self
            .prefetch
            .lock()
            .ok()
            .and_then(|mut c| c.ambil(&track.video_id, db::now_ms()));
        self.resolving_track_id = Some(track.video_id.clone());
        self.tampilkan_lagu(&track, cx);
        self.audio.set_loading(gen);
        self.audio.set_durasi(gen, track.duration_ms.unwrap_or(0));
        self.audio.set_mulai(gen, mulai_ms);
        self.tulis_posisi(&track.video_id, mulai_ms, false);
        self.audio_snap = self.audio.snapshot();
        cx.notify();

        let state = Arc::clone(&self.state);
        let audio = Arc::clone(&self.audio);
        let play_gen = Arc::clone(&self.play_gen);
        let client = self.http_client.clone();
        let video_id = track.video_id.clone();
        let title = track.title.clone();
        let artist = track.artist.clone();
        let durasi_asli = track.duration_ms;
        // Repeat aktif: hasil resolve disimpan supaya putaran berikutnya tidak
        // memanggil InnerTube lagi (lihat `ulang.rs`).
        let simpan_ulang = self
            .state
            .with_queue(|q| q.repeat() != kaset_core::models::RepeatMode::Off)
            .then(|| Arc::clone(&self.prefetch));
        self.unduh_dan_putar(
            gen,
            state,
            audio,
            play_gen,
            client,
            video_id,
            title,
            artist,
            durasi_asli,
            prefetched,
            simpan_ulang,
        );
    }

    /// Jadikan `track` lagu aktif di seluruh UI (tanpa menyentuh mesin audio).
    /// Dipakai `start_playback` dan sambungan gapless/crossfade.
    pub(crate) fn tampilkan_lagu(&mut self, track: &TrackRow, cx: &mut Context<Self>) {
        self.current_index = self
            .tracks
            .iter()
            .position(|t| t.video_id == track.video_id);
        self.selected_track = Some(track.clone());
        // Prefetch berlaku per lagu aktif; lagu baru boleh memicu prefetch lagi
        // setelah jeda 8 detik, dan hasil prefetch yang masih terbang dibuang.
        self.prefetch_id = None;
        self.prefetch_siap_pada = Some(Instant::now() + kaset_core::prefetch::JEDA_PREFETCH);
        self.prefetch_gen.fetch_add(1, Ordering::SeqCst);
        // Ganti lagu = lirik lama tidak berlaku.
        self.lyrics_state = lyrics::LyricsState::Idle;
        self.lyrics_active = None;
        self.lyrics_user_scrolled = false;
        if self.lyrics_open || self.lyrics_fullscreen || (self.panel_open && self.right_now_playing)
        {
            self.muat_lirik(track, cx);
        } else if self.mini.is_some() && self.mini_lyrics {
            // Mini-player: hanya cache lokal, tanpa memicu request lirik baru.
            self.muat_lirik_lokal(track, cx);
        }

        if let ActiveView::Playlist(id) = self.view {
            self.last_played.insert(id, db::now_ms());
            self.simpan_preferensi_koleksi();
        }

        // Riwayat putar + cermin antrean (tab QUEUE langsung akurat).
        if let Err(e) = db::library::record_play(&self.state.db, &track.to_track()) {
            tracing::warn!(error = %e, "gagal mencatat riwayat");
        }
        self.home_recent = muat_recent(&self.state, 6);
        self.refresh_queue();
        if self.view.is_history() {
            self.load_collection(cx);
        }
    }

    /// Resolve + unduh progresif lagu yang baru diminta lalu putar.
    #[allow(clippy::too_many_arguments)]
    fn unduh_dan_putar(
        &self,
        gen: u64,
        state: Arc<AppState>,
        audio: Arc<audio::AudioEngine>,
        play_gen: Arc<AtomicU64>,
        client: reqwest::Client,
        video_id: String,
        title: String,
        artist: String,
        durasi_asli: Option<u64>,
        prefetched: Option<kaset_core::models::ResolvedStream>,
        simpan_ulang: Option<Arc<Mutex<kaset_core::prefetch::PrefetchCache>>>,
    ) {
        self.rt.spawn(async move {
            // Local-first: file unduhan diputar langsung dari disk (0 request
            // audio), tetap jalan saat PC offline / mode pesawat.
            if let Some(dir) = kaset_core::paths::downloads_dir() {
                if let Some(file) =
                    kaset_core::offline::resolusi_file_offline(&state.db, &dir, &video_id)
                {
                    match tokio::fs::read(&file.path).await {
                        Ok(bytes) if !bytes.is_empty() => {
                            if play_gen.load(Ordering::SeqCst) != gen {
                                return;
                            }
                            tracing::info!(
                                video_id = %video_id,
                                path = %file.path.display(),
                                bytes = bytes.len(),
                                "memutar file offline lokal"
                            );
                            // Normalisasi file offline memakai loudness yang
                            // tersimpan saat lagu di-resolve/diunduh.
                            audio.set_loudness(
                                gen,
                                db::loudness::ambil(&state.db, &video_id).ok().flatten(),
                            );
                            audio.play_bytes(gen, bytes);
                            return;
                        }
                        Ok(_) => {
                            tracing::warn!(video_id = %video_id, "file offline kosong; fallback streaming")
                        }
                        Err(e) => {
                            tracing::warn!(video_id = %video_id, error = %e, "gagal baca file offline; fallback streaming")
                        }
                    }
                }
            }

            tracing::info!(video_id = %video_id, title = %title, "resolve stream dimulai");

            // Pastikan resolver asli sudah siap kalau user klik cepat saat startup.
            if prefetched.is_none() && !state.resolver_is_live() {
                state.upgrade_resolver_prefer_aac().await;
            }

            if play_gen.load(Ordering::SeqCst) != gen {
                return;
            }

            let mut resolved = match prefetched {
                Some(r) => {
                    tracing::info!(
                        video_id = %video_id,
                        "prefetch valid; resolve InnerTube dilewati"
                    );
                    r
                }
                None => match state.resolver().resolve(&video_id, Quality::High).await {
                Ok(r) => r,
                Err(e) => {
                    let pesan = e.to_string();
                    if pesan.to_lowercase().contains("sign in") {
                        tracing::warn!(
                            video_id = %video_id,
                            error = %pesan,
                            "video dibatasi login; mencari audio mirror"
                        );
                        match resolve_mirror(&state, &title, &artist, durasi_asli, &video_id).await {
                            Ok(r) => r,
                            Err(m) => {
                                tracing::warn!(video_id = %video_id, error = %m, "mirror audio gagal");
                                audio.set_error(
                                    gen,
                                    "Video dibatasi YouTube (wajib login), tidak dapat diputar"
                                        .to_string(),
                                );
                                return;
                            }
                        }
                    } else {
                        tracing::warn!(video_id = %video_id, error = %pesan, "resolve stream gagal");
                        audio.set_error(gen, format!("Resolve gagal: {pesan}"));
                        return;
                    }
                }
                },
            };

            if play_gen.load(Ordering::SeqCst) != gen {
                return;
            }

            // Helper invalidasi cache URL bila stream mengembalikan 403/410/EOF awal.
            let invalidasi_cache = |cache: &Option<Arc<Mutex<kaset_core::prefetch::PrefetchCache>>>,
                                    vid: &str| {
                if let Some(c) = cache {
                    if let Ok(mut g) = c.lock() {
                        g.buang(vid);
                    }
                }
            };
            let simpan_cache_jika_layak =
                |cache: &Option<Arc<Mutex<kaset_core::prefetch::PrefetchCache>>>,
                 vid: &str,
                 stream: &kaset_core::models::ResolvedStream| {
                    if let Some(c) = cache {
                        let kini = db::now_ms();
                        if crate::ulang::layak_simpan(stream, kini) {
                            if let Ok(mut g) = c.lock() {
                                g.simpan(stream.clone(), vid.to_string(), kini);
                            }
                        }
                    }
                };

            // Metadata tanpa durasi: pakai durasi dari resolver.
            let durasi_asli = durasi_asli
                .filter(|&d| d > 0)
                .or(resolved.duration_ms);
            if let Some(d) = durasi_asli {
                audio.set_durasi(gen, d);
            }

            // Sebelum `play_stream` mana pun, supaya lagu mulai di gain benar.
            audio.set_loudness(
                gen,
                db::loudness::selesaikan(&state.db, &video_id, resolved.loudness_db),
            );

            tracing::info!(
                video_id = %video_id,
                mime = %resolved.mime,
                bitrate = ?resolved.bitrate_kbps,
                "mengunduh stream audio (sliding window 3 menit + sparse seek)"
            );

            enum PageFetchOutcome {
                Complete(Vec<u8>),
                RangeNotSatisfiable,
                Forbidden,
                HttpStatus(reqwest::StatusCode),
                Error(String),
                Aborted,
            }

            #[allow(clippy::too_many_arguments)]
            async fn ambil_halaman_penuh(
                client: &reqwest::Client,
                url: &str,
                ua: Option<&str>,
                start: u64,
                end: u64,
                initial: Option<Vec<u8>>,
                play_gen: &AtomicU64,
                gen: u64,
                sb: Option<&audio::PagedSparseBuffer>,
            ) -> PageFetchOutcome {
                let expected = (end.saturating_sub(start) + 1) as usize;
                let mut acc = initial.unwrap_or_default();
                const MAX_SUB_REQ: usize = 16;
                for _ in 0..MAX_SUB_REQ {
                    if acc.len() >= expected {
                        return PageFetchOutcome::Complete(acc);
                    }
                    if play_gen.load(Ordering::SeqCst) != gen
                        || sb.is_some_and(|b| b.is_aborted())
                    {
                        return PageFetchOutcome::Aborted;
                    }
                    let sub_start = start + acc.len() as u64;
                    match ambil_rentang(client, url, ua, sub_start, end).await {
                        Ok((reqwest::StatusCode::RANGE_NOT_SATISFIABLE, _, _, _)) => {
                            if acc.is_empty() {
                                return PageFetchOutcome::RangeNotSatisfiable;
                            }
                            return PageFetchOutcome::Complete(acc);
                        }
                        Ok((
                            reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::GONE,
                            _,
                            _,
                            _,
                        )) => {
                            return PageFetchOutcome::Forbidden;
                        }
                        Ok((s, _, bytes, _)) if s.is_success() => {
                            if bytes.is_empty() {
                                if acc.is_empty() {
                                    return PageFetchOutcome::Error(
                                        "Potongan stream kosong".into(),
                                    );
                                }
                                return PageFetchOutcome::Complete(acc);
                            }
                            let take = bytes.len().min(expected - acc.len());
                            acc.extend_from_slice(&bytes[..take]);
                        }
                        Ok((s, _, _, _)) => return PageFetchOutcome::HttpStatus(s),
                        Err(e) => return PageFetchOutcome::Error(e),
                    }
                }
                if acc.is_empty() {
                    PageFetchOutcome::Error("Melebihi batas sub-request potongan halaman".into())
                } else {
                    PageFetchOutcome::Complete(acc)
                }
            }

            let page_u64 = audio::PAGE_SIZE as u64;
            let mut retry_403_awal = false;

            // Jalur cepat startup: jika URL googlevideo sudah memuat `clen`,
            // unduh halaman 0 (256 KiB) lewat `&range=`, lalu mulai playback seketika;
            // halaman 1..window_pages diisi oleh background downloader paralel.
            let (sb, total_len) = if is_googlevideo_url(&resolved.url)
                && extract_clen_from_url(&resolved.url).is_some()
            {
                loop {
                    if play_gen.load(Ordering::SeqCst) != gen {
                        return;
                    }
                    let Some(total_len) = extract_clen_from_url(&resolved.url) else {
                        audio.set_error(gen, "Panjang stream clen hilang setelah re-resolve".into());
                        return;
                    };
                    if total_len == 0 {
                        audio.set_error(gen, "Stream kosong (clen=0)".into());
                        return;
                    }
                    let p0_end = (page_u64 - 1).min(total_len - 1);
                    match ambil_halaman_penuh(
                        &client,
                        &resolved.url,
                        resolved.user_agent.as_deref(),
                        0,
                        p0_end,
                        None,
                        &play_gen,
                        gen,
                        None,
                    )
                    .await
                    {
                        PageFetchOutcome::Complete(b0) => {
                            simpan_cache_jika_layak(&simpan_ulang, &video_id, &resolved);
                            let sb = audio::PagedSparseBuffer::new(Some(total_len), durasi_asli);
                            sb.insert_page(0, b0);
                            if total_len <= page_u64 {
                                sb.finish();
                                audio.play_stream(gen, sb);
                                return;
                            }
                            tracing::info!(
                                video_id = %video_id,
                                client = resolved.client.as_deref().unwrap_or("?"),
                                total_kb = total_len / 1024,
                                "mulai streaming audio progresif (startup cepat halaman 0)"
                            );
                            audio.play_stream(gen, Arc::clone(&sb));
                            break (sb, total_len);
                        }
                        PageFetchOutcome::Forbidden if !retry_403_awal => {
                            retry_403_awal = true;
                            invalidasi_cache(&simpan_ulang, &video_id);
                            let gagal_client = resolved.client.clone().unwrap_or_default();
                            tracing::warn!(
                                video_id = %video_id,
                                client = %gagal_client,
                                "startup halaman 0 ditolak (403/410); invalidasi cache & fresh resolve ke fallback"
                            );
                            let res = if gagal_client.is_empty() {
                                state.resolver().resolve(&video_id, Quality::High).await
                            } else {
                                state
                                    .resolver()
                                    .resolve_with_client(
                                        &video_id,
                                        Quality::High,
                                        &format!("exclude:{gagal_client}"),
                                    )
                                    .await
                            };
                            match res {
                                Ok(r) => {
                                    resolved = r;
                                    continue;
                                }
                                Err(e) => {
                                    audio.set_error(gen, format!("Stream HTTP 403/410 (retry gagal: {e})"));
                                    return;
                                }
                            }
                        }
                        PageFetchOutcome::Aborted => return,
                        PageFetchOutcome::Forbidden => {
                            audio.set_error(gen, "Stream HTTP 403".into());
                            return;
                        }
                        PageFetchOutcome::HttpStatus(s) => {
                            audio.set_error(gen, format!("Stream HTTP {s}"));
                            return;
                        }
                        PageFetchOutcome::RangeNotSatisfiable => {
                            audio.set_error(gen, "Stream HTTP 416".into());
                            return;
                        }
                        PageFetchOutcome::Error(e) => {
                            audio.set_error(gen, format!("Unduh stream gagal: {e}"));
                            return;
                        }
                    }
                }
            } else {
                // 1) Jalur umum bila `clen` tidak tersedia: unduh halaman 0 untuk deteksi total_len.
                let (first_status, total, mut first_bytes, via_query_range) = loop {
                    if play_gen.load(Ordering::SeqCst) != gen {
                        return;
                    }
                    let res = ambil_rentang(
                        &client,
                        &resolved.url,
                        resolved.user_agent.as_deref(),
                        0,
                        page_u64 - 1,
                    )
                    .await;
                    let (status, total, bytes, via_qr) = match res {
                        Ok(v) => v,
                        Err(e) => {
                            tracing::warn!(video_id = %video_id, error = %e, "unduh halaman awal gagal");
                            audio.set_error(gen, format!("Unduh stream gagal: {e}"));
                            return;
                        }
                    };
                    if (status == reqwest::StatusCode::FORBIDDEN
                        || status == reqwest::StatusCode::GONE
                        || (status.is_success() && bytes.is_empty()))
                        && !retry_403_awal
                    {
                        retry_403_awal = true;
                        invalidasi_cache(&simpan_ulang, &video_id);
                        let gagal_client = resolved.client.clone().unwrap_or_default();
                        tracing::warn!(
                            video_id = %video_id,
                            client = %gagal_client,
                            http_status = status.as_u16(),
                            "unduh pertama 403/410/EOF; invalidasi cache & fresh resolve ke fallback"
                        );
                        let res = if gagal_client.is_empty() {
                            state.resolver().resolve(&video_id, Quality::High).await
                        } else {
                            state
                                .resolver()
                                .resolve_with_client(
                                    &video_id,
                                    Quality::High,
                                    &format!("exclude:{gagal_client}"),
                                )
                                .await
                        };
                        match res {
                            Ok(r) => {
                                resolved = r;
                                continue;
                            }
                            Err(e) => {
                                tracing::warn!(video_id = %video_id, error = %e, "retry 403/410 gagal");
                                audio.set_error(
                                    gen,
                                    format!("Stream HTTP {status} (retry gagal: {e})"),
                                );
                                return;
                            }
                        }
                    }
                    if !status.is_success() {
                        tracing::warn!(video_id = %video_id, %status, "unduh awal HTTP gagal");
                        audio.set_error(gen, format!("Stream HTTP {status}"));
                        return;
                    }
                    break (status, total, bytes, via_qr);
                };

                if first_bytes.is_empty() {
                    audio.set_error(gen, "Stream kosong (tidak ada byte diterima)".into());
                    return;
                }
                simpan_cache_jika_layak(&simpan_ulang, &video_id, &resolved);
                if play_gen.load(Ordering::SeqCst) != gen {
                    return;
                }

                // Server mengabaikan header Range (200 utuh): masukkan seluruh body lalu selesai.
                if !via_query_range && first_status == reqwest::StatusCode::OK {
                    let sb =
                        audio::PagedSparseBuffer::new(Some(first_bytes.len() as u64), durasi_asli);
                    sb.insert_sequential(&first_bytes);
                    sb.finish();
                    audio.play_stream(gen, sb);
                    return;
                }

                // 2) Jika total_len tidak diketahui: fallback sekuensial aman
                let Some(total_len) = total else {
                    let sb = audio::PagedSparseBuffer::new(None, durasi_asli);
                    let mut offset = first_bytes.len() as u64;
                    let mut pending = first_bytes;
                    let mut next_page_idx: usize = 0;
                    let mut started = false;
                    let mut retried_403 = false;

                    while pending.len() >= audio::PAGE_SIZE {
                        let page_data: Vec<u8> = pending.drain(..audio::PAGE_SIZE).collect();
                        sb.insert_page(next_page_idx, page_data);
                        next_page_idx += 1;
                        if !started {
                            started = true;
                            audio.play_stream(gen, Arc::clone(&sb));
                        }
                    }

                    loop {
                        if play_gen.load(Ordering::SeqCst) != gen || sb.is_aborted() {
                            sb.abort();
                            return;
                        }
                        let res = ambil_rentang(
                            &client,
                            &resolved.url,
                            resolved.user_agent.as_deref(),
                            offset,
                            offset + page_u64 - 1,
                        )
                        .await;
                        match res {
                            Ok((reqwest::StatusCode::RANGE_NOT_SATISFIABLE, _, _, _)) => {
                                if !pending.is_empty() {
                                    sb.insert_page(next_page_idx, std::mem::take(&mut pending));
                                }
                                sb.finish();
                                if !started {
                                    audio.play_stream(gen, Arc::clone(&sb));
                                }
                                return;
                            }
                            Ok((reqwest::StatusCode::FORBIDDEN, _, _, _)) if !retried_403 => {
                                retried_403 = true;
                                if let Ok(r) = state.resolver().resolve(&video_id, Quality::High).await
                                {
                                    resolved = r;
                                    continue;
                                }
                                sb.set_error("Stream HTTP 403".into());
                                audio.set_error(gen, "Stream HTTP 403".into());
                                return;
                            }
                            Ok((s, _, bytes, _)) if s.is_success() => {
                                if bytes.is_empty() {
                                    if !pending.is_empty() {
                                        sb.insert_page(next_page_idx, std::mem::take(&mut pending));
                                    }
                                    sb.finish();
                                    if !started {
                                        audio.play_stream(gen, Arc::clone(&sb));
                                    }
                                    return;
                                }
                                let n = bytes.len() as u64;
                                pending.extend_from_slice(&bytes);
                                offset += n;
                                retried_403 = false;
                                while pending.len() >= audio::PAGE_SIZE {
                                    let page_data: Vec<u8> =
                                        pending.drain(..audio::PAGE_SIZE).collect();
                                    sb.insert_page(next_page_idx, page_data);
                                    next_page_idx += 1;
                                    if !started {
                                        started = true;
                                        audio.play_stream(gen, Arc::clone(&sb));
                                    }
                                }
                                if n < page_u64 {
                                    if !pending.is_empty() {
                                        sb.insert_page(next_page_idx, std::mem::take(&mut pending));
                                    }
                                    sb.finish();
                                    if !started {
                                        audio.play_stream(gen, Arc::clone(&sb));
                                    }
                                    return;
                                }
                            }
                            Ok((s, _, _, _)) => {
                                let msg = format!("Stream HTTP {s}");
                                sb.set_error(msg.clone());
                                audio.set_error(gen, msg);
                                return;
                            }
                            Err(e) => {
                                let msg = format!("Unduh stream gagal: {e}");
                                sb.set_error(msg.clone());
                                audio.set_error(gen, msg);
                                return;
                            }
                        }
                    }
                };

                // Lengkapi halaman 0 jika server mengirim short 206 (< total_len.min(PAGE_SIZE)).
                let page0_end = (page_u64 - 1).min(total_len - 1);
                let page0_expected = (page0_end + 1) as usize;
                if first_bytes.len() < page0_expected {
                    match ambil_halaman_penuh(
                        &client,
                        &resolved.url,
                        resolved.user_agent.as_deref(),
                        0,
                        page0_end,
                        Some(first_bytes),
                        &play_gen,
                        gen,
                        None,
                    )
                    .await
                    {
                        PageFetchOutcome::Complete(full) => first_bytes = full,
                        PageFetchOutcome::Aborted => return,
                        PageFetchOutcome::Forbidden => {
                            audio.set_error(gen, "Stream HTTP 403 saat melengkapi halaman 0".into());
                            return;
                        }
                        PageFetchOutcome::HttpStatus(s) => {
                            audio.set_error(gen, format!("Stream HTTP {s}"));
                            return;
                        }
                        PageFetchOutcome::RangeNotSatisfiable => {
                            audio.set_error(gen, "Stream HTTP 416 saat melengkapi halaman 0".into());
                            return;
                        }
                        PageFetchOutcome::Error(e) => {
                            audio.set_error(gen, format!("Unduh stream gagal: {e}"));
                            return;
                        }
                    }
                }

                let first_len = first_bytes.len() as u64;
                let sb = audio::PagedSparseBuffer::new(Some(total_len), durasi_asli);
                sb.insert_page(0, first_bytes);

                tracing::info!(
                    video_id = %video_id,
                    awal_kb = first_len / 1024,
                    total_kb = total_len / 1024,
                    "mulai streaming audio progresif"
                );
                audio.play_stream(gen, Arc::clone(&sb));
                (sb, total_len)
            };

            // 3) Loop on-demand: prioritas urgent_page (sparse seek) & paralel 2 halaman dalam jendela ~3 menit.
            let mut retried_403_mid = false;
            loop {
                if play_gen.load(Ordering::SeqCst) != gen || sb.is_aborted() {
                    sb.abort();
                    return;
                }

                let pages = sb.next_pages_to_fetch(2);
                if pages.is_empty() {
                    sb.wait_for_demand().await;
                    continue;
                }

                let make_range = |page_idx: usize| -> (u64, u64) {
                    let start = (page_idx as u64) * page_u64;
                    let end = (start + page_u64 - 1).min(total_len - 1);
                    (start, end)
                };

                let outcomes: Vec<(usize, PageFetchOutcome)> = if pages.len() == 2 {
                    let p0 = pages[0];
                    let p1 = pages[1];
                    let (s0, e0) = make_range(p0);
                    let (s1, e1) = make_range(p1);
                    let (o0, o1) = tokio::join!(
                        ambil_halaman_penuh(
                            &client,
                            &resolved.url,
                            resolved.user_agent.as_deref(),
                            s0,
                            e0,
                            None,
                            &play_gen,
                            gen,
                            Some(&sb),
                        ),
                        ambil_halaman_penuh(
                            &client,
                            &resolved.url,
                            resolved.user_agent.as_deref(),
                            s1,
                            e1,
                            None,
                            &play_gen,
                            gen,
                            Some(&sb),
                        ),
                    );
                    vec![(p0, o0), (p1, o1)]
                } else {
                    let p0 = pages[0];
                    let (s0, e0) = make_range(p0);
                    let o0 = ambil_halaman_penuh(
                        &client,
                        &resolved.url,
                        resolved.user_agent.as_deref(),
                        s0,
                        e0,
                        None,
                        &play_gen,
                        gen,
                        Some(&sb),
                    )
                    .await;
                    vec![(p0, o0)]
                };

                let mut need_reresolve = false;
                for (page_idx, outcome) in outcomes {
                    match outcome {
                        PageFetchOutcome::Complete(bytes) => {
                            sb.insert_page(page_idx, bytes);
                            retried_403_mid = false;
                        }
                        PageFetchOutcome::Aborted => {
                            sb.abort();
                            return;
                        }
                        PageFetchOutcome::RangeNotSatisfiable => {
                            sb.finish();
                            return;
                        }
                        PageFetchOutcome::Forbidden => {
                            need_reresolve = true;
                        }
                        PageFetchOutcome::HttpStatus(s) => {
                            let msg = format!("Stream HTTP {s}");
                            tracing::warn!(video_id = %video_id, %s, page_idx, "unduh halaman HTTP gagal");
                            sb.set_error(msg.clone());
                            audio.set_error(gen, msg);
                            return;
                        }
                        PageFetchOutcome::Error(e) => {
                            let msg = format!("Unduh stream gagal: {e}");
                            tracing::warn!(video_id = %video_id, page_idx, error = %e, "unduh halaman gagal");
                            sb.set_error(msg.clone());
                            audio.set_error(gen, msg);
                            return;
                        }
                    }
                }

                if need_reresolve {
                    if !retried_403_mid {
                        retried_403_mid = true;
                        invalidasi_cache(&simpan_ulang, &video_id);
                        let gagal_client = resolved.client.clone().unwrap_or_default();
                        tracing::warn!(
                            video_id = %video_id,
                            client = %gagal_client,
                            "halaman lanjutan 403/410 (URL mungkin kedaluwarsa); invalidasi cache & resolve ulang"
                        );
                        let res = if gagal_client.is_empty() {
                            state.resolver().resolve(&video_id, Quality::High).await
                        } else {
                            state
                                .resolver()
                                .resolve_with_client(
                                    &video_id,
                                    Quality::High,
                                    &format!("exclude:{gagal_client}"),
                                )
                                .await
                        };
                        match res {
                            Ok(r) => {
                                simpan_cache_jika_layak(&simpan_ulang, &video_id, &r);
                                resolved = r;
                                continue;
                            }
                            Err(e) => {
                                let msg = format!("Stream HTTP 403/410 (re-resolve gagal: {e})");
                                sb.set_error(msg.clone());
                                audio.set_error(gen, msg);
                                return;
                            }
                        }
                    } else {
                        let msg = "Stream HTTP 403 setelah re-resolve".to_string();
                        sb.set_error(msg.clone());
                        audio.set_error(gen, msg);
                        return;
                    }
                }
            }
        });
    }

    /// Siapkan URL lagu berikutnya saat lagu aktif ≥75% atau sisa <20 detik.
    ///
    /// `peek_next` sudah menghormati urutan aktif (termasuk shuffle/SMART) dan
    /// mengembalikan `None` untuk repeat-one / akhir antrean, jadi di sini tidak
    /// perlu logika pemilihan lagu sendiri.
    pub(crate) fn maybe_prefetch(&mut self) {
        if !matches!(self.audio_snap.status, PlaybackStatus::Playing) {
            return;
        }
        let durasi = self
            .selected_track
            .as_ref()
            .and_then(|t| t.duration_ms)
            .unwrap_or(0);
        if !kaset_core::prefetch::saatnya_prefetch(self.audio_snap.position_ms, durasi) {
            return;
        }
        // Debounce: jangan sentuh jaringan sebelum lagu baru berumur 8 detik.
        // Skip cepat beruntun = nol request prefetch.
        let debounce_lewat = self
            .prefetch_siap_pada
            .map(|siap| Instant::now() >= siap)
            .unwrap_or(true);
        let cooldown = self.state.resolver().sedang_cooldown();
        if !kaset_core::prefetch::boleh_prefetch(cooldown, debounce_lewat) {
            tracing::debug!(
                cooldown,
                debounce_lewat,
                "prefetch dilewati (debounce/cooldown)"
            );
            return;
        }
        let Some(berikut) = self
            .state
            .with_queue(|q| q.peek_next().map(|it| it.track.clone()))
        else {
            return;
        };
        if self.prefetch_id.as_deref() == Some(berikut.video_id.as_str()) {
            return;
        }
        let sekarang = db::now_ms();
        if self
            .prefetch
            .lock()
            .map(|c| c.ada(&berikut.video_id, sekarang))
            .unwrap_or(false)
        {
            self.prefetch_id = Some(berikut.video_id.clone());
            return;
        }
        self.prefetch_id = Some(berikut.video_id.clone());

        let state = Arc::clone(&self.state);
        let cache = Arc::clone(&self.prefetch);
        let gen_ref = Arc::clone(&self.prefetch_gen);
        let gen = gen_ref.load(Ordering::SeqCst);
        let video_id = berikut.video_id.clone();
        self.rt.spawn(async move {
            if !state.resolver_is_live() {
                state.upgrade_resolver_prefer_aac().await;
            }
            match state.resolver().resolve(&video_id, Quality::High).await {
                Ok(stream) => {
                    // Ganti lagu/pause sejak request ini dimulai → hasil basi.
                    if gen_ref.load(Ordering::SeqCst) != gen {
                        tracing::debug!(video_id = %video_id, "prefetch basi; dibuang");
                        return;
                    }
                    let sekarang = db::now_ms();
                    if stream.is_expired(sekarang) {
                        tracing::warn!(video_id = %video_id, "prefetch kedaluwarsa; dibuang");
                        return;
                    }
                    if let Ok(mut c) = cache.lock() {
                        c.simpan(stream, &video_id, sekarang);
                    }
                    tracing::info!(video_id = %video_id, "prefetch siap");
                }
                Err(_) if state.resolver().sedang_cooldown() => {
                    // Cooldown bot-check: skip diam-diam, bukan error ke UI.
                    tracing::debug!(video_id = %video_id, "prefetch dilewati: cooldown InnerTube");
                }
                Err(e) => tracing::warn!(video_id = %video_id, error = %e, "prefetch gagal"),
            }
        });
    }
}

/// Pilih kandidat mirror: video berbeda, durasi terdekat, toleransi 20 detik.
fn pilih_kandidat_mirror<'a>(
    kandidat: &'a [Track],
    asli: &str,
    durasi: Option<u64>,
) -> Option<&'a Track> {
    let mut terbaik: Option<(&Track, u64)> = None;
    for t in kandidat {
        if t.video_id == asli {
            continue;
        }
        let selisih = match (durasi, t.duration_ms) {
            (Some(a), Some(b)) => a.abs_diff(b),
            (None, _) => 0,
            _ => continue,
        };
        if durasi.is_some() && selisih > 20_000 {
            continue;
        }
        if terbaik.map(|(_, d)| selisih < d).unwrap_or(true) {
            terbaik = Some((t, selisih));
        }
    }
    terbaik.map(|(t, _)| t)
}

/// Cari audio pengganti saat video asli terkunci login YouTube.
async fn resolve_mirror(
    state: &Arc<AppState>,
    title: &str,
    artist: &str,
    durasi: Option<u64>,
    asli: &str,
) -> Result<kaset_core::models::ResolvedStream, String> {
    let query = format!("{title} {artist} audio");
    let hasil = state
        .catalog()
        .search(&query)
        .await
        .map_err(|e| e.to_string())?;
    let pilih = pilih_kandidat_mirror(&hasil.tracks, asli, durasi)
        .ok_or_else(|| "tidak ada kandidat audio yang cocok".to_string())?;
    tracing::info!(asli, mirror = %pilih.video_id, selisih_ms = ?pilih.duration_ms, "memakai audio mirror");
    state
        .resolver()
        .resolve(&pilih.video_id, Quality::High)
        .await
        .map_err(|e| e.to_string())
}

pub(crate) fn is_googlevideo_url(url_str: &str) -> bool {
    url::Url::parse(url_str)
        .ok()
        .and_then(|u| {
            u.host_str().map(|h| {
                h.eq_ignore_ascii_case("googlevideo.com") || h.ends_with(".googlevideo.com")
            })
        })
        .unwrap_or(false)
}

pub(crate) fn extract_clen_from_url(url_str: &str) -> Option<u64> {
    let u = url::Url::parse(url_str).ok()?;
    u.query_pairs()
        .find(|(k, _)| k == "clen")
        .and_then(|(_, v)| v.trim().parse::<u64>().ok())
        .filter(|&n| n > 0)
}

fn with_range_query(url_str: &str, start: u64, end: u64) -> String {
    let Ok(mut u) = url::Url::parse(url_str) else {
        let sep = if url_str.contains('?') { '&' } else { '?' };
        return format!("{url_str}{sep}range={start}-{end}");
    };
    let pairs: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| k != "range")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    {
        let mut q = u.query_pairs_mut();
        q.clear();
        for (k, v) in pairs {
            q.append_pair(&k, &v);
        }
        q.append_pair("range", &format!("{start}-{end}"));
    }
    u.into()
}

#[cfg(test)]
mod tests_mirror {
    use super::*;

    fn trk(id: &str, durasi: Option<u64>) -> Track {
        Track {
            video_id: id.to_string(),
            title: "Judul".into(),
            artist: "Artis".into(),
            album: None,
            duration_ms: durasi,
            cover_key: String::new(),
        }
    }

    #[test]
    fn mirror_memilih_durasi_terdekat_di_bawah_toleransi() {
        let k = vec![
            trk("aaaaaaaaaaa", Some(200_000)),
            trk("bbbbbbbbbbb", Some(215_000)),
            trk("ccccccccccc", Some(260_000)),
        ];
        let pilih = pilih_kandidat_mirror(&k, "zzzzzzzzzzz", Some(210_000)).unwrap();
        assert_eq!(pilih.video_id, "bbbbbbbbbbb");
    }

    #[test]
    fn mirror_menolak_selisih_lebih_20_detik_dan_video_sama() {
        let k = vec![
            trk("aaaaaaaaaaa", Some(210_000)),
            trk("bbbbbbbbbbb", Some(300_000)),
        ];
        assert!(pilih_kandidat_mirror(&k, "aaaaaaaaaaa", Some(210_000)).is_none());
        let k2 = vec![trk("ddddddddddd", Some(260_000))];
        assert!(pilih_kandidat_mirror(&k2, "zzzzzzzzzzz", Some(210_000)).is_none());
    }

    #[test]
    fn mirror_tanpa_durasi_asli_memakai_kandidat_pertama_beda_id() {
        let k = vec![trk("aaaaaaaaaaa", None), trk("bbbbbbbbbbb", Some(100))];
        let pilih = pilih_kandidat_mirror(&k, "aaaaaaaaaaa", None).unwrap();
        assert_eq!(pilih.video_id, "bbbbbbbbbbb");
    }
}

#[cfg(test)]
mod tests_stream_url {
    use super::{extract_clen_from_url, is_googlevideo_url, with_range_query};

    #[test]
    fn deteksi_host_googlevideo() {
        assert!(is_googlevideo_url(
            "https://rr3---sn-4g5e6nsz.googlevideo.com/videoplayback?itag=140"
        ));
        assert!(is_googlevideo_url("https://googlevideo.com/videoplayback"));
        assert!(!is_googlevideo_url("https://example.com/audio.m4a"));
    }

    #[test]
    fn ekstrak_clen_dari_url() {
        assert_eq!(
            extract_clen_from_url(
                "https://rr1.googlevideo.com/videoplayback?itag=140&clen=3449447&mime=audio%2Fmp4"
            ),
            Some(3_449_447)
        );
        assert_eq!(
            extract_clen_from_url("https://rr1.googlevideo.com/videoplayback?itag=140"),
            None
        );
        assert_eq!(
            extract_clen_from_url("https://rr1.googlevideo.com/videoplayback?clen=0"),
            None
        );
    }

    #[test]
    fn with_range_query_tambah_dan_ganti_param_range() {
        let u1 = "https://rr1.googlevideo.com/videoplayback?itag=140&clen=1000";
        let r1 = with_range_query(u1, 0, 524287);
        assert!(r1.contains("itag=140"));
        assert!(r1.contains("clen=1000"));
        assert!(r1.contains("range=0-524287"));

        let u2 = "https://rr1.googlevideo.com/videoplayback?itag=140&range=0-100&clen=1000";
        let r2 = with_range_query(u2, 524288, 1048575);
        assert!(r2.contains("range=524288-1048575"));
        assert!(!r2.contains("range=0-100"));
    }
}
