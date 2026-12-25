//! Mesin audio native Pure Rust (`rodio` + `symphonia`) untuk Kaset Desktop.
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use kaset_core::audio_dsp::AudioSettings;
use kaset_core::deck_sfx::{self, SfxDek};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use tokio::sync::Notify;

use crate::dsp_source::{KontrolDek, KontrolDsp, SumberDek, SumberMentah, Trek};
use crate::perangkat;

/// Laju sintesis SFX dek; rodio me-resample ke laju perangkat.
const SFX_RATE: u32 = 44_100;

/// Ukuran satu halaman buffer sparse (256 KiB).
pub const PAGE_SIZE: usize = 256 * 1024;
/// Batas maksimum halaman yang disimpan di RAM per lagu aktif (~12 MiB).
const MAX_CACHED_PAGES: usize = 48;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackStatus {
    Idle,
    Loading,
    Playing,
    Paused,
    Error(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioSnapshot {
    pub generation: u64,
    pub status: PlaybackStatus,
    pub position_ms: u64,
    /// True sekali saja saat lagu selesai diputar alami sampai habis.
    pub finished: bool,
    /// Volume aktif (0.0..=1.0). Disimpan di snapshot agar UI bisa menampilkan
    /// level tanpa perlu bertanya ke thread audio.
    pub volume: f32,
    /// `loudnessDb` lagu aktif (untuk info gain di panel audio).
    pub loudness_db: Option<f32>,
    /// Durasi lagu aktif (`0` = tidak diketahui); pemicu crossfade. Diisi
    /// metadata, atau hasil probe decoder bila metadata kosong.
    pub durasi_ms: u64,
    /// Titik mulai (ms) untuk stream yang sedang disiapkan (lanjut posisi).
    pub mulai_ms: u64,
    /// Token lagu titipan yang baru saja mengambil alih (gapless/crossfade).
    pub pindah: Option<u64>,
    /// Perangkat keluaran hilang (headset dicabut, Bluetooth putus, tidak ada
    /// speaker) dan belum dibuka ulang. Mesin sudah menjeda dan membuang
    /// stream matinya; `Play` harus memulai ulang lagu dari posisi tersimpan.
    pub perangkat_hilang: bool,
}

impl Default for AudioSnapshot {
    fn default() -> Self {
        Self {
            generation: 0,
            status: PlaybackStatus::Idle,
            position_ms: 0,
            finished: false,
            volume: 0.85,
            loudness_db: None,
            durasi_ms: 0,
            mulai_ms: 0,
            pindah: None,
            perangkat_hilang: false,
        }
    }
}

enum AudioCmd {
    PlayBytes {
        generation: u64,
        bytes: Vec<u8>,
    },
    PlayStream {
        generation: u64,
        stream: Arc<PagedSparseBuffer>,
    },
    SetPaused(bool),
    Stop(Option<u64>),
    SetVolume(f32),
    /// Seek absolut ke posisi milidetik.
    Seek(i64),
    /// Bunyikan suara mekanik dek di atas audio yang sedang jalan.
    Sfx(SfxDek),
    /// Titipkan lagu berikutnya untuk disambung.
    Siapkan(Box<Titipan>),
    BatalSiapkan,
    AturFade(u64),
}

/// Lagu titipan di thread audio: (token, loudness, durasi ms, stream).
type CatatanTitipan = (u64, Option<f32>, u64, Option<Arc<PagedSparseBuffer>>);

/// Data lagu berikutnya: selalu **sudah lengkap di memori**, supaya callback
/// audio tidak pernah menunggu jaringan di tengah sambungan.
pub enum SumberTitipan {
    /// Berkas unduhan offline.
    Berkas(Vec<u8>),
    /// Stream online yang sudah diunduh utuh.
    Stream(Arc<PagedSparseBuffer>),
}

/// Permintaan sambung: lagu + keterangan yang berlaku begitu ia mengambil alih.
pub struct Titipan {
    pub generation: u64,
    pub token: u64,
    pub sumber: SumberTitipan,
    pub loudness_db: Option<f32>,
    pub durasi_ms: u64,
    pub fade_ms: u64,
}

/// Laju sampel perangkat keluaran; dek dicampur langsung di laju ini.
fn laju_perangkat() -> u32 {
    use rodio::cpal::traits::HostTrait;
    rodio::cpal::default_host()
        .default_output_device()
        .and_then(|d| rodio::DeviceTrait::default_output_config(&d).ok())
        .map(|c| c.sample_rate().0)
        .filter(|hz| (8_000..=384_000).contains(hz))
        .unwrap_or(48_000)
}

/// Stream keluaran yang sedang terbuka di perangkat bawaan.
struct Keluaran {
    /// Wajib dipegang: stream berhenti begitu ini di-drop.
    _stream: OutputStream,
    handle: OutputStreamHandle,
    laju: u32,
    nama: Option<String>,
}

impl Keluaran {
    /// Buka stream di perangkat bawaan **saat ini**. Tidak pernah panik;
    /// tanpa perangkat hasilnya `Err`.
    fn buka() -> Result<Self, String> {
        let nama =
            perangkat::nama_terpantau(perangkat::nama_bawaan(), perangkat::baca_daftar().as_ref());
        let laju = laju_perangkat();
        match std::panic::catch_unwind(OutputStream::try_default) {
            Ok(Ok((stream, handle))) => Ok(Self {
                _stream: stream,
                handle,
                laju,
                nama,
            }),
            Ok(Err(e)) => Err(e.to_string()),
            Err(p) => Err(format!("panic buka perangkat: {}", panik_message(&p))),
        }
    }
}

/// Pastikan ada stream keluaran yang hidup sebelum lagu baru dimulai. Stream
/// yang perangkatnya sudah tidak ada dibuang dan dibuka ulang di perangkat
/// bawaan sekarang. `false` = tidak ada perangkat; status `generation`
/// dijadikan galat (bukan panik, thread tetap hidup).
fn pastikan_keluaran(
    keluaran: &mut Option<Keluaran>,
    pantau: &mut Option<perangkat::Pantau>,
    laju: &mut u32,
    state: &Mutex<AudioSnapshot>,
    generation: u64,
    kini_ms: u64,
) -> bool {
    let mati = match (keluaran.as_ref(), perangkat::baca_daftar()) {
        (Some(k), Some(daftar)) => k
            .nama
            .as_deref()
            .is_some_and(|n| !daftar.semua.iter().any(|x| x == n)),
        _ => false,
    };
    if mati {
        tracing::info!("perangkat audio lama sudah tidak ada; membuka ulang");
        *keluaran = None;
    }
    if keluaran.is_none() {
        match Keluaran::buka() {
            Ok(k) => {
                tracing::info!(perangkat = ?k.nama, laju = k.laju, "perangkat audio dibuka");
                *laju = k.laju;
                *pantau = Some(perangkat::Pantau::baru(k.nama.clone(), kini_ms));
                *keluaran = Some(k);
            }
            Err(e) => {
                tracing::warn!(error = %e, "perangkat audio tidak tersedia");
                if let Ok(mut s) = state.lock() {
                    s.perangkat_hilang = true;
                    if s.generation == generation {
                        s.status =
                            PlaybackStatus::Error(format!("Perangkat audio tidak tersedia: {e}"));
                        s.finished = false;
                    }
                }
                return false;
            }
        }
    }
    true
}

/// Buat `Sink` baru berisi dek dengan satu lagu aktif.
fn buat_dek(
    handle: &OutputStreamHandle,
    trek: Trek,
    laju: u32,
    dsp: &Arc<KontrolDsp>,
    volume: f32,
    mulai_ms: u64,
) -> Result<(Sink, Arc<KontrolDek>, u64), String> {
    let sink = Sink::try_new(handle).map_err(|e| format!("sink audio: {e}"))?;
    sink.set_volume(volume);
    let kendali = Arc::new(KontrolDek::default());
    let mut sumber = SumberDek::baru(trek, laju, Arc::clone(&kendali), Arc::clone(dsp));
    // Seek SEBELUM masuk sink: tidak ada satu pun sampel dari awal lagu yang
    // sempat berbunyi, dan thread audio tidak menunggu callback mixer.
    let mut mulai = 0;
    if mulai_ms > 0 {
        match sumber.try_seek(Duration::from_millis(mulai_ms)) {
            Ok(()) => mulai = mulai_ms,
            Err(e) => tracing::warn!(mulai_ms, error = %e, "lanjut posisi gagal; mulai dari awal"),
        }
    }
    sink.append(sumber);
    Ok((sink, kendali, mulai))
}

/// `(loudnessDb, durasi, mulai)` lagu yang sedang disiapkan engine.
fn info_lagu(state: &Mutex<AudioSnapshot>) -> (Option<f32>, u64, u64) {
    state
        .lock()
        .map(|s| (s.loudness_db, s.durasi_ms, s.mulai_ms))
        .unwrap_or((None, 0, 0))
}

/// Sumber audio yang bisa dibaca + di-seek, dibungkus trait object supaya
/// decode in-memory (`Cursor`) dan file temporer punya tipe `Decoder` yang sama.
/// Bound `Send + Sync + 'static` mengikuti `Decoder::new` rodio 0.20.
trait SumberAudio: std::io::Read + std::io::Seek + Send + Sync {}
impl<T: std::io::Read + std::io::Seek + Send + Sync> SumberAudio for T {}

/// Ubah payload panic jadi teks berguna untuk log/status.
fn panik_message(p: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic tak dikenal".to_string()
    }
}

fn compute_window_pages(total_len: Option<u64>, duration_ms: Option<u64>) -> usize {
    if let (Some(total), Some(dur)) = (total_len, duration_ms) {
        if total > 0 && dur > 0 {
            let bytes = ((total as u128 * 180_000) / (dur as u128)) as u64;
            let clamped = bytes.clamp(2 * 1024 * 1024, 6 * 1024 * 1024);
            return ((clamped as usize).div_ceil(PAGE_SIZE)).max(2);
        }
    }
    16
}

#[derive(Default)]
struct BufState {
    pages: BTreeMap<usize, Vec<u8>>,
    total_len: Option<u64>,
    seq_next_page: usize,
    reader_pos: u64,
    urgent_page: Option<usize>,
    window_pages: usize,
    eof: bool,
    aborted: bool,
    error: Option<String>,
}

/// Buffer halaman sparse dengan jendela baca-maju ~3 menit dan dukungan
/// on-demand sparse seek (download hanya halaman yang dibutuhkan).
pub struct PagedSparseBuffer {
    state: Mutex<BufState>,
    reader_cv: Condvar,
    downloader_notify: Arc<Notify>,
}

fn expected_page_len(total_len: Option<u64>, page_idx: usize) -> usize {
    match total_len {
        Some(total) => {
            let start = (page_idx as u64).saturating_mul(PAGE_SIZE as u64);
            if start >= total {
                0
            } else {
                ((total - start) as usize).min(PAGE_SIZE)
            }
        }
        None => PAGE_SIZE,
    }
}

fn is_page_complete(st: &BufState, page_idx: usize) -> bool {
    let expected = expected_page_len(st.total_len, page_idx);
    if expected == 0 {
        return true;
    }
    st.pages
        .get(&page_idx)
        .map(|p| st.eof || p.len() >= expected)
        .unwrap_or(false)
}

impl PagedSparseBuffer {
    /// Buffer yang isinya sudah lengkap: tidak ada pengunduh, tidak ada eviksi,
    /// dan pembacaan tidak pernah menunggu.
    pub fn dari_lengkap(data: &[u8], duration_ms: Option<u64>) -> Arc<Self> {
        let buf = Self::new(Some(data.len() as u64), duration_ms);
        {
            let mut st = buf.state.lock().unwrap_or_else(|e| e.into_inner());
            for (i, halaman) in data.chunks(PAGE_SIZE).enumerate() {
                st.pages.insert(i, halaman.to_vec());
                st.seq_next_page = i + 1;
            }
            st.eof = true;
        }
        buf
    }

    pub fn new(total_len: Option<u64>, duration_ms: Option<u64>) -> Arc<Self> {
        let st = BufState {
            total_len,
            window_pages: compute_window_pages(total_len, duration_ms),
            ..BufState::default()
        };
        Arc::new(Self {
            state: Mutex::new(st),
            reader_cv: Condvar::new(),
            downloader_notify: Arc::new(Notify::new()),
        })
    }

    /// Sisipkan satu halaman (`page_idx * PAGE_SIZE`) dan jalankan eviction
    /// bila jumlah halaman di RAM melebihi `MAX_CACHED_PAGES`.
    pub fn insert_page(&self, page_idx: usize, data: Vec<u8>) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.aborted {
            return;
        }
        st.pages.insert(page_idx, data);
        st.seq_next_page = st.seq_next_page.max(page_idx + 1);
        if st.urgent_page == Some(page_idx) && is_page_complete(&st, page_idx) {
            st.urgent_page = None;
        }

        while st.pages.len() > MAX_CACHED_PAGES {
            let reader_page = (st.reader_pos as usize) / PAGE_SIZE;
            let min_keep = reader_page.saturating_sub(2);
            let max_keep = reader_page.saturating_add(st.window_pages);
            let urgent = st.urgent_page;

            let victim = st
                .pages
                .keys()
                .copied()
                .filter(|&k| k != 0 && Some(k) != urgent && !(k >= min_keep && k <= max_keep))
                .max_by_key(|&k| k.abs_diff(reader_page));

            match victim {
                Some(k) => {
                    st.pages.remove(&k);
                }
                None => break,
            }
        }
        self.reader_cv.notify_all();
    }

    /// Jalur sekuensial untuk respons `200 OK` atau panjang berkas tak diketahui.
    pub fn insert_sequential(&self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }
        let mut rest = chunk;
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.aborted {
                return;
            }
            if st.seq_next_page > 0 {
                let last_idx = st.seq_next_page - 1;
                if let Some(last_page) = st.pages.get_mut(&last_idx) {
                    if last_page.len() < PAGE_SIZE {
                        let need = (PAGE_SIZE - last_page.len()).min(rest.len());
                        last_page.extend_from_slice(&rest[..need]);
                        rest = &rest[need..];
                        if st.urgent_page == Some(last_idx) && is_page_complete(&st, last_idx) {
                            st.urgent_page = None;
                        }
                        self.reader_cv.notify_all();
                    }
                }
            }
        }
        for slice in rest.chunks(PAGE_SIZE) {
            let page_idx = {
                let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if st.aborted {
                    return;
                }
                st.seq_next_page
            };
            self.insert_page(page_idx, slice.to_vec());
        }
    }

    fn collect_pages_to_fetch(st: &BufState, max_count: usize) -> Vec<usize> {
        if max_count == 0 || st.aborted || st.error.is_some() || st.eof {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(max_count);
        if let Some(u) = st.urgent_page {
            if !is_page_complete(st, u) {
                out.push(u);
                if out.len() >= max_count {
                    return out;
                }
            }
        }
        let reader_page = (st.reader_pos as usize) / PAGE_SIZE;
        let Some(total) = st.total_len else {
            if !out.contains(&st.seq_next_page) {
                out.push(st.seq_next_page);
            }
            return out;
        };
        if total == 0 {
            return out;
        }
        let last_page = ((total - 1) as usize) / PAGE_SIZE;
        let end_page = last_page.min(reader_page.saturating_add(st.window_pages));
        for p in reader_page..=end_page {
            if !is_page_complete(st, p) && !out.contains(&p) {
                out.push(p);
                if out.len() >= max_count {
                    break;
                }
            }
        }
        out
    }

    /// Tentukan hingga `max_count` halaman berikutnya untuk diunduh
    /// (`urgent_page` dulu, lalu jendela read-ahead ~3 menit di depan `reader_pos`).
    pub fn next_pages_to_fetch(&self, max_count: usize) -> Vec<usize> {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Self::collect_pages_to_fetch(&st, max_count)
    }

    #[cfg(test)]
    pub fn next_page_to_fetch(&self) -> Option<usize> {
        self.next_pages_to_fetch(1).into_iter().next()
    }

    /// Tunggu permintaan baru tanpa celah lost-wakeup (`enable()` sebelum cek ulang).
    pub async fn wait_for_demand(&self) {
        let notified = self.downloader_notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.aborted
                || st.error.is_some()
                || st.eof
                || !Self::collect_pages_to_fetch(&st, 1).is_empty()
            {
                return;
            }
        }
        notified.await;
    }

    pub fn finish(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.eof = true;
        st.urgent_page = None;
        self.reader_cv.notify_all();
        self.downloader_notify.notify_waiters();
    }

    pub fn set_error(&self, msg: String) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.error = Some(msg);
        self.reader_cv.notify_all();
        self.downloader_notify.notify_waiters();
    }

    pub fn abort(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.aborted = true;
        self.reader_cv.notify_all();
        self.downloader_notify.notify_waiters();
    }

    pub fn is_aborted(&self) -> bool {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.aborted
    }

    pub fn total_len(&self) -> Option<u64> {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.total_len
    }

    pub fn page0_bytes(&self) -> Option<Vec<u8>> {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.pages.get(&0).cloned()
    }

    fn read_at_blocking(&self, pos: &mut u64, out: &mut [u8]) -> std::io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if st.aborted {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "stream aborted",
                ));
            }
            if let Some(ref msg) = st.error {
                return Err(std::io::Error::other(msg.clone()));
            }
            if let Some(total) = st.total_len {
                if *pos >= total {
                    return Ok(0);
                }
            }

            let page_idx = (*pos as usize) / PAGE_SIZE;
            let in_page = (*pos as usize) % PAGE_SIZE;

            if let Some(page) = st.pages.get(&page_idx) {
                if in_page < page.len() {
                    let avail = &page[in_page..];
                    let n = avail.len().min(out.len());
                    out[..n].copy_from_slice(&avail[..n]);

                    let old_page = (st.reader_pos as usize) / PAGE_SIZE;
                    *pos += n as u64;
                    st.reader_pos = *pos;
                    let new_page = (st.reader_pos as usize) / PAGE_SIZE;
                    if new_page != old_page {
                        self.downloader_notify.notify_one();
                    }
                    return Ok(n);
                } else if st.eof {
                    return Ok(0);
                }
            }

            if st.eof {
                return Ok(0);
            }

            st.urgent_page = Some(page_idx);
            st.reader_pos = *pos;
            self.downloader_notify.notify_one();
            st = self.reader_cv.wait(st).unwrap_or_else(|e| e.into_inner());
        }
    }

    #[cfg(test)]
    pub fn set_reader_pos_for_test(&self, pos: u64) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.reader_pos = pos;
        self.downloader_notify.notify_one();
    }
}

