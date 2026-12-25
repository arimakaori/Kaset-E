//! Autentikasi Google (Supabase PKCE) dan sinkronisasi dua arah.
//!
//! Aturan data mengikuti `docs/SYNC-CONTRACT.md` milik PR #31:
//! identitas playlist = `client_uuid`, tombstone ≤ 30 hari, last-write-wins
//! berbasis `updated_at`, riwayat memakai `played_at` asli.
//!
//! Jaringan berjalan di thread terpisah dan hasilnya dikirim lewat channel;
//! UI hanya memanggil `poll` dari timer 250 ms yang sudah ada.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use kaset_core::auth::{self as core_auth, SUPABASE_ANON_KEY, SUPABASE_URL};
use kaset_core::db::listen::ListenEventSync;
use kaset_core::db::{self, Db};
use kaset_core::models::HistoryEntry;
use serde::Deserialize;

use crate::{appdata, Root};

const CALLBACK_URL: &str = "http://127.0.0.1:3000/callback";
const UMUR_TOMBSTONE_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// Generasi sesi untuk membatalkan task login/OTP/sync lama saat logout atau ganti akun.
static AUTH_GEN: AtomicU64 = AtomicU64::new(0);

/// Kunci serialisasi I/O `auth.json` + avatar agar thread sync lama tidak pernah
/// menimpa berkas sesi akun baru sesudah `AUTH_GEN` naik.
static SESSION_IO_LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn auth_gen_sekarang() -> u64 {
    AUTH_GEN.load(Ordering::SeqCst)
}

pub(crate) fn auth_gen_naik() -> u64 {
    AUTH_GEN.fetch_add(1, Ordering::SeqCst) + 1
}

pub(crate) fn auth_gen_aktif(gen: u64) -> bool {
    AUTH_GEN.load(Ordering::SeqCst) == gen
}

/// Validasi bahwa hasil sync latar belakang masih milik sesi & akun yang aktif sekarang.
fn terima_synced_event(
    aktif: Option<&Session>,
    event_gen: u64,
    current_gen: u64,
    incoming: &Session,
) -> bool {
    if event_gen != current_gen {
        return false;
    }
    aktif.is_some_and(|cur| !cur.user_id.is_empty() && cur.user_id == incoming.user_id)
}

fn http_client() -> Result<reqwest::Client, String> {
    kaset_core::http_client::new_client_with_timeout(HTTP_TIMEOUT).map_err(|e| e.to_string())
}

fn sekarang_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn iso_ke_ms(iso: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(iso)
        .map(|t| t.timestamp_millis())
        .unwrap_or(0)
}