/// `MediaSource` seekable yang membaca dari `PagedSparseBuffer` secara progresif.
pub struct ProgressiveMediaSource {
    buf: Arc<PagedSparseBuffer>,
    pos: u64,
}

impl ProgressiveMediaSource {
    pub fn new(buf: Arc<PagedSparseBuffer>) -> Self {
        Self { buf, pos: 0 }
    }
}

impl Read for ProgressiveMediaSource {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        self.buf.read_at_blocking(&mut self.pos, out)
    }
}

impl Seek for ProgressiveMediaSource {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let st = self.buf.state.lock().unwrap_or_else(|e| e.into_inner());
        let next: i128 = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(d) => (self.pos as i128) + (d as i128),
            SeekFrom::End(d) => {
                let Some(total) = st.total_len else {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "total_len unknown for SeekFrom::End",
                    ));
                };
                (total as i128) + (d as i128)
            }
        };
        if next < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "negative seek position",
            ));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}

impl MediaSource for ProgressiveMediaSource {
    fn is_seekable(&self) -> bool {
        // Wajib false saat probe stream online supaya `symphonia-format-isomp4`
        // berhenti di header awal (`ftyp`+`moov`+`sidx`) tanpa men-scan `moof`
        // hingga EOF sebelum sampel PCM pertama keluar.
        false
    }

    fn byte_len(&self) -> Option<u64> {
        self.buf.total_len()
    }
}

/// Sumber byte in-memory yang MELAPORKAN panjangnya lewat `byte_len()`.
///
/// Inilah inti perbaikan bug symphonia/rodio: `rodio::Decoder` membungkus
/// `Read + Seek` dengan `byte_len() = None`, padahal `symphonia-format-isomp4`
/// WAJIB tahu panjang berkas saat init (`demuxer.rs`: `mss.byte_len()
/// .ok_or(SeekError)`). Tanpa panjang → `SeekError` → `unreachable!()` di rodio.
/// Dengan menyediakan `byte_len()` yang benar, MP4/AAC YouTube ter-dekode normal.
struct ByteSource {
    data: Cursor<Vec<u8>>,
    len: u64,
}

impl ByteSource {
    fn new(v: Vec<u8>) -> Self {
        let len = v.len() as u64;
        Self {
            data: Cursor::new(v),
            len,
        }
    }
}

impl std::io::Read for ByteSource {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.data.read(buf)
    }
}

impl std::io::Seek for ByteSource {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.data.seek(pos)
    }
}