fn ms_ke_iso(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn session_path() -> Option<PathBuf> {
    appdata::data_dir().map(|d| d.join("auth.json"))
}

fn avatar_path() -> Option<PathBuf> {
    appdata::data_dir().map(|d| d.join("avatar.img"))
}

/// Counter revisi lokal untuk cache-busting instan GPUI `img(PathBuf)`.
static AVATAR_REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Salinan `avatar.img` bernama sesuai revisi & isinya; salinan lama dibersihkan.
/// Sinkronisasi tetap memakai `avatar_path()` (berkas asli).
fn avatar_berversi() -> Option<PathBuf> {
    let asli = avatar_path()?;
    let meta = std::fs::metadata(&asli).ok().filter(|m| m.is_file())?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let rev = AVATAR_REV.load(std::sync::atomic::Ordering::Relaxed);
    let dir = asli.parent()?;
    let nama = format!("avatar-{rev}-{mtime}-{}.img", meta.len());
    let tujuan = dir.join(&nama);
    if !tujuan.is_file() {
        std::fs::copy(&asli, &tujuan).ok()?;
        if let Ok(isi) = std::fs::read_dir(dir) {
            for e in isi.flatten() {
                let n = e.file_name();
                let n = n.to_string_lossy();
                if n.starts_with("avatar-") && n.ends_with(".img") && n != nama {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
    Some(tujuan)
}

/// Simpan byte JPEG foto profil kustom langsung ke `data_dir/avatar.img`
/// lalu naikkan revisi agar seluruh titik UI langsung memperbarui gambar.
pub fn simpan_avatar_lokal(bytes: &[u8]) -> Result<(), String> {
    let p = avatar_path().ok_or("folder data tidak tersedia")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, bytes).map_err(|e| e.to_string())?;
    AVATAR_REV.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// Hapus `avatar.img` dan seluruh salinan cache `avatar-*.img` agar avatar
/// langsung kembali ke inisial/foto Google tanpa menunggu restart.
pub fn hapus_avatar_lokal() {
    if let Some(asli) = avatar_path() {
        let _ = std::fs::remove_file(&asli);
        if let Some(dir) = asli.parent() {
            if let Ok(isi) = std::fs::read_dir(dir) {
                for e in isi.flatten() {
                    let n = e.file_name();
                    let n = n.to_string_lossy();
                    if n.starts_with("avatar-") && n.ends_with(".img") {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
        }
    }
    AVATAR_REV.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// Satu definisi sesi untuk desktop & Android (`crates/kaset-core/src/auth.rs`).
pub type Session = core_auth::Session;

#[derive(Debug, Clone, Default)]
pub struct AuthState {
    pub session: Option<Session>,
    pub syncing: bool,
    pub last_sync: Option<String>,
    pub error: Option<String>,
    pub notice: Option<String>,
}

impl AuthState {
    pub fn load() -> Self {
        let session = session_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<Session>(&s).ok());
        Self {
            session,
            ..Default::default()
        }
    }

    pub fn email(&self) -> Option<&str> {
        self.session.as_ref().and_then(|s| s.email.as_deref())
    }

    pub fn nama(&self) -> &str {
        self.session
            .as_ref()
            .map(|s| s.name.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Pemilik Lokal")
    }

    /// Foto profil untuk ditampilkan. GPUI men-cache gambar berdasarkan path, sedangkan
    /// foto baru ditulis ke `avatar.img` yang sama; jadi yang dikembalikan salinan
    /// berversi (`avatar-<mtime>-<ukuran>.img`) supaya foto yang diganti langsung tampil.
    pub fn avatar(&self) -> Option<PathBuf> {
        avatar_berversi()
    }

    pub fn masuk(&self) -> bool {
        self.session.is_some()
    }
}

#[derive(Debug)]
pub enum AuthEvent {
    Login {
        gen: u64,
        session: Box<Session>,
    },
    LoginYoutube {
        gen: u64,
        session: Box<Session>,
    },
    Synced {
        gen: u64,
        session: Box<Session>,
        laporan: Laporan,
    },
    YoutubeLikedSynced {
        gen: u64,
        report: kaset_core::db::playlist::YouTubeLikedSyncReport,
    },
    YoutubeLikedNeedsReauth {
        gen: u64,
        msg: String,
    },
    YoutubeLikedGagal {
        gen: u64,
        msg: String,
    },
    Gagal {
        gen: u64,
        msg: String,
    },
    /// Kode OTP berhasil diminta; UI pindah ke langkah verifikasi.
    OtpTerkirim {
        gen: u64,
    },
    /// Kirim/verifikasi OTP gagal; pesan sudah ramah pengguna.
    OtpGagal {
        gen: u64,
        msg: String,
    },
}

#[derive(Debug, Default, Clone)]
pub struct Laporan {
    pub playlist: usize,
    pub favorit: usize,
    pub riwayat: usize,
    pub peringatan: Vec<String>,
}

impl Laporan {
    pub fn ringkas(&self) -> String {
        format!(
            "{} playlist · {} favorit · {} riwayat",
            self.playlist, self.favorit, self.riwayat
        )
    }
}

/// Tulis berkas sesi dengan izin hanya-pemilik (0600) di Unix.
///
/// `fs::write` mengikuti umask, jadi di sistem dengan umask longgar token
/// Supabase bisa terbaca pengguna lain. Windows tidak punya mode POSIX; folder
/// data pengguna sudah dibatasi ACL.
fn tulis_privat(p: &std::path::Path, isi: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(p)?;
        f.write_all(isi)?;
        // Berkas lama bisa saja dibuat dengan mode lebih longgar.
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(p, isi)
    }
}

pub(crate) fn simpan_session_untuk_gen(s: &Session, gen: u64) -> Result<(), String> {
    let _guard = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !auth_gen_aktif(gen) {
        return Err("sesi sudah berubah".into());
    }
    let p = session_path().ok_or("folder data tidak tersedia")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    tulis_privat(&p, json.as_bytes()).map_err(|e| e.to_string())
}

pub fn keluar() {
    let _guard = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = session_path() {
        let _ = std::fs::remove_file(p);
    }
    hapus_avatar_lokal();
}

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn pkce() -> Result<(String, String), String> {
    let mut raw = [0u8; 32];
    getrandom::getrandom(&mut raw).map_err(|e| e.to_string())?;
    let verifier = b64url(&raw);
    use sha2::Digest;
    let challenge = b64url(&sha2::Sha256::digest(verifier.as_bytes()));
    Ok((verifier, challenge))
}

fn buka_browser(url: &str) -> Result<(), String> {
    open::that(url).map_err(|e| e.to_string())
}

/// Nonce sekali pakai untuk satu sesi login.
fn nonce_acak() -> Result<String, String> {
    let mut raw = [0u8; 16];
    getrandom::getrandom(&mut raw).map_err(|e| e.to_string())?;
    Ok(b64url(&raw))
}

/// Mulai login Google lewat Supabase PKCE. Loopback server berjalan maksimal 5 menit.
pub fn mulai_login(tx: Sender<AuthEvent>) -> Result<(), String> {
    mulai_login_opsi(tx, None, false, false)
}

/// Mulai login Google lewat Supabase PKCE dengan opsi scope & prompt tambahan
/// (mis. `youtube.readonly` + `prompt=consent` untuk YouTube Liked Sync).
pub fn mulai_login_opsi(
    tx: Sender<AuthEvent>,
    scopes: Option<String>,
    prompt_consent: bool,
    untuk_yt_liked: bool,
) -> Result<(), String> {
    let (verifier, challenge) = pkce()?;
    let nonce = nonce_acak()?;
    let listener = TcpListener::bind("127.0.0.1:3000")
        .map_err(|e| format!("port 3000 tidak bisa dipakai: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;

    let auth_url = core_auth::build_google_oauth_url(
        SUPABASE_URL,
        CALLBACK_URL,
        &challenge,
        scopes.as_deref(),
        prompt_consent,
    );

    let gen = auth_gen_naik();
    let kirim_gagal = move |tx: &Sender<AuthEvent>, msg: String| {
        let ev = if untuk_yt_liked {
            AuthEvent::YoutubeLikedGagal { gen, msg }
        } else {
            AuthEvent::Gagal { gen, msg }
        };
        let _ = tx.send(ev);
    };

    std::thread::spawn(move || {
        if let Err(e) = buka_browser(&auth_url) {
            if auth_gen_aktif(gen) {
                kirim_gagal(&tx, format!("gagal membuka browser: {e}"));
            }
            return;
        }

        let code = match tunggu_code(listener, &nonce, gen) {
            Ok(c) => c,
            Err(e) => {
                if auth_gen_aktif(gen) {
                    kirim_gagal(&tx, e);
                }
                return;
            }
        };

        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                if auth_gen_aktif(gen) {
                    kirim_gagal(&tx, e.to_string());
                }
                return;
            }
        };
        let hasil = rt.block_on(tukar_code(&code, &verifier));
        if !auth_gen_aktif(gen) {
            return;
        }
        match hasil {
            Ok(session) => {
                if simpan_session_untuk_gen(&session, gen).is_err() {
                    return;
                }
                if let Some(url) = session.avatar_url.clone() {
                    if auth_gen_aktif(gen) {
                        let _ = rt.block_on(unduh_avatar_untuk_gen(&url, gen));
                    }
                }
                if !auth_gen_aktif(gen) {
                    return;
                }
                let ev = if untuk_yt_liked {
                    AuthEvent::LoginYoutube {
                        gen,
                        session: Box::new(session),
                    }
                } else {
                    AuthEvent::Login {
                        gen,
                        session: Box::new(session),
                    }
                };
                let _ = tx.send(ev);
            }
            Err(e) => {
                if auth_gen_aktif(gen) {
                    kirim_gagal(&tx, e);
                }
            }
        }
    });
    Ok(())
}

/// Batas baca satu permintaan callback. Request browser normal jauh di bawah
/// ini; batasnya menjaga buffer tidak tumbuh tanpa henti.
const MAKS_PERMINTAAN: usize = 8192;

/// Keputusan atas satu permintaan HTTP ke loopback.
#[derive(Debug, PartialEq, Eq)]
enum PermintaanCallback {
    /// `/callback`: sajikan halaman jembatan, jangan sentuh kode di URL-nya.
    Halaman,
    /// `/_terima` dengan nonce benar: kode siap ditukar.
    Terima(String),
    /// `/_terima` dengan nonce benar tapi login gagal di sisi Supabase.
    Gagal(String),
    Tolak,
}

/// Putuskan apa yang harus dilakukan atas satu permintaan callback.
///
/// Kode di `/callback?code=...` sengaja **tidak** dipercaya: siapa pun di mesin
/// ini bisa membuka URL itu, dan `state` tidak bisa dipakai karena GoTrue
/// menimpanya dengan ID flow miliknya. Kode baru diterima lewat `/_terima`
/// yang membawa nonce acak; nonce itu hanya ada di halaman jembatan, yang
/// tidak bisa dibaca skrip lintas origin dan tidak boleh dibingkai iframe.
fn periksa_permintaan(target: &str, nonce: &str) -> PermintaanCallback {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    match path {
        "/callback" => PermintaanCallback::Halaman,
        "/_terima" => {
            let mut n = None;
            let mut code = None;
            let mut pesan = None;
            for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
                match k.as_ref() {
                    "n" => n = Some(v.into_owned()),
                    "code" => code = Some(v.into_owned()),
                    "pesan" => pesan = Some(v.into_owned()),
                    _ => {}
                }
            }
            if n.as_deref() != Some(nonce) {
                return PermintaanCallback::Tolak;
            }
            match (code, pesan) {
                (Some(c), _) if !c.is_empty() => PermintaanCallback::Terima(c),
                (_, Some(p)) if !p.trim().is_empty() => PermintaanCallback::Gagal(p),
                _ => PermintaanCallback::Tolak,
            }
        }
        _ => PermintaanCallback::Tolak,
    }
}

/// Halaman jembatan: membaca `code` dari query di sisi browser lalu
/// mengirimnya kembali bersama nonce. Tidak ada teks dari URL yang
/// dipantulkan server, jadi tidak ada jalur XSS di sini.
fn halaman_jembatan(nonce: &str) -> String {
    format!(
        "<!doctype html><meta charset=utf-8><title>Kaset</title><body style=\"font-family:system-ui;background:#0B0F14;color:#E9E5DC;display:grid;place-items:center;height:100vh;margin:0\"><div style=\"text-align:center\"><h2 style=\"color:#FFE600\">KASET</h2><p id=\"status\">Menyambungkan ke Kaset...</p></div><script>const q=new URLSearchParams(location.search);const el=document.getElementById('status');const kode=q.get('code');const kirim=(s)=>fetch('/_terima?n={nonce}&'+s).then(r=>r.ok?null:Promise.reject()).then(()=>{{el.textContent='Login berhasil. Kembali ke Kaset.';setTimeout(()=>window.close(),1500);}}).catch(()=>{{el.textContent='Gagal menghubungkan ke Kaset.';}});if(kode){{kirim('code='+encodeURIComponent(kode));}}else{{el.textContent=q.get('error_description')||'Kode OAuth tidak ditemukan.';kirim('pesan='+encodeURIComponent(el.textContent));}}</script>"
    )
}

fn balasan(status: &str, tipe: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {tipe}\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: frame-ancestors 'none'\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn kirim_balasan(stream: &mut std::net::TcpStream, isi: &str) {
    let _ = stream.write_all(isi.as_bytes());
    let _ = stream.flush();
}

fn tunggu_code(listener: TcpListener, nonce: &str, gen: u64) -> Result<String, String> {
    let mulai = Instant::now();
    while mulai.elapsed() < Duration::from_secs(300) {
        if !auth_gen_aktif(gen) {
            return Err("login dibatalkan".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                let mut buf = [0u8; MAKS_PERMINTAAN];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let target = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                match periksa_permintaan(target, nonce) {
                    PermintaanCallback::Halaman => {
                        let body = halaman_jembatan(nonce);
                        kirim_balasan(
                            &mut stream,
                            &balasan("200 OK", "text/html; charset=utf-8", &body),
                        );
                    }
                    PermintaanCallback::Terima(code) => {
                        kirim_balasan(
                            &mut stream,
                            &balasan("200 OK", "text/plain; charset=utf-8", "ok"),
                        );
                        return Ok(code);
                    }
                    PermintaanCallback::Gagal(pesan) => {
                        kirim_balasan(
                            &mut stream,
                            &balasan("200 OK", "text/plain; charset=utf-8", "ok"),
                        );
                        return Err(pesan);
                    }
                    PermintaanCallback::Tolak => {
                        kirim_balasan(
                            &mut stream,
                            &balasan("400 Bad Request", "text/plain; charset=utf-8", "ditolak"),
                        );
                    }
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("waktu login habis (5 menit)".into())
}

async fn tukar_code(code: &str, verifier: &str) -> Result<Session, String> {
    let client = http_client()?;
    let body = serde_json::json!({ "auth_code": code, "code_verifier": verifier });
    let resp = client
        .post(format!("{SUPABASE_URL}/auth/v1/token?grant_type=pkce"))
        .header("apikey", SUPABASE_ANON_KEY)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    kaset_core::clock::sync_from_headers(resp.headers());
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("token {status}: {text}"));
    }
    parse_session(&text)
}

fn parse_session(text: &str) -> Result<Session, String> {
    core_auth::parse_session_payload(text).map_err(|e| e.to_string())
}

async fn segarkan(session: &mut Session, gen: u64) -> Result<(), String> {
    if !session.kedaluwarsa() {
        return Ok(());
    }
    let client = http_client()?;
    let resp = client
        .post(format!(
            "{SUPABASE_URL}/auth/v1/token?grant_type=refresh_token"
        ))
        .header("apikey", SUPABASE_ANON_KEY)
        .json(&serde_json::json!({ "refresh_token": session.refresh_token }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    kaset_core::clock::sync_from_headers(resp.headers());
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("refresh {status}: {text}"));
    }
    let mut baru = parse_session(&text)?;
    baru.merge_provider_token_from(session);
    *session = baru;
    simpan_session_untuk_gen(session, gen)?;
    Ok(())
}

/// Batas ukuran avatar. Lebih dari ini bukan foto profil, dan tanpa batas
/// server jahat bisa memaksa aplikasi menulis berkas raksasa ke disk.
const MAKS_AVATAR: usize = 2 * 1024 * 1024;

/// Avatar harus https tanpa kredensial di URL-nya.
fn avatar_url_sah(url: &str) -> bool {
    match url::Url::parse(url) {
        Ok(u) => {
            u.scheme() == "https"
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        }
        Err(_) => false,
    }
}

/// Tipe konten yang boleh disimpan sebagai avatar.
fn avatar_tipe_sah(tipe: Option<&str>) -> bool {
    tipe.map(|t| t.trim().to_ascii_lowercase().starts_with("image/"))
        .unwrap_or(false)
}

async fn unduh_avatar_bytes(url: &str) -> Result<Vec<u8>, String> {
    if !avatar_url_sah(url) {
        return Err("avatar harus https".into());
    }
    let client = kaset_core::http_client::new_client_with_timeout(Duration::from_secs(20))
        .map_err(|e| e.to_string())?;
    ambil_avatar_dari(&client, url).await
}

/// Bagian jaringan yang tidak peduli skema, supaya bisa diuji lewat server
/// loopback `http://` tanpa melonggarkan aturan `unduh_avatar_bytes`.
async fn ambil_avatar_dari(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let mut resp = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("avatar {}", resp.status()));
    }
    let tipe = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    if !avatar_tipe_sah(tipe.as_deref()) {
        return Err("avatar bukan gambar".into());
    }
    if resp
        .content_length()
        .is_some_and(|n| n > MAKS_AVATAR as u64)
    {
        return Err("avatar terlalu besar".into());
    }
    // `Content-Length` bisa bohong atau tidak ada (chunked), jadi batas tetap
    // ditegakkan saat byte mengalir.
    let mut isi = Vec::new();
    while let Some(bagian) = resp.chunk().await.map_err(|e| e.to_string())? {
        if isi.len() + bagian.len() > MAKS_AVATAR {
            return Err("avatar terlalu besar".into());
        }
        isi.extend_from_slice(&bagian);
    }
    if isi.is_empty() {
        return Err("avatar kosong".into());
    }
    Ok(isi)
}

async fn unduh_avatar_untuk_gen(url: &str, gen: u64) -> Result<(), String> {
    let bytes = unduh_avatar_bytes(url).await?;
    let _guard = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !auth_gen_aktif(gen) {
        return Err("sesi sudah berubah".into());
    }
    simpan_avatar_lokal(&bytes)
}

async fn panggil(
    client: &reqwest::Client,
    method: reqwest::Method,
    path: &str,
    token: &str,
    body: Option<serde_json::Value>,
    prefer: Option<&str>,
) -> Result<serde_json::Value, String> {
    let mut req = client
        .request(method, format!("{SUPABASE_URL}/rest/v1/{path}"))
        .header("apikey", SUPABASE_ANON_KEY)
        .header("Authorization", format!("Bearer {token}"));
    if let Some(p) = prefer {
        req = req.header("Prefer", p);
    }
    if let Some(b) = body {
        req = req.json(&b);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    kaset_core::clock::sync_from_headers(resp.headers());
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("{status}: {text}"));
    }
    if text.trim().is_empty() {
        return Ok(serde_json::Value::Null);
    }
    serde_json::from_str(&text).map_err(|e| format!("respons cloud tidak valid: {e}"))
}

const SYNC_PAGE_SIZE: usize = 500;
const SYNC_MAX_PAGES: usize = 50;

async fn panggil_semua<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    path: &str,
    token: &str,
) -> Result<Vec<T>, String> {
    let mut semua = Vec::new();
    let sep = if path.contains('?') { '&' } else { '?' };
    for page in 0..SYNC_MAX_PAGES {
        let offset = page * SYNC_PAGE_SIZE;
        let paged = format!("{path}{sep}limit={SYNC_PAGE_SIZE}&offset={offset}");
        let v = panggil(client, reqwest::Method::GET, &paged, token, None, None).await?;
        let batch: Vec<T> = serde_json::from_value(v)
            .map_err(|e| format!("respons halaman sync tidak valid: {e}"))?;
        let count = batch.len();
        semua.extend(batch);
        if count < SYNC_PAGE_SIZE {
            break;
        }
    }
    Ok(semua)
}

/// Tarik remote config (`monthly_recap`) secara best-effort di thread terpisah
/// saat startup agar tidak memblokir UI dan tidak memunculkan error ke pengguna.
pub fn mulai_fetch_remote_config(db: Arc<Db>) {
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        let Ok(client) = http_client() else {
            return;
        };
        rt.block_on(async {
            let _ = kaset_core::remote_config::fetch_dan_simpan_recap_config(
                &db,
                &client,
                SUPABASE_URL,
                SUPABASE_ANON_KEY,
            )
            .await;
            // Sinkronkan Trusted Clock dari header HTTP `Date` server (anti-exploit kalender).
            // WAJIB di dalam blok `async` karena `reqwest::RequestBuilder::send()` mendaftarkan
            // timeout ke reactor Tokio secara eager saat dipanggil.
            if let Ok(resp) = client.head(SUPABASE_URL).send().await {
                if let Some(date_hdr) = resp
                    .headers()
                    .get(reqwest::header::DATE)
                    .and_then(|v| v.to_str().ok())
                {
                    if kaset_core::seasonal_event::sync_server_time_from_http_date(&db, date_hdr) {
                        crate::seasonal_ui::invalidasi_cache_seasonal();
                    }
                }
            }
        });
    });
}

pub fn mulai_sync(db: Arc<Db>, session: Session, tx: Sender<AuthEvent>) {
    let gen = auth_gen_sekarang();
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                if auth_gen_aktif(gen) {
                    let _ = tx.send(AuthEvent::Gagal {
                        gen,
                        msg: e.to_string(),
                    });
                }
                return;
            }
        };
        if let Ok(client) = http_client() {
            let _ = rt.block_on(kaset_core::remote_config::fetch_dan_simpan_recap_config(
                &db,
                &client,
                SUPABASE_URL,
                SUPABASE_ANON_KEY,
            ));
        }
        match rt.block_on(sync_penuh(&db, session, gen)) {
            Ok((session, laporan)) => {
                if auth_gen_aktif(gen) {
                    let _ = tx.send(AuthEvent::Synced {
                        gen,
                        session: Box::new(session),
                        laporan,
                    });
                }
            }
            Err(e) => {
                if auth_gen_aktif(gen) {
                    let _ = tx.send(AuthEvent::Gagal { gen, msg: e });
                }
            }
        }
    });
}