impl MediaSource for ByteSource {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

/// Satu entri segmen media pada box `sidx` ISO BMFF (ISO/IEC 14496-12).
#[derive(Debug, Clone, PartialEq)]
pub struct SidxSegment {
    pub start_time_secs: f64,
    pub duration_secs: f64,
    pub byte_offset: u64,
    pub size: u32,
}

/// Indeks seek ringan untuk fragmented MP4: menyimpan header inisial (`ftyp`+`moov`)
/// dan daftar segmen hasil parsing box `sidx` di awal halaman 0.
#[derive(Debug, Clone)]
pub struct Fmp4SeekIndex {
    pub init_bytes: Vec<u8>,
    pub segments: Vec<SidxSegment>,
}

impl Fmp4SeekIndex {
    /// Cari segmen terakhir dengan `start_time_secs <= target_secs` secara O(log N).
    pub fn find_segment(&self, target_secs: f64) -> Option<&SidxSegment> {
        if self.segments.is_empty() {
            return None;
        }
        let target = if target_secs.is_finite() {
            target_secs.max(0.0)
        } else {
            0.0
        };
        let idx = self
            .segments
            .partition_point(|seg| seg.start_time_secs <= target);
        Some(&self.segments[idx.saturating_sub(1)])
    }
}

fn read_u16_be(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off + 2)
        .map(|s| u16::from_be_bytes([s[0], s[1]]))
}

fn read_u32_be(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4)
        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64_be(b: &[u8], off: usize) -> Option<u64> {
    b.get(off..off + 8)
        .map(|s| u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

fn parse_sidx_payload(
    payload: &[u8],
    sidx_end_offset: u64,
    out: &mut Vec<SidxSegment>,
) -> Option<()> {
    if payload.len() < 12 {
        return None;
    }
    let version = payload[0];
    let mut p = 4usize; // version (1) + flags (3)
    p += 4; // reference_id
    let timescale = read_u32_be(payload, p)?;
    if timescale == 0 {
        return None;
    }
    p += 4;

    let (earliest_pts, first_offset) = match version {
        0 => {
            let ept = read_u32_be(payload, p)? as u64;
            let fo = read_u32_be(payload, p + 4)? as u64;
            p += 8;
            (ept, fo)
        }
        1 => {
            let ept = read_u64_be(payload, p)?;
            let fo = read_u64_be(payload, p + 8)?;
            p += 16;
            (ept, fo)
        }
        _ => return None,
    };

    p += 2; // reserved
    let reference_count = read_u16_be(payload, p)? as usize;
    p += 2;

    let mut cur_offset = sidx_end_offset.checked_add(first_offset)?;
    let mut cur_time = earliest_pts;
    let ts_f64 = timescale as f64;

    for _ in 0..reference_count {
        if p + 12 > payload.len() {
            break;
        }
        let word0 = read_u32_be(payload, p)?;
        let ref_type = (word0 >> 31) & 1;
        let referenced_size = word0 & 0x7FFF_FFFF;
        let subsegment_duration = read_u32_be(payload, p + 4)?;
        p += 12;

        if ref_type == 0 {
            out.push(SidxSegment {
                start_time_secs: (cur_time as f64) / ts_f64,
                duration_secs: (subsegment_duration as f64) / ts_f64,
                byte_offset: cur_offset,
                size: referenced_size,
            });
        }
        cur_offset = cur_offset.checked_add(referenced_size as u64)?;
        cur_time = cur_time.checked_add(subsegment_duration as u64)?;
    }

    Some(())
}

/// Parse box MP4 top-level (`ftyp`, `moov`, `sidx` versi 0/1) dari awalan halaman 0.
pub fn parse_fmp4_seek_index(prefix: &[u8]) -> Option<Fmp4SeekIndex> {
    let mut init_bytes = Vec::new();
    let mut segments = Vec::new();
    let mut offset = 0usize;

    while offset + 8 <= prefix.len() {
        let size32 = read_u32_be(prefix, offset)? as usize;
        let btype = &prefix[offset + 4..offset + 8];
        let (box_size, header_len) = if size32 == 1 {
            if offset + 16 > prefix.len() {
                break;
            }
            let size64 = read_u64_be(prefix, offset + 8)?;
            let Ok(sz) = usize::try_from(size64) else {
                break;
            };
            (sz, 16usize)
        } else if size32 == 0 {
            break;
        } else {
            (size32, 8usize)
        };

        if box_size < header_len || offset.saturating_add(box_size) > prefix.len() {
            break;
        }

        if btype == b"ftyp" || btype == b"moov" {
            init_bytes.extend_from_slice(&prefix[offset..offset + box_size]);
        } else if btype == b"sidx" {
            let payload = &prefix[offset + header_len..offset + box_size];
            let sidx_end_offset = (offset + box_size) as u64;
            let _ = parse_sidx_payload(payload, sidx_end_offset, &mut segments);
        } else if btype == b"moof" || btype == b"mdat" {
            break;
        }

        offset += box_size;
    }

    if init_bytes.is_empty() || segments.is_empty() {
        return None;
    }

    Some(Fmp4SeekIndex {
        init_bytes,
        segments,
    })
}

/// `MediaSource` virtual non-seekable untuk lompat instan ke offset fragmen `moof`
/// tertentu: menyajikan `init_bytes` (`ftyp`+`moov`) di awal lalu membaca langsung
/// dari `frag_byte_offset` pada `PagedSparseBuffer` (memicu `urgent_page` target).
pub struct SplicedFmp4Source {
    init_bytes: Arc<Vec<u8>>,
    buf: Arc<PagedSparseBuffer>,
    frag_byte_offset: u64,
    pos: u64,
}

impl SplicedFmp4Source {
    pub fn new(
        init_bytes: Arc<Vec<u8>>,
        buf: Arc<PagedSparseBuffer>,
        frag_byte_offset: u64,
    ) -> Self {
        Self {
            init_bytes,
            buf,
            frag_byte_offset,
            pos: 0,
        }
    }
}

impl Read for SplicedFmp4Source {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let init_len = self.init_bytes.len() as u64;
        if self.pos < init_len {
            let start = self.pos as usize;
            let avail = &self.init_bytes[start..];
            let n = avail.len().min(out.len());
            out[..n].copy_from_slice(&avail[..n]);
            self.pos += n as u64;
            return Ok(n);
        }

        let mut phys_pos = self
            .frag_byte_offset
            .saturating_add(self.pos.saturating_sub(init_len));
        let start_phys = phys_pos;
        let n = self.buf.read_at_blocking(&mut phys_pos, out)?;
        let advanced = phys_pos.saturating_sub(start_phys).max(n as u64);
        self.pos += advanced;
        Ok(n)
    }
}

impl Seek for SplicedFmp4Source {
    fn seek(&mut self, _pos: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "spliced fmp4 stream is not seekable",
        ))
    }
}

impl MediaSource for SplicedFmp4Source {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

struct ProbedSymphonia {
    format: Box<dyn symphonia::core::formats::FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track_id: u32,
    time_base: Option<symphonia::core::units::TimeBase>,
    sample_rate: u32,
    channels: u16,
    duration: Option<Duration>,
}

fn probe_symphonia(ms: Box<dyn MediaSource>) -> Result<ProbedSymphonia, String> {
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let mss = MediaSourceStream::new(ms, Default::default());
    let probed = symphonia::default::get_probe()
        .format(
            &Hint::new(),
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("probe: {e}"))?;

    let format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| "tidak ada track audio".to_string())?;
    let track_id = track.id;
    let params = track.codec_params.clone();

    let decoder = symphonia::default::get_codecs()
        .make(&params, &DecoderOptions::default())
        .map_err(|e| format!("codec: {e}"))?;

    let time_base = params.time_base;
    let sample_rate = params.sample_rate.unwrap_or(44_100);
    let channels = params.channels.map(|c| c.count() as u16).unwrap_or(2);
    let duration = params.n_frames.and_then(|n| {
        time_base.map(|tb| {
            let t = tb.calc_time(n);
            Duration::from_secs(t.seconds) + Duration::from_secs_f64(t.frac)
        })
    });

    Ok(ProbedSymphonia {
        format,
        decoder,
        track_id,
        time_base,
        sample_rate,
        channels,
        duration,
    })
}

// Parameter decoder dan buffer diteruskan terpisah agar pemanggil tidak perlu
// membuat struct perantara di setiap paket audio.
#[allow(clippy::too_many_arguments)]
fn decode_packet_into(
    format: &mut dyn symphonia::core::formats::FormatReader,
    decoder: &mut dyn symphonia::core::codecs::Decoder,
    track_id: u32,
    time_base: Option<symphonia::core::units::TimeBase>,
    skip_until: Option<(f64, f64)>, // (target_abs_secs, seg_start_secs)
    samples: &mut Vec<f32>,
    sample_rate: &mut u32,
    channels: &mut u16,
) -> Result<bool, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::errors::Error as SymError;

    samples.clear();
    let mut abs_ts_mode: Option<bool> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(ref e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Ok(false);
            }
            Err(SymError::ResetRequired) => return Ok(false),
            Err(e) => return Err(format!("packet: {e}")),
        };
        if packet.track_id() != track_id {
            continue;
        }

        if let Some((target_abs, seg_start)) = skip_until {
            if let Some(tb) = time_base {
                let t = tb.calc_time(packet.ts);
                let pkt_secs = (t.seconds as f64) + t.frac;
                let is_abs = *abs_ts_mode.get_or_insert(pkt_secs + 1.0 >= seg_start);
                let threshold = if is_abs {
                    target_abs - 0.05
                } else {
                    (target_abs - seg_start).max(0.0) - 0.05
                };
                if pkt_secs < threshold {
                    let _ = decoder.decode(&packet);
                    continue;
                }
            }
        }

        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                *sample_rate = spec.rate;
                *channels = spec.channels.count() as u16;
                let cap = decoded.capacity() as u64;
                if cap == 0 {
                    continue;
                }
                let mut sbuf = SampleBuffer::<f32>::new(cap, spec);
                sbuf.copy_interleaved_ref(decoded);
                samples.extend_from_slice(sbuf.samples());
                if !samples.is_empty() {
                    return Ok(true);
                }
            }
            // Frame rusak: lewati, jangan gagalkan seluruh lagu.
            Err(SymError::DecodeError(_)) => continue,
            Err(e) => return Err(format!("decode: {e}")),
        }
    }
}

/// Decoder streaming berbasis Symphonia yang mengimplementasikan `rodio::Source`
/// dan mendekode paket audio secara on-demand tanpa memuat seluruh PCM ke RAM.
pub struct SymphoniaStreamSource {
    format: Box<dyn symphonia::core::formats::FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track_id: u32,
    sample_rate: u32,
    channels: u16,
    duration: Option<Duration>,
    samples: Vec<f32>,
    sample_idx: usize,
    stream_seek: Option<(Arc<PagedSparseBuffer>, Arc<Fmp4SeekIndex>)>,
}