/// Tarik playlist YouTube Liked (`LL`) di thread worker agar tidak memblokir UI.
pub fn mulai_sync_yt_liked_task(
    state: Arc<kaset_core::state::AppState>,
    provider_token: String,
    mode: kaset_core::import::filter_musik::ModeFilter,
    tx: Sender<AuthEvent>,
) {
    let gen = auth_gen_sekarang();
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                if auth_gen_aktif(gen) {
                    let _ = tx.send(AuthEvent::YoutubeLikedGagal {
                        gen,
                        msg: e.to_string(),
                    });
                }
                return;
            }
        };
        let hasil = rt.block_on(state.sync_youtube_liked_mode(&provider_token, mode));
        if !auth_gen_aktif(gen) {
            return;
        }
        match hasil {
            Ok(report) => {
                let _ = tx.send(AuthEvent::YoutubeLikedSynced { gen, report });
            }
            Err(kaset_core::import::youtube_liked::YouTubeLikedError::NeedsReauth(msg)) => {
                let _ = tx.send(AuthEvent::YoutubeLikedNeedsReauth { gen, msg });
            }
            Err(e) => {
                let _ = tx.send(AuthEvent::YoutubeLikedGagal {
                    gen,
                    msg: e.to_string(),
                });
            }
        }
    });
}

/// Hapus riwayat cloud di thread sendiri; UI memantau lewat channel.
///
/// Tidak memakai `auth_rx` supaya hasil sync yang sedang berjalan tidak
/// tercampur atau hilang saat tombol hapus ditekan.
pub fn mulai_hapus_riwayat_cloud(mut session: Session, tx: Sender<Result<(), String>>) {
    let gen = auth_gen_sekarang();
    std::thread::spawn(move || {
        let hasil = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| {
                rt.block_on(async move {
                    segarkan(&mut session, gen).await?;
                    core_auth::hapus_riwayat_cloud(&session.access_token, &session.user_id)
                        .await
                        .map_err(|e| e.to_string())
                })
            });
        let _ = tx.send(hasil);
    });
}

#[derive(Debug, Clone, Deserialize)]
struct CloudPlaylist {
    client_uuid: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    cover_mode: Option<String>,
    #[serde(default)]
    cover_url: Option<String>,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct CloudTrack {
    playlist_client_uuid: String,
    video_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    duration_ms: Option<i64>,
    #[serde(default)]
    position: Option<i64>,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct CloudFavorite {
    video_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    duration_ms: Option<i64>,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct CloudHistory {
    video_id: String,
    title: String,
    artist: String,
    album: Option<String>,
    duration_ms: Option<i64>,
    played_at: i64,
}

fn raw<T>(
    db: &Db,
    f: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T>,
) -> Result<T, String> {
    db.with(|c| Ok(f(c)?)).map_err(|e| e.to_string())
}

struct BarisPlaylist {
    uuid: String,
    name: String,
    description: Option<String>,
    cover_mode: String,
    cover_url: Option<String>,
    updated_at: i64,
}

fn baris_playlist(db: &Db) -> Result<Vec<BarisPlaylist>, String> {
    raw(db, |c| {
        let mut stmt = c.prepare(
            "SELECT uuid, name, COALESCE(description,''), COALESCE(cover_mode,'auto'), cover_url, updated_at
             FROM playlists WHERE deleted_at IS NULL AND uuid IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(BarisPlaylist {
                uuid: r.get(0)?,
                name: r.get(1)?,
                description: Some(r.get(2)?),
                cover_mode: r.get(3)?,
                cover_url: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    })
}

/// (uuid playlist, video_id, judul, artis, album, durasi, posisi, updated_at)
type BarisTrackPlaylist = (
    String,
    String,
    String,
    String,
    Option<String>,
    i64,
    i64,
    i64,
);
/// (video_id, judul, artis, album, durasi, updated_at)
type BarisFavorit = (String, String, String, Option<String>, i64, i64);

fn track_playlist(db: &Db) -> Result<Vec<BarisTrackPlaylist>, String> {
    raw(db, |c| {
        let mut stmt = c.prepare(
            "SELECT p.uuid, pt.video_id, t.title, t.artist, t.album,
                    COALESCE(t.duration_ms,0), pt.position, pt.updated_at
             FROM playlist_tracks pt
             JOIN playlists p ON p.id = pt.playlist_id
             JOIN tracks t ON t.video_id = pt.video_id
             WHERE pt.deleted_at IS NULL AND p.deleted_at IS NULL AND p.uuid IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    })
}

fn favorit_lokal(db: &Db) -> Result<Vec<BarisFavorit>, String> {
    raw(db, |c| {
        let mut stmt = c.prepare(
            "SELECT f.video_id, t.title, t.artist, t.album,
                    COALESCE(t.duration_ms,0), f.updated_at
             FROM favorites f JOIN tracks t ON t.video_id = f.video_id
             WHERE f.deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    })
}

/// Terapkan playlist hidup dari cloud lewat primitif core.
///
/// Primitif ini yang memegang aturan last-write-wins dan `deleted_at = NULL`
/// hanya ketika cloud benar-benar lebih baru, jadi tombstone lokal yang lebih
/// baru tidak bisa dihidupkan kembali oleh snapshot cloud lama.
fn terapkan_playlist_cloud(db: &Db, rows: &[CloudPlaylist]) -> usize {
    let mut berubah = 0;
    for cloud in rows {
        let desk = cloud
            .description
            .as_deref()
            .filter(|s| !s.trim().is_empty());
        let cover = cloud.cover_mode.as_deref().unwrap_or("auto");
        let diterapkan = db::sync::apply_playlist(
            db,
            &cloud.client_uuid,
            &cloud.name,
            desk,
            cover,
            iso_ke_ms(&cloud.updated_at),
        )
        .unwrap_or(false);
        berubah += usize::from(diterapkan);
    }
    berubah
}

/// Terapkan track cloud: tombstone di-hard-delete bila lebih baru/sama, baris hidup lewat LWW core.
fn terapkan_track_cloud(db: &Db, rows: &[CloudTrack]) -> usize {
    let mut berubah = 0;
    for ct in rows {
        if let Some(del) = &ct.deleted_at {
            let del_ms = iso_ke_ms(del);
            if let Ok(Some(pl_id)) = db::playlist::id_by_uuid(db, ct.playlist_client_uuid.trim()) {
                let lokal_up: Option<i64> = raw(db, |c| {
                    let mut stmt = c.prepare(
                        "SELECT updated_at FROM playlist_tracks WHERE playlist_id = ?1 AND video_id = ?2",
                    )?;
                    let mut rows = stmt.query(rusqlite::params![pl_id, &ct.video_id])?;
                    Ok(rows.next()?.map(|r| r.get(0).unwrap_or(0)))
                })
                .ok()
                .flatten();
                if lokal_up.map(|up| up <= del_ms).unwrap_or(true) {
                    let _ =
                        db::sync::hapus_permanen_track(db, &ct.playlist_client_uuid, &ct.video_id);
                }
            }
            continue;
        }
        let baris = db::sync::BarisTrackSync {
            playlist_uuid: &ct.playlist_client_uuid,
            video_id: &ct.video_id,
            title: &ct.title,
            artist: &ct.artist,
            album: ct.album.as_deref(),
            duration_ms: ct.duration_ms.unwrap_or(-1),
            position: ct.position.unwrap_or(-1),
            updated_at: iso_ke_ms(&ct.updated_at),
        };
        if db::sync::apply_track(db, &baris).unwrap_or(false) {
            berubah += 1;
        }
    }
    berubah
}

/// Terapkan favorit cloud: tombstone di-hard-delete bila lebih baru/sama, baris hidup lewat LWW core.
fn terapkan_favorit_cloud(db: &Db, rows: &[CloudFavorite]) -> usize {
    let mut berubah = 0;
    for cf in rows {
        if let Some(del) = &cf.deleted_at {
            let del_ms = iso_ke_ms(del);
            let lokal_up: Option<i64> = raw(db, |c| {
                let mut stmt = c.prepare("SELECT updated_at FROM favorites WHERE video_id = ?1")?;
                let mut rows = stmt.query([&cf.video_id])?;
                Ok(rows.next()?.map(|r| r.get(0).unwrap_or(0)))
            })
            .ok()
            .flatten();
            if lokal_up.map(|up| up <= del_ms).unwrap_or(true) {
                let _ = db::sync::hapus_permanen_favorit(db, &cf.video_id);
            }
            continue;
        }
        let diterapkan = db::sync::apply_favorite(
            db,
            &cf.video_id,
            &cf.title,
            &cf.artist,
            cf.album.as_deref(),
            cf.duration_ms,
            iso_ke_ms(&cf.updated_at),
        )
        .unwrap_or(false);
        berubah += usize::from(diterapkan);
    }
    berubah
}

/// Susun payload push playlist dari kondisi DB **setelah** merge.
fn susun_push_playlist(db: &Db, uid: &str, batas: i64) -> Vec<serde_json::Value> {
    let mut push = Vec::new();
    if let Ok(lokal) = baris_playlist(db) {
        for l in lokal {
            push.push(serde_json::json!({
                "user_id": uid,
                "client_uuid": l.uuid,
                "name": l.name,
                "description": l.description.filter(|s| !s.is_empty()),
                "cover_mode": l.cover_mode,
                "cover_url": l.cover_url,
                "updated_at": ms_ke_iso(l.updated_at),
                "deleted_at": null,
            }));
        }
    }
    if let Ok(tomb) = db::playlist::list_tombstones(db) {
        for t in tomb.into_iter().filter(|t| t.deleted_at >= batas) {
            push.push(serde_json::json!({
                "user_id": uid,
                "client_uuid": t.uuid,
                "name": t.name,
                "description": t.description,
                "cover_mode": t.cover_mode,
                "updated_at": ms_ke_iso(t.deleted_at),
                "deleted_at": ms_ke_iso(t.deleted_at),
            }));
        }
    }
    push
}

/// Susun payload push track dari kondisi DB setelah merge.
fn susun_push_track(db: &Db, uid: &str, batas: i64) -> Vec<serde_json::Value> {
    let mut push = Vec::new();
    if let Ok(lokal) = track_playlist(db) {
        for (pl_uuid, vid, title, artist, album, dur, pos, up) in lokal {
            push.push(serde_json::json!({
                "user_id": uid,
                "playlist_client_uuid": pl_uuid,
                "video_id": vid,
                "title": title,
                "artist": artist,
                "album": album,
                "duration_ms": dur,
                "position": pos,
                "updated_at": ms_ke_iso(up),
                "deleted_at": null,
            }));
        }
    }
    if let Ok(tomb) = db::playlist::list_track_tombstones(db) {
        for t in tomb.into_iter().filter(|t| t.deleted_at >= batas) {
            push.push(serde_json::json!({
                "user_id": uid,
                "playlist_client_uuid": t.playlist_uuid,
                "video_id": t.video_id,
                "title": t.title,
                "artist": t.artist,
                "album": t.album,
                "duration_ms": t.duration_ms,
                "position": t.position,
                "updated_at": ms_ke_iso(t.deleted_at),
                "deleted_at": ms_ke_iso(t.deleted_at),
            }));
        }
    }
    push
}

/// Susun payload push favorit dari kondisi DB setelah merge.
fn susun_push_favorit(db: &Db, uid: &str, batas: i64) -> Vec<serde_json::Value> {
    let mut push = Vec::new();
    if let Ok(lokal) = favorit_lokal(db) {
        for (vid, title, artist, album, dur, up) in lokal {
            push.push(serde_json::json!({
                "user_id": uid,
                "video_id": vid,
                "title": title,
                "artist": artist,
                "album": album,
                "duration_ms": dur,
                "updated_at": ms_ke_iso(up),
                "deleted_at": null,
            }));
        }
    }
    if let Ok(tomb) = db::library::list_tombstones(db) {
        for t in tomb.into_iter().filter(|t| t.deleted_at >= batas) {
            push.push(serde_json::json!({
                "user_id": uid,
                "video_id": t.video_id,
                "title": t.title,
                "artist": t.artist,
                "album": t.album,
                "duration_ms": t.duration_ms,
                "updated_at": ms_ke_iso(t.deleted_at),
                "deleted_at": ms_ke_iso(t.deleted_at),
            }));
        }
    }
    push
}

/// Empat preferensi yang ikut `cloud_user_preferences`, kuncinya sama dengan
/// Tauri (`src/lib/supabase.ts`) supaya satu baris cloud dipakai dua klien.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
struct PreferensiLokal {
    theme: Option<String>,
    accent: Option<String>,
    lang: Option<String>,
    quality: Option<String>,
}

/// Serialisasi snapshot dengan urutan kunci yang sama seperti
/// `snapshotPreferensi` di `src/lib/syncPure.ts`.
fn snapshot_preferensi(p: &PreferensiLokal) -> String {
    serde_json::json!({
        "theme": p.theme,
        "accent": p.accent,
        "lang": p.lang,
        "quality": p.quality,
    })
    .to_string()
}

/// Preferensi lokal dianggap berubah hanya kalau berbeda dari snapshot terakhir
/// yang sudah disinkronkan. Tanpa snapshot, belum ada pembanding.
fn prefs_berubah(p: &PreferensiLokal, snapshot: Option<&str>) -> bool {
    let Some(s) = snapshot else {
        return false;
    };
    match serde_json::from_str::<PreferensiLokal>(s) {
        Ok(lama) => lama != *p,
        Err(_) => true,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum KeputusanPreferensi {
    Terapkan(PreferensiLokal),
    Push(i64),
    Diam,
}

/// Aturan last-write-wins preferensi: cloud hanya menang kalau `updated_at`-nya
/// lebih besar dari waktu perubahan lokal; push hanya kalau lokal berubah.
fn putuskan_preferensi(
    lokal: &PreferensiLokal,
    snapshot: Option<&str>,
    stamp_ms: i64,
    cloud: Option<(&PreferensiLokal, i64)>,
    sekarang_ms: i64,
) -> KeputusanPreferensi {
    let berubah = prefs_berubah(lokal, snapshot);
    let lokal_ms = if berubah { sekarang_ms } else { stamp_ms };
    if let Some((cloud_pref, cloud_ms)) = cloud {
        if cloud_ms > lokal_ms {
            return KeputusanPreferensi::Terapkan(cloud_pref.clone());
        }
    }
    if berubah || snapshot.is_none() {
        let waktu = if lokal_ms > 0 { lokal_ms } else { sekarang_ms };
        return KeputusanPreferensi::Push(waktu);
    }
    KeputusanPreferensi::Diam
}

/// Profil hanya di-push kalau berubah. Avatar yang hilang tidak bisa
/// dikosongkan lewat push field-null, jadi perubahan itu diabaikan.
fn profil_perlu_push(
    nama_terkirim: Option<&str>,
    nama: &str,
    avatar_terkirim: Option<&str>,
    avatar: Option<&str>,
) -> bool {
    nama_terkirim != Some(nama) || (avatar.is_some() && avatar_terkirim != avatar)
}

#[derive(Debug, Clone, Deserialize)]
struct CloudPreferensi {
    theme: Option<String>,
    accent: Option<String>,
    lang: Option<String>,
    quality: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
    updated_at: String,
}

impl CloudPreferensi {
    fn lokal(&self) -> PreferensiLokal {
        PreferensiLokal {
            theme: self.theme.clone(),
            accent: self.accent.clone(),
            lang: self.lang.clone(),
            quality: self.quality.clone(),
        }
    }
}

fn simpan_preferensi_lokal(db: &Db, nilai: &PreferensiLokal) -> Result<(), String> {
    for (key, value) in [
        ("theme", nilai.theme.as_deref()),
        ("accent", nilai.accent.as_deref()),
        ("lang", nilai.lang.as_deref()),
        ("quality", nilai.quality.as_deref()),
    ] {
        if let Some(v) = value {
            db::set_setting(db, key, v).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

async fn sinkron_profil_dan_preferensi(
    db: &Db,
    client: &reqwest::Client,
    uid: &str,
    token: &str,
    sesi: &Session,
    gen: u64,
    lap: &mut Laporan,
) {
    if !auth_gen_aktif(gen) {
        return;
    }
    let lokal = PreferensiLokal {
        theme: db::get_setting(db, "theme").ok().flatten(),
        accent: db::get_setting(db, "accent").ok().flatten(),
        lang: db::get_setting(db, "lang").ok().flatten(),
        quality: db::get_setting(db, "quality").ok().flatten(),
    };
    let stamp = db::get_setting(db, "prefs_updated_at")
        .ok()
        .flatten()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let snapshot = db::get_setting(db, "prefs_snapshot").ok().flatten();

    let cloud = panggil(
        client,
        reqwest::Method::GET,
        &format!(
            "cloud_user_preferences?user_id=eq.{uid}&select=theme,accent,lang,quality,avatar_url,updated_at"
        ),
        token,
        None,
        None,
    )
    .await
    .ok()
    .and_then(|v| serde_json::from_value::<Vec<CloudPreferensi>>(v).ok())
    .and_then(|mut rows| rows.pop());

    let cloud_lokal = cloud.as_ref().map(CloudPreferensi::lokal);
    let cloud_ms = cloud
        .as_ref()
        .map(|c| iso_ke_ms(&c.updated_at))
        .unwrap_or(0);

    match putuskan_preferensi(
        &lokal,
        snapshot.as_deref(),
        stamp,
        cloud_lokal.as_ref().map(|p| (p, cloud_ms)),
        sekarang_ms(),
    ) {
        KeputusanPreferensi::Terapkan(nilai) => {
            if let Err(e) = simpan_preferensi_lokal(db, &nilai) {
                lap.peringatan.push(format!("preferensi: {e}"));
            } else {
                let _ = db::set_setting(db, "prefs_updated_at", &cloud_ms.to_string());
                let _ = db::set_setting(db, "prefs_snapshot", &snapshot_preferensi(&nilai));
            }
        }
        KeputusanPreferensi::Push(waktu) => {
            // Hanya field yang ada; field null bisa mengosongkan setting cloud.
            let mut body = serde_json::json!({
                "user_id": uid,
                "updated_at": ms_ke_iso(waktu),
            });
            for (key, value) in [
                ("theme", lokal.theme.as_deref()),
                ("accent", lokal.accent.as_deref()),
                ("lang", lokal.lang.as_deref()),
                ("quality", lokal.quality.as_deref()),
            ] {
                if let Some(v) = value {
                    body[key] = serde_json::json!(v);
                }
            }
            match panggil(
                client,
                reqwest::Method::POST,
                "cloud_user_preferences?on_conflict=user_id",
                token,
                Some(body),
                Some("resolution=merge-duplicates,return=minimal"),
            )
            .await
            {
                Ok(_) => {
                    let _ = db::set_setting(db, "prefs_updated_at", &waktu.to_string());
                    let _ = db::set_setting(db, "prefs_snapshot", &snapshot_preferensi(&lokal));
                }
                Err(e) => lap.peringatan.push(format!("preferensi: {e}")),
            }
        }
        KeputusanPreferensi::Diam => {}
    }

    // Sinkronisasi avatar akun dua arah lewat Supabase Storage `user-media/{uid}/avatar.jpg`.
    let pending_upload = db::get_setting(db, "profil_avatar_pending_upload")
        .ok()
        .flatten()
        .as_deref()
        == Some("1");
    let reset_google = db::get_setting(db, "profil_avatar_reset_google")
        .ok()
        .flatten()
        .as_deref()
        == Some("1");
    let cached_url = db::get_setting(db, "profil_avatar_cached_url")
        .ok()
        .flatten();
    let cloud_avatar = cloud
        .as_ref()
        .and_then(|c| c.avatar_url.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut target_avatar_push: Option<String> = None;

    if !auth_gen_aktif(gen) {
        return;
    }
    if pending_upload {
        if let Some(p) = avatar_path().filter(|p| p.is_file()) {
            if let Ok(bytes) = std::fs::read(&p) {
                if !auth_gen_aktif(gen) {
                    return;
                }
                let obj = format!("{uid}/avatar.jpg");
                match kaset_core::playlist_cover::upload_user_media(
                    client,
                    SUPABASE_URL,
                    SUPABASE_ANON_KEY,
                    token,
                    &obj,
                    bytes,
                    sekarang_ms(),
                )
                .await
                {
                    Ok(url) => {
                        if !auth_gen_aktif(gen) {
                            return;
                        }
                        let _ = db::set_setting(db, "profil_avatar_pending_upload", "0");
                        let _ = db::set_setting(db, "profil_avatar_cached_url", &url);
                        target_avatar_push = Some(url);
                    }
                    Err(e) => lap.peringatan.push(format!("upload avatar: {e}")),
                }
            }
        }
    } else if reset_google {
        if !auth_gen_aktif(gen) {
            return;
        }
        let _ = db::set_setting(db, "profil_avatar_reset_google", "0");
        if let Some(google_url) = sesi.avatar_url.clone() {
            if unduh_avatar_untuk_gen(&google_url, gen).await.is_ok() && auth_gen_aktif(gen) {
                let _ = db::set_setting(db, "profil_avatar_cached_url", &google_url);
                target_avatar_push = Some(google_url);
            }
        }
    } else if let Some(ref c_url) = cloud_avatar {
        let perlu_unduh = cached_url.as_deref() != Some(c_url.as_str())
            || !avatar_path().is_some_and(|p| p.is_file());
        if perlu_unduh
            && auth_gen_aktif(gen)
            && unduh_avatar_untuk_gen(c_url, gen).await.is_ok()
            && auth_gen_aktif(gen)
        {
            let _ = db::set_setting(db, "profil_avatar_cached_url", c_url);
            let _ = db::set_setting(db, "profil_avatar_terkirim", c_url);
        }
    } else if let Some(google_url) = sesi.avatar_url.clone() {
        // Cloud belum punya avatar_url: kirim foto Google bawaan sekali.
        target_avatar_push = Some(google_url);
    }

    if !auth_gen_aktif(gen) {
        return;
    }

    let nama_terkirim = db::get_setting(db, "profil_nama_terkirim").ok().flatten();
    let avatar_terkirim = db::get_setting(db, "profil_avatar_terkirim").ok().flatten();
    let avatar_kirim = target_avatar_push.as_deref();
    if !profil_perlu_push(
        nama_terkirim.as_deref(),
        &sesi.name,
        avatar_terkirim.as_deref(),
        avatar_kirim,
    ) {
        return;
    }

    // Timestamp = saat perubahan terdeteksi, bukan `now()` tiap sync.
    let mut body = serde_json::json!({
        "user_id": uid,
        "updated_at": ms_ke_iso(sekarang_ms()),
    });
    if nama_terkirim.as_deref() != Some(sesi.name.as_str()) {
        body["display_name"] = serde_json::json!(sesi.name);
    }
    if let Some(a) = avatar_kirim {
        if avatar_terkirim.as_deref() != Some(a) {
            body["avatar_url"] = serde_json::json!(a);
        }
    }
    match panggil(
        client,
        reqwest::Method::POST,
        "cloud_user_preferences?on_conflict=user_id",
        token,
        Some(body),
        Some("resolution=merge-duplicates,return=minimal"),
    )
    .await
    {
        Ok(_) => {
            let _ = db::set_setting(db, "profil_nama_terkirim", &sesi.name);
            if let Some(a) = avatar_kirim {
                let _ = db::set_setting(db, "profil_avatar_terkirim", a);
            }
        }
        Err(e) => lap.peringatan.push(format!("profil: {e}")),
    }
}

async fn sync_penuh(db: &Db, mut session: Session, gen: u64) -> Result<(Session, Laporan), String> {
    segarkan(&mut session, gen).await?;
    let client = http_client()?;
    let token = session.access_token.clone();
    let uid = session.user_id.clone();
    let mut lap = Laporan::default();
    let batas = sekarang_ms() - UMUR_TOMBSTONE_MS;

    // 1. Tarik tombstone cloud lebih dulu agar push tidak menghidupkan kembali.
    let mut pull_pl_ok = true;
    match panggil_semua::<CloudPlaylist>(
        &client,
        &format!(
            "cloud_playlists?user_id=eq.{uid}&deleted_at=not.is.null&select=client_uuid,name,description,cover_mode,updated_at,deleted_at&order=client_uuid.asc"
        ),
        &token,
    )
    .await
    {
        Ok(rows) => {
            for r in rows {
                if let Some(del) = &r.deleted_at {
                    let del_ms = iso_ke_ms(del);
                    if let Ok(Some(id)) = db::playlist::id_by_uuid(db, &r.client_uuid) {
                        let lokal = db::playlist::get(db, id).ok();
                        if lokal.map(|l| l.updated_at <= del_ms).unwrap_or(true) {
                            let _ = db::sync::hapus_permanen_playlist(db, &r.client_uuid);
                        }
                    }
                }
            }
        }
        Err(e) => {
            pull_pl_ok = false;
            lap.peringatan.push(format!("tombstone playlist: {e}"));
        }
    }

    // 2. Playlist hidup: pull last-write-wins, lalu push yang lokal lebih baru.
    match panggil_semua::<CloudPlaylist>(
        &client,
        &format!(
            "cloud_playlists?user_id=eq.{uid}&deleted_at=is.null&select=client_uuid,name,description,cover_mode,cover_url,updated_at,deleted_at&order=client_uuid.asc"
        ),
        &token,
    )
    .await
    {
        Ok(cloud_playlists) => {
            // Merge lewat primitif core: tombstone lokal yang lebih baru menang, dan
            // baris cloud yang lebih baru menghidupkan baris lama (bukan duplikat).
            lap.playlist += terapkan_playlist_cloud(db, &cloud_playlists);

            // Unduh cover kustom dari cloud bila cover_mode == "custom" & cover_url berubah/file belum ada.
            if let Some(cover_dir) = kaset_core::paths::playlist_covers_dir() {
                for cp in &cloud_playlists {
                    if cp.cover_mode.as_deref() != Some("custom") {
                        continue;
                    }
                    let Some(url) = cp.cover_url.as_deref().filter(|s| s.starts_with("https://")) else {
                        continue;
                    };
                    let Ok(Some(id)) = db::playlist::id_by_uuid(db, &cp.client_uuid) else {
                        continue;
                    };
                    let Ok(lokal) = db::playlist::get(db, id) else {
                        continue;
                    };
                    let file_ada = lokal
                        .cover_path
                        .as_deref()
                        .is_some_and(|f| cover_dir.join(f).is_file());
                    if lokal.cover_url.as_deref() == Some(url) && file_ada {
                        continue;
                    }
                    if let Ok(bytes) = kaset_core::playlist_cover::download_image_bytes(&client, url).await {
                        let fname = kaset_core::playlist_cover::file_name_for(id);
                        if std::fs::create_dir_all(&cover_dir).is_ok()
                            && std::fs::write(cover_dir.join(&fname), &bytes).is_ok()
                        {
                            let _ = db::playlist::set_downloaded_cover(db, id, &fname, url);
                        }
                    }
                }
            }

            // Push hanya jika fase pull berhasil agar tidak menimpa data cloud yang lebih baru.
            if pull_pl_ok {
                // Upload cover kustom lokal yang belum punya `cover_url` ke Supabase Storage.
                if let (Ok(semua), Some(cover_dir)) = (
                    db::playlist::list(db),
                    kaset_core::paths::playlist_covers_dir(),
                ) {
                    for pl in semua {
                        if pl.cover_mode != "custom" || pl.cover_url.is_some() {
                            continue;
                        }
                        let (Some(uuid), Some(cpath)) = (pl.uuid.as_deref(), pl.cover_path.as_deref()) else {
                            continue;
                        };
                        let full = cover_dir.join(cpath);
                        let Ok(raw) = std::fs::read(&full) else {
                            continue;
                        };
                        let jpeg = kaset_core::playlist_cover::process(&raw).unwrap_or(raw);
                        let obj = format!("{uid}/playlists/{uuid}.jpg");
                        if let Ok(url) = kaset_core::playlist_cover::upload_user_media(
                            &client,
                            SUPABASE_URL,
                            SUPABASE_ANON_KEY,
                            &token,
                            &obj,
                            jpeg,
                            sekarang_ms(),
                        )
                        .await
                        {
                            let _ = db::playlist::set_cover_url(db, pl.id, Some(&url));
                        }
                    }
                }

                let push_pl = susun_push_playlist(db, &uid, batas);
                if !push_pl.is_empty() {
                    if let Err(e) = panggil(
                        &client,
                        reqwest::Method::POST,
                        "cloud_playlists?on_conflict=user_id,client_uuid",
                        &token,
                        Some(serde_json::Value::Array(push_pl)),
                        Some("resolution=merge-duplicates,return=minimal"),
                    )
                    .await
                    {
                        lap.peringatan.push(format!("playlist: {e}"));
                    }
                }
            }
        }
        Err(e) => {
            lap.peringatan.push(format!("tarik playlist: {e}"));
        }
    }

    // 3. Track playlist.
    match panggil_semua::<CloudTrack>(
        &client,
        &format!(
            "cloud_playlist_tracks?user_id=eq.{uid}&select=playlist_client_uuid,video_id,title,artist,album,duration_ms,position,updated_at,deleted_at&order=playlist_client_uuid.asc,video_id.asc"
        ),
        &token,
    )
    .await
    {
        Ok(cloud_tracks) => {
            terapkan_track_cloud(db, &cloud_tracks);

            // Push dibaca ulang setelah merge (termasuk tombstone ≤ 30 hari).
            let push_tr = susun_push_track(db, &uid, batas);
            if !push_tr.is_empty() {
                if let Err(e) = panggil(
                    &client,
                    reqwest::Method::POST,
                    "cloud_playlist_tracks?on_conflict=user_id,playlist_client_uuid,video_id",
                    &token,
                    Some(serde_json::Value::Array(push_tr)),
                    Some("resolution=merge-duplicates,return=minimal"),
                )
                .await
                {
                    lap.peringatan.push(format!("track playlist: {e}"));
                }
            }
        }
        Err(e) => {
            lap.peringatan.push(format!("tarik track playlist: {e}"));
        }
    }

    // 4. Favorit.
    match panggil_semua::<CloudFavorite>(
        &client,
        &format!(
            "cloud_favorites?user_id=eq.{uid}&select=video_id,title,artist,album,duration_ms,updated_at,deleted_at&order=video_id.asc"
        ),
        &token,
    )
    .await
    {
        Ok(cloud_fav) => {
            lap.favorit += terapkan_favorit_cloud(db, &cloud_fav);

            // Push dibaca ulang setelah merge (termasuk tombstone ≤ 30 hari).
            let push_fav = susun_push_favorit(db, &uid, batas);
            if !push_fav.is_empty() {
                if let Err(e) = panggil(
                    &client,
                    reqwest::Method::POST,
                    "cloud_favorites?on_conflict=user_id,video_id",
                    &token,
                    Some(serde_json::Value::Array(push_fav)),
                    Some("resolution=merge-duplicates,return=minimal"),
                )
                .await
                {
                    lap.peringatan.push(format!("favorit: {e}"));
                }
            }
        }
        Err(e) => {
            lap.peringatan.push(format!("tarik favorit: {e}"));
        }
    }

    // 5. Riwayat: played_at asli, tanpa menimpa dengan now().
    if let Ok(entries) = db::library::history_entries(db, 1000) {
        let rows: Vec<_> = entries
            .iter()
            .map(|h| {
                serde_json::json!({
                    "user_id": uid,
                    "video_id": h.video_id,
                    "title": h.title,
                    "artist": h.artist,
                    "album": h.album,
                    "duration_ms": h.duration_ms.unwrap_or(0) as i64,
                    "played_at": h.played_at,
                })
            })
            .collect();
        let _ = panggil(
            &client,
            reqwest::Method::POST,
            "cloud_play_history?on_conflict=user_id,video_id,played_at",
            &token,
            Some(serde_json::Value::Array(rows)),
            Some("resolution=ignore-duplicates,return=minimal"),
        )
        .await;
    }
    if let Ok(v) = panggil(
        &client,
        reqwest::Method::GET,
        &format!(
            "cloud_play_history?user_id=eq.{uid}&select=video_id,title,artist,album,duration_ms,played_at&order=played_at.desc&limit=1000"
        ),
        &token,
        None,
        None,
    )
    .await
    {
        if let Ok(rows) = serde_json::from_value::<Vec<CloudHistory>>(v) {
            for h in rows {
                let entry = HistoryEntry {
                    video_id: h.video_id,
                    title: h.title,
                    artist: h.artist,
                    album: h.album,
                    duration_ms: h.duration_ms.filter(|d| *d >= 0).map(|d| d as u64),
                    played_at: h.played_at,
                };
                if db::library::import_history(db, &entry).unwrap_or(false) {
                    lap.riwayat += 1;
                }
            }
        }
    }

    // 6. Preferensi profil (last-write-wins) + statistik mendengar.
    sinkron_profil_dan_preferensi(db, &client, &uid, &token, &session, gen, &mut lap).await;
    if !auth_gen_aktif(gen) {
        return Err("sesi sudah berubah".into());
    }

    if let Ok(events) = db::listen::ekspor_event(db, 0) {
        let rows: Vec<_> = events
            .iter()
            .map(|e| {
                serde_json::json!({
                    "user_id": uid,
                    "video_id": e.video_id,
                    "started_at": e.started_at,
                    "delta_ms": e.delta_ms,
                    "title": e.title,
                    "artist": e.artist,
                    "album": e.album,
                    "duration_ms": e.duration_ms,
                })
            })
            .collect();
        for batch in rows.chunks(500) {
            if let Err(e) = panggil(
                &client,
                reqwest::Method::POST,
                "cloud_listen_events?on_conflict=user_id,video_id,started_at",
                &token,
                Some(serde_json::Value::Array(batch.to_vec())),
                Some("resolution=ignore-duplicates,return=minimal"),
            )
            .await
            {
                lap.peringatan.push(format!("dengar: {e}"));
                break;
            }
        }
    }

    #[derive(Deserialize)]
    struct CloudListen {
        video_id: String,
        started_at: i64,
        delta_ms: i64,
        title: String,
        artist: String,
        album: Option<String>,
        duration_ms: Option<i64>,
    }
    match panggil_semua::<CloudListen>(
        &client,
        &format!(
            "cloud_listen_events?user_id=eq.{uid}&select=video_id,started_at,delta_ms,title,artist,album,duration_ms&order=started_at.desc"
        ),
        &token,
    )
    .await
    {
        Ok(rows) => {
            let events: Vec<ListenEventSync> = rows
                .into_iter()
                .map(|e| ListenEventSync {
                    video_id: e.video_id,
                    started_at: e.started_at,
                    delta_ms: e.delta_ms,
                    title: e.title,
                    artist: e.artist,
                    album: e.album,
                    duration_ms: e.duration_ms.unwrap_or(0),
                })
                .collect();
            let _ = db::listen::impor_event(db, &events);
        }
        Err(e) => lap.peringatan.push(format!("tarik dengar: {e}")),
    }

    Ok((session, lap))
}

impl Root {
    pub fn mulai_login_google(&mut self, cx: &mut gpui::Context<Self>) {
        if self.auth.session.is_some() {
            self.sinkron_sekarang(cx);
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.auth_rx = Some(rx);
        self.auth.error = None;
        self.auth.notice = Some("Menunggu login di browser…".into());
        self.profile_menu = false;
        if let Err(e) = mulai_login(tx) {
            self.auth.error = Some(e);
            self.auth.notice = None;
        }
        cx.notify();
    }

    pub fn sinkron_sekarang(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(session) = self.auth.session.clone() else {
            self.auth.error = Some("Masuk dengan Google dulu untuk sinkronisasi.".into());
            cx.notify();
            return;
        };
        // Guard tunggal: sync manual dan auto tidak boleh berjalan bersamaan.
        // Kalau ada yang aktif, mutasi ditandai pending dan dijalankan setelahnya.
        if !self.sync_sched.mulai(std::time::Instant::now()) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.auth_rx = Some(rx);
        self.auth.syncing = true;
        self.auth.error = None;
        mulai_sync(self.state.db.clone(), session, tx);
        cx.notify();
    }

    pub fn keluar_akun(&mut self, cx: &mut gpui::Context<Self>) {
        auth_gen_naik();
        keluar();
        let _ = kaset_core::seasonal_event::reset_account_local_state(&self.state.db);
        let _ = kaset_core::db::set_setting(
            &self.state.db,
            kaset_core::seasonal_event::SETTINGS_KEY_LAST_USER_ID,
            "",
        );
        crate::seasonal_ui::invalidasi_cache_seasonal();
        // Batalkan modal/antrean pilih foto profil yang mungkin tersisa dari akun lama.
        if matches!(
            self.overlay,
            Some(crate::overlay::Overlay::ProfilePhotoMenu)
                | Some(crate::overlay::Overlay::CropImage {
                    target: crate::files::CropTarget::Avatar { .. },
                    ..
                })
        ) {
            self.overlay = None;
        }
        if let Ok(mut q) = self.pick_queue.lock() {
            q.retain(|item| {
                !matches!(
                    item,
                    crate::files::PickResult::Avatar(_)
                        | crate::files::PickResult::CropSource {
                            target: crate::files::CropTarget::Avatar { .. },
                            ..
                        }
                )
            });
        }
        self.sync_sched.batal();
        self.auth = AuthState::default();
        self.auth_rx = None;
        self.yt_liked_rx = None;
        self.hapus_riwayat_rx = None;
        self.yt_liked_syncing = false;
        self.yt_liked_status = None;
        self.yt_liked_error = None;
        self.otp = None;
        self.profile_menu = false;
        cx.notify();
    }

    pub fn mulai_sync_youtube_liked(&mut self, cx: &mut gpui::Context<Self>) {
        if self.yt_liked_syncing {
            return;
        }
        self.yt_liked_reauth_attempted = false;
        self.yt_liked_error = None;
        if let Some(tok) = self
            .auth
            .session
            .as_ref()
            .and_then(|s| s.valid_provider_token())
            .map(str::to_string)
        {
            self.jalankan_sync_youtube_liked(tok, cx);
        } else {
            self.mulai_oauth_youtube_liked(cx);
        }
    }

    fn mulai_oauth_youtube_liked(&mut self, cx: &mut gpui::Context<Self>) {
        let (tx, rx) = mpsc::channel();
        self.yt_liked_rx = Some(rx);
        self.yt_liked_syncing = true;
        self.yt_liked_error = None;
        self.yt_liked_status = Some("Menunggu izin Google (YouTube) di browser…".into());
        self.profile_menu = false;
        if let Err(e) = mulai_login_opsi(
            tx,
            Some(kaset_core::import::youtube_liked::YOUTUBE_READONLY_SCOPE.to_string()),
            true,
            true,
        ) {
            self.yt_liked_syncing = false;
            self.yt_liked_status = None;
            self.yt_liked_error = Some(e.clone());
            self.show_toast(
                format!("Otorisasi YouTube gagal: {e}"),
                crate::model::ToastKind::Danger,
            );
        }
        cx.notify();
    }

    fn jalankan_sync_youtube_liked(&mut self, token: String, cx: &mut gpui::Context<Self>) {
        let (tx, rx) = mpsc::channel();
        self.yt_liked_rx = Some(rx);
        self.yt_liked_syncing = true;
        self.yt_liked_error = None;
        self.yt_liked_status = Some("Menarik daftar YouTube Liked…".into());
        mulai_sync_yt_liked_task(Arc::clone(&self.state), token, self.yt_liked_mode, tx);
        cx.notify();
    }

    fn poll_yt_liked(&mut self, cx: &mut gpui::Context<Self>) -> bool {
        let Some(rx) = self.yt_liked_rx.take() else {
            return false;
        };
        let mut berubah = false;
        let mut lagi = true;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                AuthEvent::LoginYoutube { gen, session: s } => {
                    if !auth_gen_aktif(gen) {
                        continue;
                    }
                    berubah = true;
                    let switched = kaset_core::seasonal_event::prepare_account_switch(
                        &self.state.db,
                        &s.user_id,
                    )
                    .unwrap_or(false);
                    if switched {
                        hapus_avatar_lokal();
                    }
                    let tok = s.valid_provider_token().map(str::to_string);
                    self.auth.session = Some(*s);
                    crate::seasonal_ui::sinkron_hadiah_dev(self);
                    crate::seasonal_ui::invalidasi_cache_seasonal();
                    self.auth.error = None;
                    self.otp = None;
                    self.profile_menu = false;
                    if let Some(tok) = tok {
                        self.jalankan_sync_youtube_liked(tok, cx);
                        return true;
                    } else {
                        self.yt_liked_syncing = false;
                        self.yt_liked_status = None;
                        let msg = "Google tidak mengembalikan provider_token YouTube. Centang akses YouTube saat login.".to_string();
                        self.yt_liked_error = Some(msg.clone());
                        self.show_toast(msg, crate::model::ToastKind::Danger);
                        lagi = false;
                    }
                }
                AuthEvent::YoutubeLikedSynced { gen, report } => {
                    if !auth_gen_aktif(gen) {
                        continue;
                    }
                    berubah = true;
                    self.yt_liked_syncing = false;
                    self.yt_liked_error = None;
                    let ringkasan = format!(
                        "+{} lagu baru ditambahkan ({} sudah ada, {} dilewati · filter {})",
                        report.added,
                        report.already_present,
                        report.skipped_filtered,
                        self.yt_liked_mode.label()
                    );
                    self.yt_liked_status = Some(ringkasan.clone());
                    let load = crate::model::muat_playlist(&self.state);
                    self.load.playlists = load.playlists;
                    self.saved_dirty = true;
                    self.refresh_saved_ids();
                    self.settings_diag = Some(crate::settings_view::hitung_diag_pub(self));
                    self.form_mode = crate::model::SidebarForm::None;
                    self.form_input.clear();
                    self.set_view(crate::model::ActiveView::Playlist(report.playlist_id), cx);
                    self.show_toast(
                        format!("YouTube Liked: {ringkasan}"),
                        crate::model::ToastKind::Ok,
                    );
                    if self.auth.session.is_some() {
                        self.sinkron_sekarang(cx);
                    }
                    lagi = false;
                }
                AuthEvent::YoutubeLikedNeedsReauth { gen, msg } => {
                    if !auth_gen_aktif(gen) {
                        continue;
                    }
                    berubah = true;
                    if !self.yt_liked_reauth_attempted {
                        self.yt_liked_reauth_attempted = true;
                        self.mulai_oauth_youtube_liked(cx);
                        return true;
                    } else {
                        self.yt_liked_syncing = false;
                        self.yt_liked_status = None;
                        let pesan = format!("Izin YouTube diperlukan: {msg}");
                        self.yt_liked_error = Some(pesan.clone());
                        self.show_toast(pesan, crate::model::ToastKind::Danger);
                        lagi = false;
                    }
                }
                AuthEvent::YoutubeLikedGagal { gen, msg: e } => {
                    if !auth_gen_aktif(gen) {
                        continue;
                    }
                    berubah = true;
                    self.yt_liked_syncing = false;
                    self.yt_liked_status = None;
                    self.yt_liked_error = Some(e.clone());
                    self.show_toast(
                        format!("Sync YouTube Liked gagal: {e}"),
                        crate::model::ToastKind::Danger,
                    );
                    lagi = false;
                }
                _ => {}
            }
        }
        if lagi && self.yt_liked_rx.is_none() {
            self.yt_liked_rx = Some(rx);
        }
        berubah
    }

    /// Dipanggil timer 250 ms; tidak menambah timer baru.
    pub fn poll_auth(&mut self, cx: &mut gpui::Context<Self>) -> bool {
        let yt_berubah = self.poll_yt_liked(cx);
        let ada_berubah = self.poll_hapus_riwayat_cloud(cx);
        if !self.auth_boot {
            self.auth_boot = true;
            if self.auth.session.is_some() {
                self.sinkron_sekarang(cx);
                return true;
            }
        }
        let Some(rx) = self.auth_rx.take() else {
            return yt_berubah || ada_berubah;
        };
        let mut berubah = false;
        let mut lagi = true;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                AuthEvent::Login { gen, session: s } => {
                    if !auth_gen_aktif(gen) {
                        continue;
                    }
                    berubah = true;
                    let switched = kaset_core::seasonal_event::prepare_account_switch(
                        &self.state.db,
                        &s.user_id,
                    )
                    .unwrap_or(false);
                    if switched {
                        hapus_avatar_lokal();
                    }
                    self.auth.session = Some(*s);
                    crate::seasonal_ui::sinkron_hadiah_dev(self);
                    crate::seasonal_ui::invalidasi_cache_seasonal();
                    self.auth.notice = Some("Login berhasil. Menyinkronkan…".into());
                    self.auth.error = None;
                    self.otp = None;
                    self.profile_menu = false;
                    self.sinkron_sekarang(cx);
                    lagi = false;
                }
                AuthEvent::OtpTerkirim { gen } => {
                    if !auth_gen_aktif(gen) {
                        continue;
                    }
                    berubah = true;
                    if let Some(st) = self.otp.as_mut() {
                        st.busy = false;
                        st.tahap = crate::otp_dialog::Tahap::Kode;
                        st.error = None;
                        st.notice = Some("Kode 6 digit dikirim ke email.".into());
                        st.kirim_pada = Some(std::time::Instant::now());
                    }
                }
                AuthEvent::OtpGagal { gen, msg: e } => {
                    if !auth_gen_aktif(gen) {
                        continue;
                    }
                    berubah = true;
                    if let Some(st) = self.otp.as_mut() {
                        st.busy = false;
                        st.notice = None;
                        st.error = Some(e);
                    } else {
                        self.auth.error = Some(e);
                    }
                    lagi = false;
                }
                AuthEvent::Synced {
                    gen,
                    mut session,
                    laporan,
                } => {
                    if !terima_synced_event(
                        self.auth.session.as_ref(),
                        gen,
                        auth_gen_sekarang(),
                        &session,
                    ) {
                        tracing::warn!(
                            event_gen = gen,
                            incoming_uid = %session.user_id,
                            "mengabaikan hasil sync stale dari sesi akun sebelumnya"
                        );
                        continue;
                    }
                    berubah = true;
                    if let Some(lama) = self.auth.session.as_ref() {
                        session.merge_provider_token_from(lama);
                    }
                    self.auth.session = Some(*session);
                    self.auth.syncing = false;
                    self.sync_sched.selesai(std::time::Instant::now());
                    self.auth.last_sync = Some(chrono::Local::now().format("%H:%M").to_string());
                    self.auth.notice = Some(format!("Tersinkron: {}", laporan.ringkas()));
                    self.auth.error = laporan.peringatan.first().cloned();
                    let load = crate::model::muat_playlist(&self.state);
                    self.load.playlists = load.playlists;
                    self.saved_dirty = true;
                    self.refresh_saved_ids();
                    // Perubahan yang ditarik dari cloud harus terlihat tanpa
                    // perlu pindah layar.
                    if self.view.is_playlist() || self.view.is_favorites() || self.view.is_history()
                    {
                        self.load_collection(cx);
                    }
                    lagi = false;
                }
                AuthEvent::Gagal { gen, msg: e } => {
                    if !auth_gen_aktif(gen) {
                        continue;
                    }
                    berubah = true;
                    self.auth.syncing = false;
                    self.sync_sched.selesai(std::time::Instant::now());
                    self.auth.error = Some(e);
                    lagi = false;
                }
                _ => {}
            }
        }
        if lagi {
            self.auth_rx = Some(rx);
        }
        yt_berubah || ada_berubah || berubah
    }

    /// Cek hasil hapus riwayat cloud tanpa menahan timer.
    fn poll_hapus_riwayat_cloud(&mut self, cx: &mut gpui::Context<Self>) -> bool {
        let Some(rx) = self.hapus_riwayat_rx.take() else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(())) => false,
            Ok(Err(e)) => {
                self.show_toast(
                    format!("Riwayat cloud gagal dihapus: {e}"),
                    crate::model::ToastKind::Danger,
                );
                cx.notify();
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                self.hapus_riwayat_rx = Some(rx);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_menghasilkan_verifier_dan_challenge_base64url() {
        let (verifier, challenge) = pkce().unwrap();
        assert_eq!(verifier.len(), 43);
        assert_eq!(challenge.len(), 43);
        assert_ne!(verifier, challenge);
        assert!(!verifier.contains('='));
    }

    #[test]
    fn timestamp_iso_bolak_balik_stabil() {
        let ms = 1_764_000_000_123i64;
        assert_eq!(iso_ke_ms(&ms_ke_iso(ms)), ms);
        assert_eq!(iso_ke_ms("bukan-tanggal"), 0);
    }

    #[test]
    fn kode_di_callback_tidak_langsung_diterima() {
        // Siapa pun di mesin ini bisa membuka `/callback?code=...`; kode dari
        // permintaan itu tidak boleh langsung dipakai.
        assert_eq!(
            periksa_permintaan("/callback?code=dipasang-asing", "nn"),
            PermintaanCallback::Halaman
        );
        assert_eq!(
            periksa_permintaan("/callback?error=access_denied", "nn"),
            PermintaanCallback::Halaman
        );
    }

    #[test]
    fn kode_diterima_hanya_dengan_nonce_benar() {
        assert_eq!(
            periksa_permintaan("/_terima?n=nn&code=abc", "nn"),
            PermintaanCallback::Terima("abc".into())
        );
        assert_eq!(
            periksa_permintaan("/_terima?n=salah&code=abc", "nn"),
            PermintaanCallback::Tolak
        );
        assert_eq!(
            periksa_permintaan("/_terima?n=nn", "nn"),
            PermintaanCallback::Tolak
        );
        assert_eq!(
            periksa_permintaan("/_terima?n=nn&code=", "nn"),
            PermintaanCallback::Tolak
        );
        assert_eq!(
            periksa_permintaan("/_terima?n=nn&pesan=akses%20ditolak", "nn"),
            PermintaanCallback::Gagal("akses ditolak".into())
        );
        assert_eq!(periksa_permintaan("/lain", "nn"), PermintaanCallback::Tolak);
    }

    #[test]
    fn halaman_jembatan_membawa_nonce_dan_tidak_bisa_diiframe() {
        let html = halaman_jembatan("nonce-uji");
        assert!(html.contains("/_terima?n=nonce-uji"));
        // Teks galat dibaca browser lewat `location.search`, bukan oleh server.
        assert!(html.contains("error_description"));

        let resp = balasan("200 OK", "text/html; charset=utf-8", &html);
        assert!(resp.starts_with("HTTP/1.1 200 OK"));
        assert!(resp.contains("X-Frame-Options: DENY"));
        assert!(resp.contains("frame-ancestors 'none'"));
        assert!(resp.contains(&format!("Content-Length: {}", html.len())));
    }

    #[test]
    fn nonce_acak_berbeda_tiap_sesi() {
        let a = nonce_acak().unwrap();
        let b = nonce_acak().unwrap();
        assert_eq!(a.len(), 22, "16 byte base64url tanpa padding");
        assert_ne!(a, b);
    }

    #[cfg(unix)]
    #[test]
    fn auth_json_hanya_bisa_dibaca_pemilik() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let p = dir.path().join("auth.json");
        tulis_privat(&p, b"{\"access_token\":\"a\"}").expect("tulis");
        let mode = |path: &std::path::Path| {
            std::fs::metadata(path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode(&p), 0o600);

        // Menulis ulang berkas lama yang longgar harus mengetatkan mode.
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        tulis_privat(&p, b"{\"access_token\":\"b\"}").expect("tulis ulang");
        assert_eq!(mode(&p), 0o600);
    }

    #[test]
    fn parse_session_mengambil_profil_google() {
        let json = r#"{
            "access_token":"a","refresh_token":"r","expires_in":3600,
            "user":{"id":"u","email":"x@y.z","user_metadata":{
                "full_name":"Chelo","avatar_url":"https://contoh/a.jpg"
            }}
        }"#;
        let s = parse_session(json).unwrap();
        assert_eq!(s.user_id, "u");
        assert_eq!(s.email.as_deref(), Some("x@y.z"));
        assert_eq!(s.name, "Chelo");
        assert!(s.expires_at > 0);
    }

    fn db_uji() -> Db {
        Db::open_in_memory().expect("db memori")
    }

    #[test]
    fn tombstone_playlist_lokal_tidak_dihidupkan_cloud_lama() {
        let db = db_uji();
        db::playlist::create_with_uuid(&db, "Lokal", "uuid-pl", None).unwrap();
        db::playlist::soft_delete_by_uuid(&db, "uuid-pl").unwrap();

        let cloud = CloudPlaylist {
            cover_url: None,
            client_uuid: "uuid-pl".into(),
            name: "Cloud lama".into(),
            description: None,
            cover_mode: Some("auto".into()),
            updated_at: ms_ke_iso(1_000),
            deleted_at: None,
        };
        assert_eq!(terapkan_playlist_cloud(&db, &[cloud]), 0);

        let del: Option<i64> = raw(&db, |c| {
            c.query_row(
                "SELECT deleted_at FROM playlists WHERE uuid = ?1",
                ["uuid-pl"],
                |r| r.get(0),
            )
        })
        .unwrap();
        assert!(del.is_some(), "tombstone lokal harus tetap terhapus");

        let push = susun_push_playlist(&db, "uid", 0);
        let hidup = push
            .iter()
            .filter(|v| v["client_uuid"] == "uuid-pl" && v["deleted_at"].is_null())
            .count();
        assert_eq!(hidup, 0, "tidak boleh ada baris hidup untuk tombstones");
        assert_eq!(push.len(), 1);
        assert!(!push[0]["deleted_at"].is_null());
    }

    #[test]
    fn tombstone_favorit_lokal_tidak_dihidupkan_cloud_lama() {
        let db = db_uji();
        db::sync::apply_favorite(&db, "vid-fav", "A", "B", None, Some(1_000), 500).unwrap();
        db::library::remove_favorite(&db, "vid-fav").unwrap();

        let cloud = CloudFavorite {
            video_id: "vid-fav".into(),
            title: "A".into(),
            artist: "B".into(),
            album: None,
            duration_ms: Some(1_000),
            updated_at: ms_ke_iso(400),
            deleted_at: None,
        };
        assert_eq!(terapkan_favorit_cloud(&db, &[cloud]), 0);
        assert!(!db::library::is_favorite(&db, "vid-fav").unwrap());

        let push = susun_push_favorit(&db, "uid", 0);
        let hidup = push
            .iter()
            .filter(|v| v["video_id"] == "vid-fav" && v["deleted_at"].is_null())
            .count();
        assert_eq!(hidup, 0);
        assert_eq!(push.len(), 1);
        assert!(!push[0]["deleted_at"].is_null());
    }

    #[test]
    fn push_playlist_memakai_baris_setelah_merge_bukan_snapshot_lama() {
        let db = db_uji();
        db::playlist::create_with_uuid(&db, "Lokal Lama", "uuid-d4", None).unwrap();
        raw(&db, |c| {
            c.execute(
                "UPDATE playlists SET updated_at = ?1 WHERE uuid = ?2",
                (1_000, "uuid-d4"),
            )
            .map(|_| ())
        })
        .unwrap();

        let cloud = CloudPlaylist {
            cover_url: None,
            client_uuid: "uuid-d4".into(),
            name: "Cloud Baru".into(),
            description: None,
            cover_mode: Some("auto".into()),
            updated_at: ms_ke_iso(2_000),
            deleted_at: None,
        };
        assert_eq!(terapkan_playlist_cloud(&db, &[cloud]), 1);

        // Push susun dari DB setelah merge: nilai dan timestamp harus milik
        // baris cloud, bukan snapshot sebelum merge.
        let push = susun_push_playlist(&db, "uid", 0);
        let baris = push
            .iter()
            .find(|v| v["client_uuid"] == "uuid-d4")
            .expect("baris playlist ikut di-push");
        assert_eq!(baris["name"], "Cloud Baru");
        assert_eq!(baris["updated_at"], ms_ke_iso(2_000));
        assert!(baris["deleted_at"].is_null());
    }

    fn prefs(theme: &str, accent: &str) -> PreferensiLokal {
        PreferensiLokal {
            theme: Some(theme.into()),
            accent: Some(accent.into()),
            lang: Some("id".into()),
            quality: Some("auto".into()),
        }
    }

    #[test]
    fn preferensi_tidak_berubah_tidak_di_push() {
        let lokal = prefs("dark", "1");
        let snapshot = snapshot_preferensi(&lokal);
        assert_eq!(
            putuskan_preferensi(&lokal, Some(&snapshot), 1_000, None, 2_000),
            KeputusanPreferensi::Diam
        );
        // Cloud lama juga tidak boleh menimpa.
        assert_eq!(
            putuskan_preferensi(&lokal, Some(&snapshot), 1_000, Some((&lokal, 900)), 2_000),
            KeputusanPreferensi::Diam
        );
    }

    #[test]
    fn preferensi_cloud_lebih_baru_menang() {
        let lokal = prefs("dark", "1");
        let cloud = prefs("light", "0");
        let snapshot = snapshot_preferensi(&lokal);
        assert_eq!(
            putuskan_preferensi(&lokal, Some(&snapshot), 1_000, Some((&cloud, 5_000)), 2_000),
            KeputusanPreferensi::Terapkan(cloud)
        );
    }

    #[test]
    fn preferensi_dua_sisi_berubah_updated_at_terbesar_menang() {
        let lokal = prefs("light", "1");
        let cloud = prefs("dark", "0");
        let snapshot = snapshot_preferensi(&prefs("dark", "1"));
        assert!(prefs_berubah(&lokal, Some(&snapshot)));

        // Lokal berubah pada detik 5_000, cloud 4_000: lokal menang dan
        // timestamp push memakai waktu perubahan, bukan waktu cloud.
        assert_eq!(
            putuskan_preferensi(&lokal, Some(&snapshot), 1_000, Some((&cloud, 4_000)), 5_000),
            KeputusanPreferensi::Push(5_000)
        );
        // Cloud lebih baru dari perubahan lokal: cloud menang.
        assert_eq!(
            putuskan_preferensi(&lokal, Some(&snapshot), 1_000, Some((&cloud, 6_000)), 5_000),
            KeputusanPreferensi::Terapkan(cloud)
        );
    }

    #[test]
    fn profil_hanya_di_push_saat_berubah() {
        assert!(!profil_perlu_push(
            Some("Chelo"),
            "Chelo",
            Some("https://a/x.jpg"),
            Some("https://a/x.jpg")
        ));
        assert!(!profil_perlu_push(
            Some("Chelo"),
            "Chelo",
            Some("https://a/x.jpg"),
            None
        ));
        assert!(profil_perlu_push(Some("Chelo"), "Chelo Baru", None, None));
        assert!(profil_perlu_push(
            Some("Chelo"),
            "Chelo",
            Some("https://a/x.jpg"),
            Some("https://a/y.jpg")
        ));
    }

    #[test]
    fn avatar_wajib_https_tanpa_kredensial() {
        assert!(avatar_url_sah("https://lh3.googleusercontent.com/a.jpg"));
        assert!(!avatar_url_sah("http://lh3.googleusercontent.com/a.jpg"));
        assert!(!avatar_url_sah("file:///C:/Windows/win.ini"));
        assert!(!avatar_url_sah("https://user:pass@contoh.id/a.jpg"));
        assert!(!avatar_url_sah("bukan url"));
    }

    #[test]
    fn avatar_hanya_tipe_gambar() {
        assert!(avatar_tipe_sah(Some("image/png")));
        assert!(avatar_tipe_sah(Some("IMAGE/JPEG; charset=binary")));
        assert!(!avatar_tipe_sah(Some("text/html")));
        assert!(!avatar_tipe_sah(None));
    }

    /// Server loopback yang membalas satu kali dengan tipe + isi tertentu.
    async fn layani_avatar(tipe: &'static str, isi: Vec<u8>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let alamat = listener.local_addr().expect("alamat");
        tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            // Request harus dibaca dulu: menutup socket dengan data masuk yang
            // belum dibaca membuat Windows mengirim RST.
            let mut buf = Vec::new();
            let mut chunk = [0u8; 1024];
            loop {
                match stream.read(&mut chunk).await {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let kepala = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {tipe}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                isi.len()
            );
            let _ = stream.write_all(kepala.as_bytes()).await;
            let _ = stream.write_all(&isi).await;
            let _ = stream.shutdown().await;
        });
        format!("http://{alamat}")
    }

    fn klien_uji() -> reqwest::Client {
        kaset_core::http_client::new_client_with_timeout(Duration::from_secs(5)).expect("klien")
    }

    #[tokio::test]
    async fn avatar_gambar_kecil_diterima() {
        let isi = vec![0x89, 0x50, 0x4E, 0x47];
        let url = layani_avatar("image/png", isi.clone()).await;
        assert_eq!(
            ambil_avatar_dari(&klien_uji(), &url).await.expect("avatar"),
            isi
        );
    }

    #[tokio::test]
    async fn avatar_bukan_gambar_ditolak() {
        let url = layani_avatar("text/html", b"<html></html>".to_vec()).await;
        let err = ambil_avatar_dari(&klien_uji(), &url)
            .await
            .expect_err("html harus ditolak");
        assert!(err.contains("bukan gambar"), "{err}");
    }

    #[tokio::test]
    async fn avatar_kebesaran_ditolak() {
        let url = layani_avatar("image/png", vec![0u8; MAKS_AVATAR + 1]).await;
        let err = ambil_avatar_dari(&klien_uji(), &url)
            .await
            .expect_err("2 MB + 1 harus ditolak");
        assert!(err.contains("terlalu besar"), "{err}");
    }

    fn sesi_uji(uid: &str, email: &str, nama: &str) -> Session {
        Session {
            access_token: format!("tok-{uid}"),
            refresh_token: format!("ref-{uid}"),
            expires_at: sekarang_ms() / 1000 + 3600,
            user_id: uid.to_string(),
            email: Some(email.to_string()),
            name: nama.to_string(),
            avatar_url: Some(format!("https://example.com/{uid}.jpg")),
            provider_token: None,
            provider_token_expires_at: None,
        }
    }

    #[test]
    fn regresi_ganti_akun_dan_upload_avatar_identik_tidak_kembali_ke_akun_lama() {
        let db = Db::open_in_memory().expect("db");

        // 1. Login Akun A & unggah avatar X
        let gen_a = auth_gen_naik();
        let sesi_a = sesi_uji("uid-akun-a", "a@example.com", "Akun A");
        let _ = kaset_core::seasonal_event::prepare_account_switch(&db, &sesi_a.user_id);
        let _ = db::set_setting(&db, "profil_nama", "Akun A Custom");
        let _ = db::set_setting(&db, "profil_nama_terkirim", "Akun A Custom");
        let _ = db::set_setting(
            &db,
            "profil_avatar_cached_url",
            "https://cdn.example/user-media/uid-akun-a/avatar.jpg",
        );
        let _ = db::set_setting(
            &db,
            "profil_avatar_terkirim",
            "https://cdn.example/user-media/uid-akun-a/avatar.jpg",
        );
        let _ = db::set_setting(&db, "profil_avatar_pending_upload", "1");

        // 2. Logout Akun A → naikkan generasi & bersihkan seluruh state akun lokal
        let _gen_logout = auth_gen_naik();
        kaset_core::seasonal_event::reset_account_local_state(&db).expect("reset");
        let _ = db::set_setting(
            &db,
            kaset_core::seasonal_event::SETTINGS_KEY_LAST_USER_ID,
            "",
        );
        assert_eq!(
            db::get_setting(&db, "profil_avatar_cached_url").unwrap(),
            None
        );
        assert_eq!(
            db::get_setting(&db, "profil_avatar_terkirim").unwrap(),
            None
        );
        assert_eq!(db::get_setting(&db, "profil_nama_terkirim").unwrap(), None);
        assert_eq!(
            db::get_setting(&db, "profil_avatar_pending_upload").unwrap(),
            None
        );

        // 3. Login Akun B & unggah avatar X yang identik
        let gen_b = auth_gen_naik();
        let sesi_b = sesi_uji("uid-akun-b", "b@example.com", "Akun B");
        let _ = kaset_core::seasonal_event::prepare_account_switch(&db, &sesi_b.user_id);
        let _ = db::set_setting(&db, "profil_avatar_pending_upload", "1");

        // 4. Event Synced stale milik Akun A tiba terlambat (baik dari gen_a maupun salah uid):
        //    WAJIB ditolak sehingga sesi aktif tetap 100% Akun B.
        assert!(!terima_synced_event(Some(&sesi_b), gen_a, gen_b, &sesi_a));
        assert!(!terima_synced_event(Some(&sesi_b), gen_b, gen_b, &sesi_a));
        assert!(!terima_synced_event(None, gen_b, gen_b, &sesi_a));
        // Event Synced sah milik Akun B pada gen_b diterima.
        assert!(terima_synced_event(Some(&sesi_b), gen_b, gen_b, &sesi_b));
        assert_eq!(sesi_b.user_id, "uid-akun-b");
        assert_eq!(sesi_b.email.as_deref(), Some("b@example.com"));
    }
}