impl SymphoniaStreamSource {
    pub fn from_media_source(ms: Box<dyn MediaSource>) -> Result<Self, String> {
        let probed = probe_symphonia(ms)?;
        let mut src = Self {
            format: probed.format,
            decoder: probed.decoder,
            track_id: probed.track_id,
            sample_rate: probed.sample_rate,
            channels: probed.channels,
            duration: probed.duration,
            samples: Vec::new(),
            sample_idx: 0,
            stream_seek: None,
        };

        // Dekode paket pertama saat init supaya `sample_rate` & `channels`
        // terisi akurat dan memastikan stream benar-benar bisa di-decode.
        if !src.decode_next_packet()? {
            return Err("tidak ada sample terdekode".to_string());
        }
        Ok(src)
    }

    pub fn from_paged_stream(buf: Arc<PagedSparseBuffer>) -> Result<Self, String> {
        let seek_index = buf
            .page0_bytes()
            .and_then(|p0| parse_fmp4_seek_index(&p0))
            .map(Arc::new);
        let ms: Box<dyn MediaSource> = Box::new(ProgressiveMediaSource::new(Arc::clone(&buf)));
        let mut src = Self::from_media_source(ms)?;
        if let Some(idx) = seek_index {
            src.stream_seek = Some((buf, idx));
        }
        Ok(src)
    }

    /// Durasi dari indeks segmen fMP4 (hanya stream yang punya `sidx`).
    fn durasi_indeks_ms(&self) -> Option<u64> {
        let (_, indeks) = self.stream_seek.as_ref()?;
        let detik: f64 = indeks.segments.iter().map(|s| s.duration_secs).sum();
        (detik > 0.0).then_some((detik * 1_000.0) as u64)
    }

    fn decode_next_packet(&mut self) -> Result<bool, String> {
        self.sample_idx = 0;
        decode_packet_into(
            &mut *self.format,
            &mut *self.decoder,
            self.track_id,
            None,
            None,
            &mut self.samples,
            &mut self.sample_rate,
            &mut self.channels,
        )
    }
}

impl Iterator for SymphoniaStreamSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.sample_idx >= self.samples.len() {
            match self.decode_next_packet() {
                Ok(true) => {}
                Ok(false) => return None,
                Err(e) => {
                    tracing::debug!(error = %e, "symphonia streaming berhenti");
                    return None;
                }
            }
        }
        let s = self.samples.get(self.sample_idx).copied();
        self.sample_idx += 1;
        s
    }
}

impl Source for SymphoniaStreamSource {
    fn current_frame_len(&self) -> Option<usize> {
        let rem = self.samples.len().saturating_sub(self.sample_idx);
        if rem > 0 {
            Some(rem)
        } else {
            None
        }
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        if let Some((ref buf, ref index)) = self.stream_seek {
            let not_supported = || rodio::source::SeekError::NotSupported {
                underlying_source: std::any::type_name::<Self>(),
            };
            let target_secs = pos.as_secs_f64();
            let seg = index.find_segment(target_secs).ok_or_else(not_supported)?;
            let spliced = SplicedFmp4Source::new(
                Arc::new(index.init_bytes.clone()),
                Arc::clone(buf),
                seg.byte_offset,
            );
            let mut probed = probe_symphonia(Box::new(spliced)).map_err(|_| not_supported())?;
            let mut new_samples = Vec::new();
            let mut rate = probed.sample_rate;
            let mut ch = probed.channels;
            let skip_until = if (target_secs - seg.start_time_secs).max(0.0) > 0.05 {
                Some((target_secs, seg.start_time_secs))
            } else {
                None
            };
            decode_packet_into(
                &mut *probed.format,
                &mut *probed.decoder,
                probed.track_id,
                probed.time_base,
                skip_until,
                &mut new_samples,
                &mut rate,
                &mut ch,
            )
            .map_err(|_| not_supported())?;

            self.format = probed.format;
            self.decoder = probed.decoder;
            self.track_id = probed.track_id;
            self.sample_rate = rate;
            self.channels = ch;
            self.samples = new_samples;
            self.sample_idx = 0;
            return Ok(());
        }

        use symphonia::core::formats::{SeekMode, SeekTo};
        use symphonia::core::units::Time;

        let time = Time::new(pos.as_secs(), pos.subsec_nanos() as f64 / 1_000_000_000.0);
        self.format
            .seek(
                SeekMode::Coarse,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|_| rodio::source::SeekError::NotSupported {
                underlying_source: std::any::type_name::<Self>(),
            })?;
        self.decoder.reset();
        self.samples.clear();
        self.sample_idx = 0;
        Ok(())
    }
}

/// Hasil akhir yang bisa diappend ke `Sink` rodio, apa pun jalur dekodenya.
enum PlaySource {
    /// `rodio::Decoder` biasa (WAV/MP3 dan MP4 yang tidak memicu bug).
    /// Di-box supaya varian ini tidak membuat seluruh enum sebesar decoder.
    Native(Box<Decoder<Box<dyn SumberAudio>>>),
    /// Streaming decoder symphonia langsung (on-demand per paket).
    Symphonia(Box<SymphoniaStreamSource>),
}

impl PlaySource {
    /// Jadikan lagu dek. Durasi dari indeks `sidx` (tepat) mengalahkan metadata.
    fn jadi_trek(
        self,
        laju: u32,
        loudness_db: Option<f32>,
        durasi_ms: u64,
        token: u64,
        jaga: Option<tempfile::NamedTempFile>,
    ) -> Trek {
        let (sumber, durasi): (SumberMentah, u64) = match self {
            PlaySource::Native(d) => {
                let durasi = pilih_durasi_ms(None, durasi_ms, d.total_duration());
                (Box::new(d.convert_samples::<f32>()), durasi)
            }
            PlaySource::Symphonia(s) => {
                let durasi = pilih_durasi_ms(s.durasi_indeks_ms(), durasi_ms, s.total_duration());
                (s, durasi)
            }
        };
        let jaga = jaga.map(|f| Box::new(f) as Box<dyn std::any::Any + Send>);
        Trek::baru(sumber, laju, loudness_db, durasi, token, jaga)
    }
}

/// Durasi lagu: indeks `sidx` (tepat) → metadata → hasil probe decoder.
/// Probe di bawah 1 detik dianggap tidak bermakna.
fn pilih_durasi_ms(indeks: Option<u64>, metadata_ms: u64, probe: Option<Duration>) -> u64 {
    indeks
        .or((metadata_ms > 0).then_some(metadata_ms))
        .or_else(|| {
            probe
                .map(|d| d.as_millis() as u64)
                .filter(|&ms| ms >= 1_000)
        })
        .unwrap_or(0)
}

/// Campur satu SFX ke output, terpisah dari sink lagu (tidak menyela/menjeda).
fn bunyikan_sfx(handle: &OutputStreamHandle, jenis: SfxDek, volume: f32) {
    // Mengikuti volume aplikasi: mute = SFX ikut diam.
    if volume <= 0.001 {
        return;
    }
    let pcm = deck_sfx::sintesis(jenis, SFX_RATE);
    let sumber = rodio::buffer::SamplesBuffer::new(1, SFX_RATE, pcm).amplify(volume.sqrt());
    if let Err(e) = handle.play_raw(sumber) {
        tracing::debug!(error = %e, "SFX dek gagal diputar");
    }
}

/// Buat sumber streaming dari `PagedSparseBuffer` menggunakan `SymphoniaStreamSource`.
fn buat_sumber_stream(buf: Arc<PagedSparseBuffer>) -> Result<PlaySource, String> {
    let src = SymphoniaStreamSource::from_paged_stream(buf)?;
    Ok(PlaySource::Symphonia(Box::new(src)))
}

/// Ubah byte audio jadi sumber yang bisa diputar, mencoba beberapa jalur.
///
/// 1) symphonia LANGSUNG dengan `byte_len()` benar — jalur utama. Ini yang
///    memperbaiki MP4/AAC YouTube yang membuat `Decoder::new` rodio
///    `unreachable!()` (karena rodio tidak memberi `byte_len()` ke symphonia).
/// 2) `rodio::Decoder` in-memory — menangani format yang tak diaktifkan di
///    symphonia kita (WAV/FLAC/OGG/…).
/// 3) `rodio::Decoder` lewat file temporer sebagai jaring pengaman terakhir.
///
/// Semua jalur dibungkus `catch_unwind`: panic decoder tidak boleh mematikan
/// thread audio.
fn buat_sumber(bytes: &[u8]) -> Result<(PlaySource, Option<tempfile::NamedTempFile>), String> {
    // 1) symphonia langsung (byte_len benar) — jalur utama untuk MP4/AAC.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let ms: Box<dyn MediaSource> = Box::new(ByteSource::new(bytes.to_vec()));
        SymphoniaStreamSource::from_media_source(ms)
    })) {
        Ok(Ok(src)) => {
            return Ok((PlaySource::Symphonia(Box::new(src)), None));
        }
        Ok(Err(e)) => {
            tracing::debug!(error = %e, "decode symphonia langsung gagal; coba rodio Decoder")
        }
        Err(p) => tracing::warn!(
            panic = %panik_message(&p),
            "panic decode symphonia langsung; coba rodio Decoder"
        ),
    }

    // 2) rodio Decoder in-memory (format lain: WAV/FLAC/OGG/…).
    let cur: Box<dyn SumberAudio> = Box::new(Cursor::new(bytes.to_vec()));
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Decoder::new(cur))) {
        Ok(Ok(d)) => return Ok((PlaySource::Native(Box::new(d)), None)),
        Ok(Err(e)) => tracing::warn!(error = %e, "Decoder in-memory gagal; coba file temporer"),
        Err(p) => tracing::warn!(
            panic = %panik_message(&p),
            "panic Decoder in-memory; coba file temporer"
        ),
    }

    // 3) rodio Decoder lewat file temporer.
    let mut tmp = tempfile::NamedTempFile::new().map_err(|e| format!("buat file temporer: {e}"))?;
    std::io::Write::write_all(&mut tmp, bytes).map_err(|e| format!("tulis file temporer: {e}"))?;
    std::io::Write::flush(&mut tmp).map_err(|e| format!("flush file temporer: {e}"))?;
    let file = tmp
        .reopen()
        .map_err(|e| format!("buka ulang file temporer: {e}"))?;
    let reader: Box<dyn SumberAudio> = Box::new(std::io::BufReader::new(file));
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Decoder::new(reader))) {
        Ok(Ok(d)) => Ok((PlaySource::Native(Box::new(d)), Some(tmp))),
        Ok(Err(e)) => Err(format!("decode file temporer: {e}")),
        Err(p) => Err(format!("panic decode file temporer: {}", panik_message(&p))),
    }
}

pub struct AudioEngine {
    tx: Sender<AudioCmd>,
    state: Arc<Mutex<AudioSnapshot>>,
    active_stream: Arc<Mutex<Option<Arc<PagedSparseBuffer>>>>,
    dsp: Arc<KontrolDsp>,
}

impl AudioEngine {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<AudioCmd>();
        let state = Arc::new(Mutex::new(AudioSnapshot::default()));
        let state_bg = Arc::clone(&state);
        let dsp = Arc::new(KontrolDsp::default());
        let dsp_bg = Arc::clone(&dsp);
        let active_stream = Arc::new(Mutex::new(None::<Arc<PagedSparseBuffer>>));
        let aktif_bg = Arc::clone(&active_stream);

        std::thread::Builder::new()
            .name("kaset-audio".into())
            .spawn(move || {
                let jam = Instant::now();
                let kini_ms = move || jam.elapsed().as_millis() as u64;
                // Stream keluaran bisa mati di tengah jalan (headset dicabut) atau
                // belum ada saat startup (tanpa speaker), jadi dibuka ulang saat
                // dibutuhkan, tidak sekali seumur aplikasi.
                let mut keluaran: Option<Keluaran> = None;
                let mut pantau: Option<perangkat::Pantau> = None;
                let mut laju: u32 = 48_000;
                match Keluaran::buka() {
                    Ok(k) => {
                        laju = k.laju;
                        pantau = Some(perangkat::Pantau::baru(k.nama.clone(), kini_ms()));
                        keluaran = Some(k);
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "OutputStream audio gagal dibuat");
                        if let Ok(mut s) = state_bg.lock() {
                            s.status = PlaybackStatus::Error(format!(
                                "Perangkat audio tidak tersedia: {e}"
                            ));
                            s.perangkat_hilang = true;
                        }
                    }
                }
                let mut sink: Option<Sink> = None;
                let mut dek: Option<Arc<KontrolDek>> = None;
                // Lagu titipan: (token, loudness, durasi, stream).
                let mut titipan: Option<CatatanTitipan> = None;
                // Stream lagu lama yang masih dibaca selama crossfade.
                let mut stream_ekor: Option<Arc<PagedSparseBuffer>> = None;
                let mut volume: f32 = 0.85;
                let mut active_gen: u64 = 0;

                loop {
                    match rx.recv_timeout(Duration::from_millis(120)) {
                        Ok(cmd) => match cmd {
                            AudioCmd::PlayStream { generation, stream } => {
                                if state_bg
                                    .lock()
                                    .map(|s| s.generation != generation)
                                    .unwrap_or(false)
                                {
                                    stream.abort();
                                    continue;
                                }
                                if let Some(old) = sink.take() {
                                    old.stop();
                                }
                                dek = None;
                                titipan = None;
                                if let Some(lama) = stream_ekor.take() {
                                    lama.abort();
                                }
                                active_gen = generation;
                                if !pastikan_keluaran(
                                    &mut keluaran,
                                    &mut pantau,
                                    &mut laju,
                                    &state_bg,
                                    generation,
                                    kini_ms(),
                                ) {
                                    stream.abort();
                                    continue;
                                }
                                let Some(handle) = keluaran.as_ref().map(|k| &k.handle) else {
                                    continue;
                                };

                                let hasil = std::panic::catch_unwind(
                                    std::panic::AssertUnwindSafe(|| {
                                        let source = buat_sumber_stream(stream)?;
                                        let (loudness, durasi, mulai) = info_lagu(&state_bg);
                                        let trek =
                                            source.jadi_trek(laju, loudness, durasi, 0, None);
                                        let durasi = trek.durasi_ms(laju);
                                        buat_dek(handle, trek, laju, &dsp_bg, volume, mulai)
                                            .map(|(s, k, awal)| (s, k, awal, durasi))
                                    }),
                                );

                                match hasil {
                                    Ok(Ok((new_sink, kendali, awal, durasi))) => {
                                        let aktif = if let Ok(mut s) = state_bg.lock() {
                                            if s.generation == generation {
                                                s.status = PlaybackStatus::Playing;
                                                s.position_ms = awal;
                                                s.finished = false;
                                                s.perangkat_hilang = false;
                                                if s.durasi_ms == 0 {
                                                    s.durasi_ms = durasi;
                                                }
                                                true
                                            } else {
                                                false
                                            }
                                        } else {
                                            false
                                        };
                                        if aktif {
                                            sink = Some(new_sink);
                                            dek = Some(kendali);
                                        } else {
                                            new_sink.stop();
                                        }
                                    }
                                    Ok(Err(pesan)) => {
                                        tracing::warn!(
                                            generation, error = %pesan,
                                            "decode stream progresif gagal"
                                        );
                                        if let Ok(mut s) = state_bg.lock() {
                                            if s.generation == generation {
                                                s.status = PlaybackStatus::Error(format!(
                                                    "Gagal decode stream: {pesan}"
                                                ));
                                            }
                                        }
                                    }
                                    Err(panik) => {
                                        let pesan = panik_message(&panik);
                                        tracing::warn!(
                                            generation, panic = %pesan,
                                            "panic saat decode stream progresif"
                                        );
                                        if let Ok(mut s) = state_bg.lock() {
                                            if s.generation == generation {
                                                s.status = PlaybackStatus::Error(format!(
                                                    "Panic decode stream: {pesan}"
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                            AudioCmd::PlayBytes { generation, bytes } => {
                                if state_bg
                                    .lock()
                                    .map(|s| s.generation != generation)
                                    .unwrap_or(false)
                                {
                                    continue;
                                }
                                if let Some(old) = sink.take() {
                                    old.stop();
                                }
                                dek = None;
                                titipan = None;
                                if let Some(lama) = stream_ekor.take() {
                                    lama.abort();
                                }
                                active_gen = generation;
                                let n_bytes = bytes.len();
                                if !pastikan_keluaran(
                                    &mut keluaran,
                                    &mut pantau,
                                    &mut laju,
                                    &state_bg,
                                    generation,
                                    kini_ms(),
                                ) {
                                    continue;
                                }
                                let Some(handle) = keluaran.as_ref().map(|k| &k.handle) else {
                                    continue;
                                };

                                // Symphonia bisa `unreachable!()` saat init untuk
                                // sebagian stream MP4/AAC YouTube. Bungkus decode +
                                // buat Sink + append dalam catch_unwind supaya thread
                                // audio tidak mati diam-diam; kegagalan dicatat dan
                                // dilaporkan sebagai PlaybackStatus::Error.
                                let hasil = std::panic::catch_unwind(
                                    std::panic::AssertUnwindSafe(|| {
                                        let (source, guard) = buat_sumber(&bytes)?;
                                        let (loudness, durasi, mulai) = info_lagu(&state_bg);
                                        let trek =
                                            source.jadi_trek(laju, loudness, durasi, 0, guard);
                                        let durasi = trek.durasi_ms(laju);
                                        buat_dek(handle, trek, laju, &dsp_bg, volume, mulai)
                                            .map(|(s, k, awal)| (s, k, awal, durasi))
                                    }),
                                );

                                match hasil {
                                    Ok(Ok((new_sink, kendali, awal, durasi))) => {
                                        let aktif = if let Ok(mut s) = state_bg.lock() {
                                            if s.generation == generation {
                                                s.status = PlaybackStatus::Playing;
                                                s.position_ms = awal;
                                                s.finished = false;
                                                s.perangkat_hilang = false;
                                                if s.durasi_ms == 0 {
                                                    s.durasi_ms = durasi;
                                                }
                                                true
                                            } else {
                                                false
                                            }
                                        } else {
                                            false
                                        };
                                        if aktif {
                                            sink = Some(new_sink);
                                            dek = Some(kendali);
                                        } else {
                                            new_sink.stop();
                                        }
                                    }
                                    Ok(Err(pesan)) => {
                                        tracing::warn!(
                                            generation, bytes = n_bytes, error = %pesan,
                                            "decode audio gagal (semua sumber)"
                                        );
                                        if let Ok(mut s) = state_bg.lock() {
                                            if s.generation == generation {
                                                s.status = PlaybackStatus::Error(format!(
                                                    "Gagal decode audio: {pesan}"
                                                ));
                                            }
                                        }
                                    }
                                    Err(panik) => {
                                        let pesan = panik_message(&panik);
                                        tracing::warn!(
                                            generation, bytes = n_bytes, panic = %pesan,
                                            "panic saat decode audio (symphonia) — ditangkap, thread tetap hidup"
                                        );
                                        if let Ok(mut s) = state_bg.lock() {
                                            if s.generation == generation {
                                                s.status = PlaybackStatus::Error(format!(
                                                    "Panic decode audio: {pesan}"
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                            AudioCmd::SetPaused(paused) => {
                                if paused {
                                    // Jeda membatalkan crossfade yang berjalan.
                                    if let Some(d) = &dek {
                                        d.batalkan_ekor();
                                    }
                                    if let Ok(mut s) = state_bg.lock() {
                                        if s.status == PlaybackStatus::Playing {
                                            s.status = PlaybackStatus::Paused;
                                        }
                                    }
                                } else {
                                    // Cek perangkat saat lanjut: kalau stream sudah mati,
                                    // jangan "melanjutkan" sink yang tak berbunyi.
                                    if let Some(p) = pantau.as_mut() {
                                        p.paksa_periksa();
                                    }
                                    if let Some(ref s_ref) = sink {
                                        if s_ref.is_paused() {
                                            s_ref.play();
                                        }
                                        if let Ok(mut s) = state_bg.lock() {
                                            if s.status == PlaybackStatus::Paused {
                                                s.status = PlaybackStatus::Playing;
                                            }
                                        }
                                    }
                                }
                            }
                            AudioCmd::Stop(stop_gen) => {
                                if let Some(old) = sink.take() {
                                    old.stop();
                                }
                                dek = None;
                                titipan = None;
                                if let Some(lama) = stream_ekor.take() {
                                    lama.abort();
                                }
                                if let Ok(mut s) = state_bg.lock() {
                                    if stop_gen.is_none_or(|g| s.generation == g) {
                                        s.status = PlaybackStatus::Idle;
                                        s.position_ms = 0;
                                        s.finished = false;
                                    }
                                }
                            }
                            AudioCmd::SetVolume(v) => {
                                volume = v.clamp(0.0, 1.0);
                                if let Some(ref s_ref) = sink {
                                    s_ref.set_volume(volume);
                                }
                                if let Ok(mut st) = state_bg.lock() {
                                    st.volume = volume;
                                }
                            }
                            AudioCmd::Sfx(jenis) => {
                                if let Some(k) = keluaran.as_ref() {
                                    bunyikan_sfx(&k.handle, jenis, volume);
                                }
                            }
                            AudioCmd::Siapkan(t) => {
                                let t = *t;
                                let Some(d) = dek.as_ref() else { continue };
                                if t.generation != active_gen {
                                    continue;
                                }
                                let stream = match &t.sumber {
                                    SumberTitipan::Stream(s) => Some(Arc::clone(s)),
                                    SumberTitipan::Berkas(_) => None,
                                };
                                let (token, loudness, durasi) =
                                    (t.token, t.loudness_db, t.durasi_ms);
                                let hasil = std::panic::catch_unwind(
                                    std::panic::AssertUnwindSafe(|| {
                                        let (source, guard) = match t.sumber {
                                            SumberTitipan::Berkas(b) => buat_sumber(&b)?,
                                            SumberTitipan::Stream(s) => {
                                                (buat_sumber_stream(s)?, None)
                                            }
                                        };
                                        Ok::<_, String>(
                                            source.jadi_trek(laju, loudness, durasi, token, guard),
                                        )
                                    }),
                                );
                                match hasil {
                                    Ok(Ok(trek)) => {
                                        let durasi = trek.durasi_ms(laju);
                                        titipan = Some((token, loudness, durasi, stream));
                                        d.atur_fade(t.fade_ms);
                                        d.siapkan(trek);
                                    }
                                    Ok(Err(pesan)) => {
                                        tracing::warn!(error = %pesan, "lagu titipan gagal di-decode")
                                    }
                                    Err(panik) => tracing::warn!(
                                        panic = %panik_message(&panik),
                                        "panic saat decode lagu titipan"
                                    ),
                                }
                            }
                            AudioCmd::BatalSiapkan => {
                                // Kalau dek sudah terlanjur menyambung, `pindah`
                                // di bawah masih butuh keterangannya.
                                if let Some(d) = &dek {
                                    d.batal_siapkan();
                                }
                            }
                            AudioCmd::AturFade(ms) => {
                                if let Some(d) = &dek {
                                    d.atur_fade(ms);
                                }
                            }
                            AudioCmd::Seek(ms) => {
                                let target = ms.max(0) as u64;
                                match sink {
                                    Some(ref s_ref) => match s_ref
                                        .try_seek(Duration::from_millis(target))
                                    {
                                        Ok(()) => {
                                            if let Ok(mut st) = state_bg.lock() {
                                                st.position_ms = target;
                                            }
                                        }
                                        // Source tidak mendukung seek (mis. decoder
                                        // streaming): catat, jangan matikan thread.
                                        Err(e) => tracing::warn!(
                                            target_ms = target, error = %e,
                                            "seek gagal (sumber tidak mendukung seek)"
                                        ),
                                    },
                                    None => tracing::debug!(
                                        target_ms = target,
                                        "seek diabaikan: belum ada audio aktif"
                                    ),
                                }
                            }
                        },
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }

                    // Pantau perangkat keluaran: headset dicabut / Bluetooth putus
                    // mematikan stream tanpa kabar ke aplikasi. Begitu terdeteksi:
                    // jeda bersih (posisi tetap), buang sink + stream mati, tandai
                    // perlu dibuka ulang. `Play` lalu memulai ulang dari posisi itu.
                    if let (Some(p), Some(s_ref), Some(d)) =
                        (pantau.as_mut(), sink.as_ref(), dek.as_ref())
                    {
                        let kini = kini_ms();
                        if p.waktunya_periksa(kini) {
                            let memutar = !dsp_bg.dijeda()
                                && !s_ref.is_paused()
                                && state_bg
                                    .lock()
                                    .map(|s| s.status == PlaybackStatus::Playing)
                                    .unwrap_or(false);
                            let daftar = perangkat::baca_daftar();
                            if p.mati(kini, d.posisi_ms(laju), memutar, daftar.as_ref()) {
                                tracing::warn!("perangkat audio hilang; pemutaran dijeda");
                                let pos = d.posisi_ms(laju);
                                d.batalkan_ekor();
                                if let Some(old) = sink.take() {
                                    old.stop();
                                }
                                dek = None;
                                titipan = None;
                                if let Some(lama) = stream_ekor.take() {
                                    lama.abort();
                                }
                                if let Ok(mut aktif) = aktif_bg.lock() {
                                    if let Some(lama) = aktif.take() {
                                        lama.abort();
                                    }
                                }
                                keluaran = None;
                                pantau = None;
                                if let Ok(mut st) = state_bg.lock() {
                                    if st.generation == active_gen {
                                        st.status = PlaybackStatus::Paused;
                                        st.position_ms = pos;
                                        st.finished = false;
                                    }
                                    st.perangkat_hilang = true;
                                }
                                continue;
                            }
                        }
                    }

                    // Perbarui posisi waktu, sambungan lagu & deteksi lagu selesai.
                    if let (Some(s_ref), Some(d)) = (sink.as_ref(), dek.as_ref()) {
                        let pindah = d.ambil_pindah();
                        let pos_ms = d.posisi_ms(laju);
                        let is_empty = s_ref.empty();
                        if let Ok(mut st) = state_bg.lock() {
                            if st.generation == active_gen {
                                let naik = pindah
                                    .and_then(|t| titipan.take().filter(|x| x.0 == t));
                                if let Some((token, loudness, durasi, stream)) = naik {
                                    st.loudness_db = loudness;
                                    st.durasi_ms = durasi;
                                    st.pindah = Some(token);
                                    // Masih memegang `st`: `set_loading` belum
                                    // bisa menukar stream aktif di tengah ini.
                                    if let Ok(mut aktif) = aktif_bg.lock() {
                                        if let Some(lama) = stream_ekor.take() {
                                            lama.abort();
                                        }
                                        stream_ekor = std::mem::replace(&mut *aktif, stream);
                                    }
                                }
                                st.position_ms = pos_ms;
                                if is_empty && st.status == PlaybackStatus::Playing {
                                    st.status = PlaybackStatus::Idle;
                                    st.finished = true;
                                }
                            }
                        }
                        if !d.sedang_fade() {
                            if let Some(lama) = stream_ekor.take() {
                                lama.abort();
                            }
                        }
                        if is_empty {
                            sink = None;
                            dek = None;
                            titipan = None;
                        }
                    }
                }
            })
            .expect("gagal membuat thread audio");

        Self {
            tx,
            state,
            active_stream,
            dsp,
        }
    }

    fn swap_active_stream(&self, next: Option<Arc<PagedSparseBuffer>>) {
        if let Ok(mut guard) = self.active_stream.lock() {
            if let Some(old) = guard.take() {
                old.abort();
            }
            *guard = next;
        }
    }

    pub fn set_loading(&self, generation: u64) {
        let prev_gen = if let Ok(mut s) = self.state.lock() {
            let prev = s.generation;
            s.generation = generation;
            s.status = PlaybackStatus::Loading;
            s.position_ms = 0;
            s.finished = false;
            s.loudness_db = None;
            s.durasi_ms = 0;
            s.mulai_ms = 0;
            s.pindah = None;
            Some(prev)
        } else {
            None
        };
        self.dsp.atur_jeda(false);
        self.swap_active_stream(None);
        let _ = self.tx.send(AudioCmd::Stop(prev_gen));
    }

    /// Terapkan preferensi audio engine (berlaku live, dengan ramp).
    pub fn atur_audio(&self, settings: &AudioSettings) {
        self.dsp.atur(settings);
    }

    /// Loudness lagu `generation`. Panggil sebelum `play_stream`/`play_bytes`
    /// supaya lagu langsung mulai di gain yang benar.
    pub fn set_loudness(&self, generation: u64, loudness_db: Option<f32>) {
        if let Ok(mut s) = self.state.lock() {
            if s.generation != generation {
                return;
            }
            s.loudness_db = loudness_db;
        }
    }

    /// Durasi metadata lagu `generation`; dipakai menentukan titik crossfade.
    pub fn set_durasi(&self, generation: u64, durasi_ms: u64) {
        if let Ok(mut s) = self.state.lock() {
            if s.generation == generation {
                s.durasi_ms = durasi_ms;
            }
        }
    }

    /// Mulai lagu `generation` dari `ms`. Panggil sebelum
    /// `play_stream`/`play_bytes`; timer langsung menampilkan posisi itu.
    pub fn set_mulai(&self, generation: u64, ms: u64) {
        if let Ok(mut s) = self.state.lock() {
            if s.generation == generation {
                s.mulai_ms = ms;
                s.position_ms = ms;
            }
        }
    }

    /// Tampilkan lagu sesi lalu dalam keadaan jeda TANPA memuat audio apa pun.
    pub fn pulihkan_jeda(&self, posisi_ms: u64, durasi_ms: u64) {
        if let Ok(mut s) = self.state.lock() {
            s.status = PlaybackStatus::Paused;
            s.position_ms = posisi_ms;
            s.durasi_ms = durasi_ms;
            s.finished = false;
        }
    }

    /// Titipkan lagu berikutnya untuk disambung saat lagu aktif habis.
    pub fn siapkan_berikut(&self, titipan: Titipan) {
        let _ = self.tx.send(AudioCmd::Siapkan(Box::new(titipan)));
    }

    pub fn batal_siapkan(&self) {
        let _ = self.tx.send(AudioCmd::BatalSiapkan);
    }

    pub fn atur_fade(&self, fade_ms: u64) {
        let _ = self.tx.send(AudioCmd::AturFade(fade_ms));
    }

    /// Token lagu titipan yang mengambil alih sejak pemanggilan terakhir.
    pub fn take_pindah(&self) -> Option<u64> {
        self.state.lock().ok().and_then(|mut s| s.pindah.take())
    }

    pub fn bunyikan(&self, jenis: SfxDek) {
        let _ = self.tx.send(AudioCmd::Sfx(jenis));
    }

    pub fn set_error(&self, generation: u64, message: String) {
        if let Ok(mut s) = self.state.lock() {
            if s.generation == generation {
                s.status = PlaybackStatus::Error(message);
                s.finished = false;
            }
        }
    }

    pub fn play_bytes(&self, generation: u64, bytes: Vec<u8>) {
        let cocok = self
            .state
            .lock()
            .map(|s| s.generation == generation)
            .unwrap_or(false);
        if !cocok {
            return;
        }
        self.dsp.atur_jeda(false);
        self.swap_active_stream(None);
        let _ = self.tx.send(AudioCmd::PlayBytes { generation, bytes });
    }

    pub fn play_stream(&self, generation: u64, stream: Arc<PagedSparseBuffer>) {
        let cocok = self
            .state
            .lock()
            .map(|s| s.generation == generation)
            .unwrap_or(false);
        if !cocok {
            stream.abort();
            return;
        }
        self.dsp.atur_jeda(false);
        self.swap_active_stream(Some(Arc::clone(&stream)));
        let _ = self.tx.send(AudioCmd::PlayStream { generation, stream });
    }

    pub fn toggle_pause(&self) {
        let target_paused = if let Ok(mut s) = self.state.lock() {
            match s.status {
                PlaybackStatus::Playing => {
                    s.status = PlaybackStatus::Paused;
                    Some(true)
                }
                PlaybackStatus::Paused => {
                    s.status = PlaybackStatus::Playing;
                    Some(false)
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some(paused) = target_paused {
            // Flip flag atomik SEBELUM kirim perintah ke thread audio agar callback
            // real-time langsung micro-fade ke hening (< 30 ms) dan ikon UI berubah di frame sama.
            self.dsp.atur_jeda(paused);
            let _ = self.tx.send(AudioCmd::SetPaused(paused));
        }
    }

    /// Seek absolut ke posisi milidetik. Sumber yang mendukung seek (PCM dari
    /// symphonia & decoder seekable) akan melompat; yang tidak mendukung dicatat
    /// di log oleh thread audio, bukan error fatal.
    pub fn seek_ms(&self, ms: i64) {
        let _ = self.tx.send(AudioCmd::Seek(ms));
    }

    /// Ubah volume (0.0..=1.0). Berlaku untuk audio aktif DAN lagu berikutnya
    /// (thread audio menyimpan level ini dan menerapkannya ke setiap sink baru).
    pub fn set_volume(&self, volume: f32) {
        let v = volume.clamp(0.0, 1.0);
        // Perbarui snapshot lebih dulu supaya UI responsif seketika.
        if let Ok(mut s) = self.state.lock() {
            s.volume = v;
        }
        let _ = self.tx.send(AudioCmd::SetVolume(v));
    }

    /// Hentikan pemutaran (dipakai saat antrean habis).
    pub fn stop(&self) {
        self.dsp.atur_jeda(false);
        let gen = self.state.lock().map(|s| s.generation).ok();
        self.swap_active_stream(None);
        let _ = self.tx.send(AudioCmd::Stop(gen));
    }

    pub fn snapshot(&self) -> AudioSnapshot {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Ambil dan reset flag `finished` supaya auto-next hanya jalan sekali.
    pub fn take_finished(&self) -> bool {
        if let Ok(mut s) = self.state.lock() {
            if s.finished {
                s.finished = false;
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod durasi_tests {
    use super::*;

    #[test]
    fn urutan_sumber_durasi() {
        let probe = Some(Duration::from_millis(61_000));
        assert_eq!(pilih_durasi_ms(Some(60_500), 60_000, probe), 60_500);
        assert_eq!(pilih_durasi_ms(None, 60_000, probe), 60_000);
        assert_eq!(pilih_durasi_ms(None, 0, probe), 61_000);
        assert_eq!(pilih_durasi_ms(None, 0, Some(Duration::from_millis(10))), 0);
        assert_eq!(pilih_durasi_ms(None, 0, None), 0);
    }
}

#[cfg(test)]
mod decode_probe {
    /// Uji integrasi opsional: set `KASET_PROBE=<path file audio>` lalu
    /// `cargo test -p kaset-desktop decode_probe -- --nocapture` untuk
    /// memverifikasi satu berkas nyata (mis. MP4/AAC YouTube) ter-dekode.
    /// Tanpa env var, tes dilewati diam-diam.
    #[test]
    fn decode_env_file() {
        let Some(p) = std::env::var_os("KASET_PROBE") else {
            return;
        };
        let bytes = std::fs::read(p).unwrap();
        eprintln!("bytes={}", bytes.len());
        match super::buat_sumber(&bytes) {
            Ok((src, _guard)) => {
                let jalur = match src {
                    super::PlaySource::Native(_) => "rodio-Native",
                    super::PlaySource::Symphonia(_) => "symphonia-Streaming",
                };
                eprintln!("DECODE_OK via {jalur}");
            }
            Err(e) => panic!("DECODE_FAIL: {e}"),
        }
    }

    #[test]
    fn paged_buffer_baca_lintas_halaman_dan_halaman_akhir_parsial() {
        use std::io::Read;
        let total = (super::PAGE_SIZE + 123) as u64;
        let buf = super::PagedSparseBuffer::new(Some(total), None);
        let p0 = vec![0xAAu8; super::PAGE_SIZE];
        let p1 = vec![0xBBu8; 123];
        let buf_w = std::sync::Arc::clone(&buf);
        let h = std::thread::spawn(move || {
            buf_w.insert_page(0, p0);
            std::thread::sleep(std::time::Duration::from_millis(15));
            buf_w.insert_page(1, p1);
        });

        let mut src = super::ProgressiveMediaSource::new(buf);
        let mut out = Vec::new();
        src.read_to_end(&mut out).unwrap();
        h.join().unwrap();
        assert_eq!(out.len(), total as usize);
        assert!(out[..super::PAGE_SIZE].iter().all(|&b| b == 0xAA));
        assert!(out[super::PAGE_SIZE..].iter().all(|&b| b == 0xBB));
    }

    #[test]
    fn sliding_window_berhenti_saat_penuh_dan_lanjut_saat_reader_maju() {
        // 30 MiB, 20 menit (1_200_000 ms) -> jendela 3 menit = 4.5 MiB -> 18 halaman (0..=18)
        let total = 30 * 1024 * 1024u64;
        let buf = super::PagedSparseBuffer::new(Some(total), Some(1_200_000));
        for p in 0..=18 {
            assert_eq!(buf.next_page_to_fetch(), Some(p));
            buf.insert_page(p, vec![0u8; super::PAGE_SIZE]);
        }
        // Jendela 3 menit penuh (0..=18), halaman 19 tidak diambil sebelum reader maju.
        assert_eq!(buf.next_page_to_fetch(), None);

        // Reader maju ke halaman 2 -> jendela bergeser ke 2..=20 -> halaman 19 diminta.
        buf.set_reader_pos_for_test((2 * super::PAGE_SIZE) as u64);
        assert_eq!(buf.next_page_to_fetch(), Some(19));
    }

    #[test]
    fn sparse_seek_memprioritaskan_urgent_page() {
        use std::io::{Read, Seek, SeekFrom};
        let total = (30 * super::PAGE_SIZE) as u64;
        let buf = super::PagedSparseBuffer::new(Some(total), None);
        buf.insert_page(0, vec![0x11u8; super::PAGE_SIZE]);

        let buf_r = std::sync::Arc::clone(&buf);
        let reader = std::thread::spawn(move || {
            let mut src = super::ProgressiveMediaSource::new(buf_r);
            src.seek(SeekFrom::Start((20 * super::PAGE_SIZE) as u64))
                .unwrap();
            let mut byte = [0u8; 1];
            src.read_exact(&mut byte).unwrap();
            byte[0]
        });

        // Tunggu sebentar hingga reader menyetel urgent_page = 20
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(buf.next_page_to_fetch(), Some(20));
        buf.insert_page(20, vec![0x77u8; super::PAGE_SIZE]);

        assert_eq!(reader.join().unwrap(), 0x77);
    }

    #[test]
    fn eviction_menjaga_halaman_nol_dan_jendela_aktif() {
        let total = (70 * super::PAGE_SIZE) as u64;
        let buf = super::PagedSparseBuffer::new(Some(total), None);
        for p in 0..30 {
            buf.insert_page(p, vec![p as u8; 16]);
        }
        // Pindah reader ke halaman 45 lalu masukkan halaman 30..60 (total > 48 halaman)
        buf.set_reader_pos_for_test((45 * super::PAGE_SIZE) as u64);
        for p in 30..60 {
            buf.insert_page(p, vec![p as u8; 16]);
        }
        let st = buf.state.lock().unwrap();
        assert!(st.pages.len() <= super::MAX_CACHED_PAGES);
        assert!(st.pages.contains_key(&0), "halaman 0 wajib dipertahankan");
        assert!(
            st.pages.contains_key(&45),
            "halaman aktif wajib dipertahankan"
        );
    }

    #[test]
    fn abort_membangunkan_reader_dan_menghentikan_downloader() {
        use std::io::Read;
        let buf = super::PagedSparseBuffer::new(Some(10 * super::PAGE_SIZE as u64), None);
        let buf_w = std::sync::Arc::clone(&buf);
        let h = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(15));
            buf_w.abort();
        });

        let mut src = super::ProgressiveMediaSource::new(std::sync::Arc::clone(&buf));
        let mut out = [0u8; 16];
        let err = src.read(&mut out).unwrap_err();
        h.join().unwrap();
        assert_eq!(err.kind(), std::io::ErrorKind::Interrupted);
        assert_eq!(buf.next_page_to_fetch(), None);
    }

    #[test]
    fn short_206_halaman_parsial_tetap_diminta_ulang_tanpa_deadlock() {
        let total = (3 * super::PAGE_SIZE) as u64;
        let buf = super::PagedSparseBuffer::new(Some(total), None);
        // Server mengembalikan short 206 hanya 128 KiB untuk halaman 0
        buf.insert_page(0, vec![0xAAu8; 128 * 1024]);
        // Karena belum >= PAGE_SIZE, halaman 0 tetap dianggap belum lengkap
        assert_eq!(buf.next_pages_to_fetch(2), vec![0, 1]);

        // Setelah halaman 0 dilengkapi jadi PAGE_SIZE penuh, giliran 1 & 2
        buf.insert_page(0, vec![0xAAu8; super::PAGE_SIZE]);
        assert_eq!(buf.next_pages_to_fetch(2), vec![1, 2]);
    }

    #[test]
    fn insert_page_nol_lalu_insert_sequential_tidak_menimpa_halaman_nol() {
        let buf = super::PagedSparseBuffer::new(None, None);
        buf.insert_page(0, vec![0x11u8; super::PAGE_SIZE]);
        buf.insert_sequential(&vec![0x22u8; super::PAGE_SIZE]);
        let st = buf.state.lock().unwrap();
        assert_eq!(st.pages.get(&0).unwrap()[0], 0x11);
        assert_eq!(st.pages.get(&1).unwrap()[0], 0x22);
    }

    #[test]
    fn next_pages_to_fetch_prioritas_urgent_dan_batas_jendela() {
        let total = (30 * super::PAGE_SIZE) as u64;
        let buf = super::PagedSparseBuffer::new(Some(total), Some(1_200_000));
        // Simulasi reader minta halaman 20 (urgent) saat jendela normal di 0..=9
        {
            let mut st = buf.state.lock().unwrap();
            st.urgent_page = Some(20);
        }
        assert_eq!(buf.next_pages_to_fetch(2), vec![20, 0]);
        buf.insert_page(20, vec![0u8; super::PAGE_SIZE]);
        assert_eq!(buf.next_pages_to_fetch(2), vec![0, 1]);
    }

    #[test]
    fn wait_for_demand_langsung_selesai_bila_abort_sebelum_await() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        rt.block_on(async {
            let buf = super::PagedSparseBuffer::new(Some(super::PAGE_SIZE as u64), None);
            buf.insert_page(0, vec![0u8; super::PAGE_SIZE]);
            // Simulasi abort tepat sebelum wait_for_demand().await
            buf.abort();
            tokio::time::timeout(std::time::Duration::from_millis(100), buf.wait_for_demand())
                .await
                .expect("wait_for_demand tidak boleh hang setelah abort");
        });
    }

    fn build_mp4_box(btype: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let size = (8 + payload.len()) as u32;
        let mut out = Vec::with_capacity(size as usize);
        out.extend_from_slice(&size.to_be_bytes());
        out.extend_from_slice(btype);
        out.extend_from_slice(payload);
        out
    }

    fn build_sidx_v0(
        timescale: u32,
        earliest_pts: u32,
        first_offset: u32,
        entries: &[(u32, u32)], // (size, duration)
    ) -> Vec<u8> {
        let mut p = Vec::new();
        p.push(0); // version = 0
        p.extend_from_slice(&[0, 0, 0]); // flags
        p.extend_from_slice(&1u32.to_be_bytes()); // reference_id
        p.extend_from_slice(&timescale.to_be_bytes());
        p.extend_from_slice(&earliest_pts.to_be_bytes());
        p.extend_from_slice(&first_offset.to_be_bytes());
        p.extend_from_slice(&0u16.to_be_bytes()); // reserved
        p.extend_from_slice(&(entries.len() as u16).to_be_bytes());
        for &(sz, dur) in entries {
            p.extend_from_slice(&(sz & 0x7FFF_FFFF).to_be_bytes());
            p.extend_from_slice(&dur.to_be_bytes());
            p.extend_from_slice(&0x8000_0000u32.to_be_bytes()); // sap
        }
        build_mp4_box(b"sidx", &p)
    }

    fn build_sidx_v1(
        timescale: u32,
        earliest_pts: u64,
        first_offset: u64,
        entries: &[(u32, u32)],
    ) -> Vec<u8> {
        let mut p = Vec::new();
        p.push(1); // version = 1
        p.extend_from_slice(&[0, 0, 0]);
        p.extend_from_slice(&1u32.to_be_bytes());
        p.extend_from_slice(&timescale.to_be_bytes());
        p.extend_from_slice(&earliest_pts.to_be_bytes());
        p.extend_from_slice(&first_offset.to_be_bytes());
        p.extend_from_slice(&0u16.to_be_bytes());
        p.extend_from_slice(&(entries.len() as u16).to_be_bytes());
        for &(sz, dur) in entries {
            p.extend_from_slice(&(sz & 0x7FFF_FFFF).to_be_bytes());
            p.extend_from_slice(&dur.to_be_bytes());
            p.extend_from_slice(&0x8000_0000u32.to_be_bytes());
        }
        build_mp4_box(b"sidx", &p)
    }

    #[test]
    fn parse_sidx_v0_v1_dan_binary_search_segmen() {
        let ftyp = build_mp4_box(b"ftyp", b"isom\x00\x00\x02\x00");
        let moov = build_mp4_box(b"moov", b"dummy_moov_payload");

        // sidx v0: timescale 1000, ept=0, first_offset=0, segmen 5 detik (5000ms) x 4
        let entries_v0 = vec![(1000, 5000), (1200, 5000), (1400, 5000), (1600, 5000)];
        let sidx_v0 = build_sidx_v0(1000, 0, 0, &entries_v0);
        let moof = build_mp4_box(b"moof", b"frag0");

        let mut blob_v0 = Vec::new();
        blob_v0.extend_from_slice(&ftyp);
        blob_v0.extend_from_slice(&moov);
        blob_v0.extend_from_slice(&sidx_v0);
        let expected_sidx_end_v0 = blob_v0.len() as u64;
        blob_v0.extend_from_slice(&moof);

        let idx_v0 = super::parse_fmp4_seek_index(&blob_v0).expect("sidx v0 harus ter-parse");
        assert_eq!(idx_v0.init_bytes.len(), ftyp.len() + moov.len());
        assert_eq!(idx_v0.segments.len(), 4);
        assert_eq!(idx_v0.segments[0].byte_offset, expected_sidx_end_v0);
        assert_eq!(idx_v0.segments[1].byte_offset, expected_sidx_end_v0 + 1000);
        assert_eq!(idx_v0.segments[2].start_time_secs, 10.0);
        assert_eq!(idx_v0.segments[2].byte_offset, expected_sidx_end_v0 + 2200);

        // Binary search segmen berdasarkan target detik
        assert_eq!(idx_v0.find_segment(-1.0).unwrap().start_time_secs, 0.0);
        assert_eq!(idx_v0.find_segment(4.9).unwrap().start_time_secs, 0.0);
        assert_eq!(idx_v0.find_segment(5.0).unwrap().start_time_secs, 5.0);
        assert_eq!(idx_v0.find_segment(12.3).unwrap().start_time_secs, 10.0);
        assert_eq!(idx_v0.find_segment(99.0).unwrap().start_time_secs, 15.0);

        // sidx v1: timescale 44100, ept=44100 (mulai 1.0s), first_offset=16, 2 segmen masing-masing 2.0s
        let entries_v1 = vec![(8000, 88200), (9000, 88200)];
        let sidx_v1 = build_sidx_v1(44100, 44100, 16, &entries_v1);
        let mut blob_v1 = Vec::new();
        blob_v1.extend_from_slice(&ftyp);
        blob_v1.extend_from_slice(&moov);
        blob_v1.extend_from_slice(&sidx_v1);
        let expected_sidx_end_v1 = blob_v1.len() as u64;
        blob_v1.extend_from_slice(&moof);

        let idx_v1 = super::parse_fmp4_seek_index(&blob_v1).expect("sidx v1 harus ter-parse");
        assert_eq!(idx_v1.segments.len(), 2);
        assert_eq!(idx_v1.segments[0].start_time_secs, 1.0);
        assert_eq!(idx_v1.segments[0].byte_offset, expected_sidx_end_v1 + 16);
        assert_eq!(idx_v1.segments[1].start_time_secs, 3.0);
        assert_eq!(
            idx_v1.segments[1].byte_offset,
            expected_sidx_end_v1 + 16 + 8000
        );
    }

    #[test]
    fn spliced_fmp4_source_baca_init_lalu_sparse_seek_tanpa_halaman_perantara() {
        use std::io::Read;
        use symphonia::core::io::MediaSource;

        let total = (25 * super::PAGE_SIZE) as u64;
        let buf = super::PagedSparseBuffer::new(Some(total), Some(1_200_000));
        buf.insert_page(0, vec![0x11u8; super::PAGE_SIZE]);

        let init = std::sync::Arc::new(vec![0xAA, 0xBB, 0xCC, 0xDD]);
        let frag_offset = (20 * super::PAGE_SIZE + 7) as u64;

        let mut src = super::SplicedFmp4Source::new(
            std::sync::Arc::clone(&init),
            std::sync::Arc::clone(&buf),
            frag_offset,
        );
        assert!(!src.is_seekable());

        // 1) Baca 4 byte pertama harus langsung keluar dari init_bytes
        let mut head = [0u8; 4];
        src.read_exact(&mut head).unwrap();
        assert_eq!(head, [0xAA, 0xBB, 0xCC, 0xDD]);

        // 2) Baca byte berikutnya -> harus memicu urgent_page = 20 tanpa meminta halaman 1..19
        let buf_r = std::sync::Arc::clone(&buf);
        let reader = std::thread::spawn(move || {
            let mut frag = [0u8; 3];
            src.read_exact(&mut frag).unwrap();
            frag
        });

        std::thread::sleep(std::time::Duration::from_millis(20));
        let requested = buf_r.next_pages_to_fetch(2);
        assert_eq!(requested[0], 20, "harus langsung meminta halaman target 20");
        assert!(
            !requested.contains(&1) && !requested.contains(&19),
            "halaman perantara tidak boleh diminta saat sparse seek: {:?}",
            requested
        );

        let mut p20 = vec![0x55u8; super::PAGE_SIZE];
        p20[7] = 0xDE;
        p20[8] = 0xAD;
        p20[9] = 0xBE;
        buf_r.insert_page(20, p20);

        assert_eq!(reader.join().unwrap(), [0xDE, 0xAD, 0xBE]);
    }
}

#[cfg(test)]
mod tests_perangkat {
    use super::*;

    fn tunggu_status(e: &AudioEngine, apa: impl Fn(&AudioSnapshot) -> bool) -> AudioSnapshot {
        for _ in 0..100 {
            let s = e.snapshot();
            if apa(&s) {
                return s;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        e.snapshot()
    }

    /// Tanpa perangkat audio (mis. CI): thread audio tidak boleh mati. Dulu
    /// thread langsung `return` kalau stream gagal dibuka sekali di startup
    /// sehingga Play tidak pernah bisa jalan lagi walau perangkat muncul.
    #[test]
    fn tanpa_perangkat_thread_tetap_hidup_dan_melapor_galat() {
        if Keluaran::buka().is_ok() {
            return; // mesin ini punya perangkat audio; skenario tidak berlaku
        }
        let e = AudioEngine::new();
        let awal = tunggu_status(&e, |s| s.perangkat_hilang);
        assert!(awal.perangkat_hilang);
        assert!(matches!(awal.status, PlaybackStatus::Error(_)));

        // Tiga kali tekan putar beruntun: tiap kali galat informatif, tanpa
        // panik, dan thread masih menjawab perintah berikutnya.
        for gen in 1..=3u64 {
            e.set_loading(gen);
            e.play_bytes(gen, vec![0u8; 64]);
            let s = tunggu_status(&e, |s| matches!(s.status, PlaybackStatus::Error(_)));
            match s.status {
                PlaybackStatus::Error(m) => assert!(m.contains("Perangkat audio"), "{m}"),
                lain => panic!("harusnya Error, dapat {lain:?}"),
            }
            assert!(s.perangkat_hilang);
        }

        // Perintah lain tidak boleh membuat thread panik.
        e.toggle_pause();
        e.seek_ms(5_000);
        e.set_volume(0.3);
        e.bunyikan(SfxDek::Ganti);
        e.stop();
        let s = tunggu_status(&e, |s| s.status == PlaybackStatus::Idle);
        assert_eq!(s.status, PlaybackStatus::Idle);
        assert!((s.volume - 0.3).abs() < 0.01);
    }

    #[test]
    fn pulihkan_jeda_mengembalikan_status_jeda_di_titik_lanjut() {
        let e = AudioEngine::new();
        e.set_loading(1);
        e.set_error(1, "Perangkat audio tidak tersedia: x".into());
        e.pulihkan_jeda(93_000, 200_000);
        let s = e.snapshot();
        assert_eq!(s.status, PlaybackStatus::Paused);
        assert_eq!(s.position_ms, 93_000);
        assert_eq!(s.durasi_ms, 200_000);
    }
}
