//! Sistem Seasonal Events, Daily Quest, Collectible Bertahun, dan Profile Border.
//!
//! Seluruh jadwal berjalan 100% lokal/offline di `kaset-core` agar event muncul
//! otomatis tanpa update aplikasi, dan tetap mendukung override opsional via
//! `remote_config` Supabase (misalnya koreksi ±1 hari hasil sidang isbat).

use std::collections::{BTreeSet, HashMap};
#[cfg(not(test))]
use std::sync::{Mutex, OnceLock};
#[cfg(not(test))]
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::db::stats::{hari_lokal_ms, sipil_dari_hari};
use crate::db::{get_setting, set_setting, Db};
use crate::error::{AppError, AppResult};

// ── Kunci Settings SQLite ────────────────────────────────────────────────────

pub const SETTINGS_KEY_SEASONAL_ENABLED: &str = "seasonal.enabled";
pub const SETTINGS_KEY_SEASONAL_THEME_OVERRIDE: &str = "seasonal.theme_override";
pub const SETTINGS_KEY_SEASONAL_ID_EVENTS: &str = "seasonal.include_id_events";
pub const SETTINGS_KEY_SEASONAL_REMOTE: &str = "remote_config.seasonal_events";

pub const SETTINGS_KEY_EQUIPPED_BORDER: &str = "profile.equipped_border";
pub const SETTINGS_KEY_UNLOCKED_BORDERS: &str = "profile.unlocked_borders";
pub const SETTINGS_KEY_UNLOCKED_COLLECTIBLES: &str = "profile.unlocked_collectibles";
pub const SETTINGS_KEY_FEATURED_COLLECTIBLES: &str = "profile.featured_collectibles";

/// Kunci Trusted Clock anti-time-travel (high-water mark & sinkronisasi server).
pub const SETTINGS_KEY_CLOCK_HIGH_WATER: &str = "seasonal.clock_high_water_ms";
pub const SETTINGS_KEY_CLOCK_SERVER_SYNC: &str = "seasonal.clock_server_sync_ms";
/// Kunci identifikasi akun terakhir agar pergantian akun membersihkan state lokal.
pub const SETTINGS_KEY_LAST_USER_ID: &str = "auth.last_user_id";

/// Toleransi selisih jam OS vs waktu terpercaya (10 menit).
const CLOCK_DRIFT_TOLERANCE_MS: i64 = 10 * 60_000;
/// Toleransi mundur minor (mis. NTP jitter 5 menit).
const CLOCK_BACKWARD_TOLERANCE_MS: i64 = 5 * 60_000;
/// Batas lompatan maju tanpa konfirmasi server (18 jam) — mencegah exploit maju +1 hari / +30 hari offline.
const CLOCK_FORWARD_UNVERIFIED_MAX_MS: i64 = 18 * 3_600_000;

/// Jangkar waktu server berbasis jam monotonik proses (kebal ubah tanggal OS).
#[cfg(not(test))]
static SERVER_CLOCK_ANCHOR: OnceLock<Mutex<Option<(Instant, i64)>>> = OnceLock::new();

/// Target poin untuk membuka Collectible bertahun (mis. `Winter 2026`).
pub const MILESTONE_COLLECTIBLE_POINTS: u32 = 40;
/// Target poin untuk membuka Profile Border eksklusif event.
pub const MILESTONE_BORDER_POINTS: u32 = 100;
/// Batas maksimum badge collectible yang dipajang di profil.
pub const MAX_FEATURED_COLLECTIBLES: usize = 3;

/// Border & plate eksklusif Creator / Dev Kaset.
///
/// Akun Dev dikenali lewat **hash SHA-256 bergaram** dari email (huruf kecil), bukan
/// email mentah: repo ini publik, jadi alamat email tidak boleh tertulis di kode.
/// Hash hanyalah pengaman sementara (email bisa ditebak lalu dicocokkan); untuk
/// penguncian yang benar gunakan daftar di server (`remote_config`).
pub const BORDER_DEV_VOYAGER: &str = "border_dev_voyager";
pub const COLLECTIBLE_DEV_PLATE: &str = "collectible_dev_plate";
pub const BORDER_DEV_KAORI: &str = "border_dev_kaori";
pub const COLLECTIBLE_DEV_KAORI: &str = "collectible_dev_kaori";

const DEV_EMAIL_SALT: &str = "kaset-dev-v1:";
const DEV_FOUNDER_HASH: &str = "67f406f7dfc957f1213abe0f5b1c5c429b535f97df3a7edf20f93c80e035888f";
const DEV_SECOND_HASH: &str = "abf65a14fdb32596430438807f94d6f84deda6c8adc5f6a0cda49ac9b7714537";

/// SHA-256 hex dari `kaset-dev-v1:` + email (dipangkas & huruf kecil).
fn hash_email_dev(email: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(DEV_EMAIL_SALT.as_bytes());
    h.update(email.trim().to_lowercase().as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// (border, collectible) Dev untuk email ini, atau `None` bila bukan akun Dev.
fn hadiah_dev_untuk(email: &str) -> Option<(&'static str, &'static str)> {
    let hash = hash_email_dev(email);
    if hash == DEV_FOUNDER_HASH {
        Some((BORDER_DEV_VOYAGER, COLLECTIBLE_DEV_PLATE))
    } else if hash == DEV_SECOND_HASH {
        Some((BORDER_DEV_KAORI, COLLECTIBLE_DEV_KAORI))
    } else {
        None
    }
}

const QUEST_LISTEN_15M_ID: &str = "listen_15m";
const QUEST_PLAY_3_TRACKS_ID: &str = "play_3_tracks";
const QUEST_INTERACT_1_ID: &str = "interact_1";

const QUEST_LISTEN_15M_TARGET_MS: i64 = 15 * 60 * 1000;
const QUEST_PLAY_3_TRACKS_TARGET: i64 = 3;
const QUEST_INTERACT_1_TARGET: i64 = 1;

const QUEST_LISTEN_15M_POINTS: u32 = 15;
const QUEST_PLAY_3_TRACKS_POINTS: u32 = 10;
const QUEST_INTERACT_1_POINTS: u32 = 10;

// ── Tipe Domain ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SeasonalEventKind {
    Winter,
    Spring,
    Summer,
    Fall,
    Ramadhan,
    Lebaran,
}

impl SeasonalEventKind {
    pub fn slug(self) -> &'static str {
        match self {
            Self::Winter => "winter",
            Self::Spring => "spring",
            Self::Summer => "summer",
            Self::Fall => "fall",
            Self::Ramadhan => "ramadhan",
            Self::Lebaran => "lebaran",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Winter => "Winter",
            Self::Spring => "Spring",
            Self::Summer => "Summer",
            Self::Fall => "Fall",
            Self::Ramadhan => "Ramadhan",
            Self::Lebaran => "Lebaran",
        }
    }

    pub fn is_regional_id(self) -> bool {
        matches!(self, Self::Ramadhan | Self::Lebaran)
    }

    /// Palet aksen heksadesimal default untuk tema event (vibe Tactical/Industrial).
    pub fn accent_hex(self) -> &'static str {
        match self {
            Self::Winter => "#7DD3FC",
            Self::Spring => "#86EFAC",
            Self::Summer => "#F59E0B",
            Self::Fall => "#EA580C",
            Self::Ramadhan => "#10B981",
            Self::Lebaran => "#EAB308",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RegionalEventMode {
    Auto,
    Always,
    Off,
}

impl RegionalEventMode {
    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "always" => Self::Always,
            "off" => Self::Off,
            _ => Self::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Always => "always",
            Self::Off => "off",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonalSettings {
    pub enabled: bool,
    pub theme_override: bool,
    pub include_id_events: RegionalEventMode,
}

impl Default for SeasonalSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            theme_override: true,
            include_id_events: RegionalEventMode::Auto,
        }
    }
}

/// Override opsional dari `remote_config` Supabase (key: `seasonal_events`)
/// agar tanggal Ramadhan/Lebaran bisa digeser ±1 hari tanpa update binary.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonalRemoteOverride {
    #[serde(default)]
    pub disabled_events: Vec<String>,
    /// Override rentang tanggal per `event_key` (mis. `"ramadhan_2026"` -> `("2026-02-18", "2026-03-19")`).
    #[serde(default)]
    pub date_overrides: HashMap<String, (String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyQuestStatus {
    pub id: String,
    pub title: String,
    pub current: i64,
    pub target: i64,
    pub points: u32,
    pub completed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveSeasonalEvent {
    /// Kunci unik event bertahun, mis. `"winter_2026"`, `"ramadhan_2026"`.
    pub event_key: String,
    pub kind: SeasonalEventKind,
    pub year: i32,
    pub title: String,
    pub accent_hex: String,
    pub start_date: String,
    pub end_date: String,
    pub points: u32,
    pub collectible_id: String,
    pub collectible_unlocked: bool,
    pub border_id: String,
    pub border_unlocked: bool,
    pub daily_quests: Vec<DailyQuestStatus>,
    /// `true` jika jam perangkat terdeteksi melompat/belum terverifikasi server sehingga klaim quest dibekukan.
    #[serde(default)]
    pub clock_unverified: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileRewards {
    pub equipped_border: Option<String>,
    pub unlocked_borders: Vec<String>,
    pub unlocked_collectibles: Vec<String>,
    pub featured_collectibles: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonalEvaluationResult {
    pub active_events: Vec<ActiveSeasonalEvent>,
    pub newly_unlocked_collectibles: Vec<String>,
    pub newly_unlocked_borders: Vec<String>,
    /// `true` jika klaim quest & hadiah dibekukan karena anomali jam perangkat.
    #[serde(default)]
    pub clock_unverified: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct StoredEventProgress {
    #[serde(default)]
    points: u32,
    /// Peta `"YYYY-MM-DD"` -> daftar quest ID yang sudah diklaim poinnya hari itu.
    #[serde(default)]
    claimed_quests: HashMap<String, Vec<String>>,
}

// ── Tabel Tanggal Hijriah (Ramadhan & Lebaran 2025–2035, masing-masing 14 hari) ──
// Format: (tahun_masehi, mulai_ramadhan, akhir_ramadhan, mulai_lebaran, akhir_lebaran)
// Ramadhan = 14 hari menuju akhir bulan; Lebaran = 14 hari mulai 1 Syawal (tanpa tumpang tindih).
// Tanggal estimasi astronomis (hisab); dapat dioverride ±1 hari lewat `SeasonalRemoteOverride`.
const HIJRI_EVENTS: &[(i32, &str, &str, &str, &str)] = &[
    (2025, "2025-03-17", "2025-03-30", "2025-03-31", "2025-04-13"),
    (2026, "2026-03-06", "2026-03-19", "2026-03-20", "2026-04-02"),
    (2027, "2027-02-24", "2027-03-09", "2027-03-10", "2027-03-23"),
    (2028, "2028-02-13", "2028-02-26", "2028-02-27", "2028-03-11"),
    (2029, "2029-02-01", "2029-02-14", "2029-02-15", "2029-02-28"),
    (2030, "2030-01-21", "2030-02-03", "2030-02-04", "2030-02-17"),
    (2031, "2031-01-11", "2031-01-24", "2031-01-25", "2031-02-07"),
    (2032, "2031-12-31", "2032-01-13", "2032-01-14", "2032-01-27"),
    (2033, "2032-12-19", "2033-01-01", "2033-01-02", "2033-01-15"),
    (2034, "2033-12-09", "2033-12-22", "2033-12-23", "2034-01-05"),
    (2035, "2034-11-28", "2034-12-11", "2034-12-12", "2034-12-25"),
];

// ── Helper Tanggal & Wilayah ─────────────────────────────────────────────────

fn format_ymd(y: i32, m: u32, d: u32) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

/// Deteksi apakah perangkat berada dalam konteks Indonesia (locale `id*` atau zona waktu WIB/WITA/WIT).
pub fn is_indonesia_context(lang: &str, tz_offset_min: i32) -> bool {
    let lower = lang.trim().to_ascii_lowercase();
    lower.starts_with("id")
        || lower.ends_with("-id")
        || lower.ends_with("_id")
        || matches!(tz_offset_min, 420 | 480 | 540)
}

fn should_include_id_events(mode: RegionalEventMode, lang: &str, tz_offset_min: i32) -> bool {
    match mode {
        RegionalEventMode::Auto => is_indonesia_context(lang, tz_offset_min),
        RegionalEventMode::Always => true,
        RegionalEventMode::Off => false,
    }
}

/// Daftar 4 jendela event musiman global berdurasi 14 hari (2 minggu) pada tahun `y`:
/// - Winter: `18 Des – 31 Des`
/// - Spring: `20 Mar – 2 Apr`
/// - Summer: `21 Jun – 4 Jul`
/// - Fall:   `18 Okt – 31 Okt`
fn global_season_windows(y: i32) -> [(SeasonalEventKind, i32, String, String); 4] {
    [
        (
            SeasonalEventKind::Winter,
            y,
            format_ymd(y, 12, 18),
            format_ymd(y, 12, 31),
        ),
        (
            SeasonalEventKind::Spring,
            y,
            format_ymd(y, 3, 20),
            format_ymd(y, 4, 2),
        ),
        (
            SeasonalEventKind::Summer,
            y,
            format_ymd(y, 6, 21),
            format_ymd(y, 7, 4),
        ),
        (
            SeasonalEventKind::Fall,
            y,
            format_ymd(y, 10, 18),
            format_ymd(y, 10, 31),
        ),
    ]
}

#[derive(Debug, Clone)]
struct ResolvedEventWindow {
    event_key: String,
    kind: SeasonalEventKind,
    year: i32,
    start_date: String,
    end_date: String,
}

fn resolve_event_windows(
    today_ymd: &str,
    y: i32,
    _m: u32,
    include_id: bool,
    remote: &SeasonalRemoteOverride,
) -> Vec<ResolvedEventWindow> {
    let mut out = Vec::new();

    // 1. Event regional (Ramadhan / Lebaran) diprioritaskan di urutan depan jika aktif.
    if include_id {
        for &(year, ram_start, ram_end, leb_start, leb_end) in HIJRI_EVENTS {
            let ram_key = format!("ramadhan_{year}");
            if !remote.disabled_events.contains(&ram_key) {
                let (s, e) = remote
                    .date_overrides
                    .get(&ram_key)
                    .map(|(a, b)| (a.as_str(), b.as_str()))
                    .unwrap_or((ram_start, ram_end));
                if today_ymd >= s && today_ymd <= e {
                    out.push(ResolvedEventWindow {
                        event_key: ram_key,
                        kind: SeasonalEventKind::Ramadhan,
                        year,
                        start_date: s.to_string(),
                        end_date: e.to_string(),
                    });
                }
            }

            let leb_key = format!("lebaran_{year}");
            if !remote.disabled_events.contains(&leb_key) {
                let (s, e) = remote
                    .date_overrides
                    .get(&leb_key)
                    .map(|(a, b)| (a.as_str(), b.as_str()))
                    .unwrap_or((leb_start, leb_end));
                if today_ymd >= s && today_ymd <= e {
                    out.push(ResolvedEventWindow {
                        event_key: leb_key,
                        kind: SeasonalEventKind::Lebaran,
                        year,
                        start_date: s.to_string(),
                        end_date: e.to_string(),
                    });
                }
            }
        }
    }

    // 2. Event 4 musim global (jendela 14 hari).
    for (kind, season_year, def_start, def_end) in global_season_windows(y) {
        let season_key = format!("{}_{season_year}", kind.slug());
        if !remote.disabled_events.contains(&season_key) {
            let (s, e) = remote
                .date_overrides
                .get(&season_key)
                .cloned()
                .unwrap_or((def_start, def_end));
            if today_ymd >= s.as_str() && today_ymd <= e.as_str() {
                out.push(ResolvedEventWindow {
                    event_key: season_key,
                    kind,
                    year: season_year,
                    start_date: s,
                    end_date: e,
                });
            }
        }
    }

    out
}

// ── Settings & Profile Rewards Persistence ───────────────────────────────────

pub fn load_seasonal_settings(db: &Db) -> SeasonalSettings {
    let enabled = get_setting(db, SETTINGS_KEY_SEASONAL_ENABLED)
        .ok()
        .flatten()
        .map(|v| v != "false" && v != "0")
        .unwrap_or(true);
    let theme_override = get_setting(db, SETTINGS_KEY_SEASONAL_THEME_OVERRIDE)
        .ok()
        .flatten()
        .map(|v| v != "false" && v != "0")
        .unwrap_or(true);
    let include_id_events = get_setting(db, SETTINGS_KEY_SEASONAL_ID_EVENTS)
        .ok()
        .flatten()
        .map(|v| RegionalEventMode::from_str_lossy(&v))
        .unwrap_or(RegionalEventMode::Auto);

    SeasonalSettings {
        enabled,
        theme_override,
        include_id_events,
    }
}

pub fn save_seasonal_settings(db: &Db, settings: &SeasonalSettings) -> AppResult<()> {
    set_setting(
        db,
        SETTINGS_KEY_SEASONAL_ENABLED,
        if settings.enabled { "true" } else { "false" },
    )?;
    set_setting(
        db,
        SETTINGS_KEY_SEASONAL_THEME_OVERRIDE,
        if settings.theme_override {
            "true"
        } else {
            "false"
        },
    )?;
    set_setting(
        db,
        SETTINGS_KEY_SEASONAL_ID_EVENTS,
        settings.include_id_events.as_str(),
    )?;
    Ok(())
}

pub fn load_remote_override(db: &Db) -> SeasonalRemoteOverride {
    get_setting(db, SETTINGS_KEY_SEASONAL_REMOTE)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<SeasonalRemoteOverride>(&raw).ok())
        .unwrap_or_default()
}

pub fn save_remote_override(db: &Db, ov: &SeasonalRemoteOverride) -> AppResult<()> {
    let json = serde_json::to_string(ov)?;
    set_setting(db, SETTINGS_KEY_SEASONAL_REMOTE, &json)
}

fn load_string_vec(db: &Db, key: &str) -> Vec<String> {
    get_setting(db, key)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
}

fn save_string_vec(db: &Db, key: &str, items: &[String]) -> AppResult<()> {
    let json = serde_json::to_string(items)?;
    set_setting(db, key, &json)
}

pub fn get_profile_rewards(db: &Db) -> ProfileRewards {
    let equipped_border = get_setting(db, SETTINGS_KEY_EQUIPPED_BORDER)
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty());
    let unlocked_borders = load_string_vec(db, SETTINGS_KEY_UNLOCKED_BORDERS);
    let unlocked_collectibles = load_string_vec(db, SETTINGS_KEY_UNLOCKED_COLLECTIBLES);
    let featured_collectibles = load_string_vec(db, SETTINGS_KEY_FEATURED_COLLECTIBLES);

    ProfileRewards {
        equipped_border,
        unlocked_borders,
        unlocked_collectibles,
        featured_collectibles,
    }
}

pub fn set_equipped_border(db: &Db, border_id: Option<&str>) -> AppResult<()> {
    match border_id.map(str::trim).filter(|s| !s.is_empty()) {
        None => set_setting(db, SETTINGS_KEY_EQUIPPED_BORDER, ""),
        Some(id) => {
            let unlocked = load_string_vec(db, SETTINGS_KEY_UNLOCKED_BORDERS);
            if !unlocked.iter().any(|b| b == id) {
                return Err(AppError::invalid(format!("Border '{id}' belum terbuka")));
            }
            set_setting(db, SETTINGS_KEY_EQUIPPED_BORDER, id)
        }
    }
}

pub fn set_featured_collectibles(db: &Db, ids: &[String]) -> AppResult<()> {
    if ids.len() > MAX_FEATURED_COLLECTIBLES {
        return Err(AppError::invalid(format!(
            "Maksimal {MAX_FEATURED_COLLECTIBLES} collectible yang bisa dipajang"
        )));
    }
    let unlocked = load_string_vec(db, SETTINGS_KEY_UNLOCKED_COLLECTIBLES);
    let mut deduped = Vec::new();
    for id in ids {
        let clean = id.trim();
        if clean.is_empty() {
            continue;
        }
        if !unlocked.iter().any(|c| c == clean) {
            return Err(AppError::invalid(format!(
                "Collectible '{clean}' belum terbuka"
            )));
        }
        if !deduped.iter().any(|existing: &String| existing == clean) {
            deduped.push(clean.to_string());
        }
    }
    save_string_vec(db, SETTINGS_KEY_FEATURED_COLLECTIBLES, &deduped)
}

/// Buka otomatis border & plate eksklusif Dev jika email akun yang sedang login
/// cocok dengan akun Dev (Voyager / Kaori; dicocokkan lewat hash, lihat atas).
pub fn sync_dev_founder_rewards(db: &Db, email: Option<&str>) -> AppResult<bool> {
    let Some(clean_email) = email.map(str::trim) else {
        return Ok(false);
    };
    let Some((border_id, collectible_id)) = hadiah_dev_untuk(clean_email) else {
        return Ok(false);
    };

    let mut borders = load_string_vec(db, SETTINGS_KEY_UNLOCKED_BORDERS);
    let mut changed = false;
    if !borders.iter().any(|b| b == border_id) {
        borders.push(border_id.to_string());
        save_string_vec(db, SETTINGS_KEY_UNLOCKED_BORDERS, &borders)?;
        changed = true;
    }

    let mut collectibles = load_string_vec(db, SETTINGS_KEY_UNLOCKED_COLLECTIBLES);
    if !collectibles.iter().any(|c| c == collectible_id) {
        collectibles.push(collectible_id.to_string());
        save_string_vec(db, SETTINGS_KEY_UNLOCKED_COLLECTIBLES, &collectibles)?;
        changed = true;
    }

    Ok(changed)
}

/// Gabungkan hadiah dari cloud sync (union untuk unlocked, LWW untuk equipped/featured).
pub fn merge_cloud_rewards(
    db: &Db,
    cloud_borders: &[String],
    cloud_collectibles: &[String],
) -> AppResult<ProfileRewards> {
    let mut borders: BTreeSet<String> = load_string_vec(db, SETTINGS_KEY_UNLOCKED_BORDERS)
        .into_iter()
        .collect();
    for b in cloud_borders {
        if !b.trim().is_empty() {
            borders.insert(b.trim().to_string());
        }
    }
    let merged_borders: Vec<String> = borders.into_iter().collect();
    save_string_vec(db, SETTINGS_KEY_UNLOCKED_BORDERS, &merged_borders)?;

    let mut collectibles: BTreeSet<String> =
        load_string_vec(db, SETTINGS_KEY_UNLOCKED_COLLECTIBLES)
            .into_iter()
            .collect();
    for c in cloud_collectibles {
        if !c.trim().is_empty() {
            collectibles.insert(c.trim().to_string());
        }
    }
    let merged_collectibles: Vec<String> = collectibles.into_iter().collect();
    save_string_vec(db, SETTINGS_KEY_UNLOCKED_COLLECTIBLES, &merged_collectibles)?;

    Ok(get_profile_rewards(db))
}

// ── Trusted Clock (Anti-Exploit Kalender) & Reset Per-Akun ──────────────────

fn load_i64_setting(db: &Db, key: &str) -> i64 {
    get_setting(db, key)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0)
}

/// Sinkronkan waktu terpercaya dari stempel UTC server (ms).
/// Memperbarui `high_water_ms` dan jangkar monotonik proses (kebal manipulasi kalender OS).
pub fn sync_server_time_ms(db: &Db, server_utc_ms: i64) {
    if server_utc_ms <= 0 {
        return;
    }
    let hw = load_i64_setting(db, SETTINGS_KEY_CLOCK_HIGH_WATER);
    let next_hw = hw.max(server_utc_ms);
    let _ = set_setting(
        db,
        SETTINGS_KEY_CLOCK_SERVER_SYNC,
        &server_utc_ms.to_string(),
    );
    let _ = set_setting(db, SETTINGS_KEY_CLOCK_HIGH_WATER, &next_hw.to_string());
    #[cfg(not(test))]
    if let Ok(mut g) = SERVER_CLOCK_ANCHOR.get_or_init(|| Mutex::new(None)).lock() {
        *g = Some((Instant::now(), server_utc_ms));
    }
}

/// Konversi tanggal sipil UTC `(y, m, d)` ke hari sejak Unix epoch (algoritma Howard Hinnant).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m64 = u64::from(m);
    let d64 = u64::from(d);
    let doy = (153 * (if m64 > 2 { m64 - 3 } else { m64 + 9 }) + 2) / 5 + d64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Parse header HTTP `Date` format IMF-fixdate / RFC 2822
/// (mis. `"Sat, 19 Dec 2026 04:15:00 GMT"`) menjadi Unix epoch ms tanpa dependensi tambahan.
pub fn parse_http_date_ms(http_date: &str) -> Option<i64> {
    let parts: Vec<&str> = http_date.split_whitespace().collect();
    // Format standar: ["Sat,", "19", "Dec", "2026", "04:15:00", "GMT"]
    let (day_s, mon_s, year_s, time_s) = if parts.len() >= 5 && parts[0].ends_with(',') {
        (parts[1], parts[2], parts[3], parts[4])
    } else if parts.len() >= 4 {
        (parts[0], parts[1], parts[2], parts[3])
    } else {
        return None;
    };
    let day: u32 = day_s.parse().ok()?;
    let year: i64 = year_s.parse().ok()?;
    let month: u32 = match mon_s {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let mut t = time_s.split(':');
    let hh: i64 = t.next()?.parse().ok()?;
    let mm: i64 = t.next()?.parse().ok()?;
    let ss: i64 = t.next()?.parse().ok()?;
    if !(1..=31).contains(&day)
        || !(0..24).contains(&hh)
        || !(0..60).contains(&mm)
        || !(0..=60).contains(&ss)
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + hh * 3_600 + mm * 60 + ss;
    Some(secs * 1_000)
}

/// Parse header HTTP `Date` (RFC 2822, mis. `Sat, 19 Dec 2026 04:15:00 GMT`) dan sinkronkan Trusted Clock.
pub fn sync_server_time_from_http_date(db: &Db, http_date: &str) -> bool {
    let Some(ms) = parse_http_date_ms(http_date.trim()) else {
        return false;
    };
    sync_server_time_ms(db, ms);
    true
}

/// Resolusi waktu efektif `(effective_utc_ms, clock_trusted)` dengan anti-time-travel:
/// 1. Jika jangkar monotonik server aktif dan jam OS menyimpang > 10 menit, pakai waktu server
///    dan bekukan klaim (`clock_trusted = false`).
/// 2. Jika jam OS mundur melewati `high_water_ms - 5m` atau meloncat maju > 18 jam tanpa
///    konfirmasi server, kunci ke `high_water_ms` dan bekukan klaim (`clock_trusted = false`).
pub fn resolve_trusted_now_ms(db: &Db, os_now_ms: i64) -> (i64, bool) {
    let live_anchor = {
        #[cfg(not(test))]
        {
            SERVER_CLOCK_ANCHOR
                .get_or_init(|| Mutex::new(None))
                .lock()
                .ok()
                .and_then(|g| g.map(|(inst, srv)| (srv, inst.elapsed().as_millis() as i64)))
        }
        #[cfg(test)]
        {
            None::<(i64, i64)>
        }
    };
    resolve_trusted_now_with_mono(db, os_now_ms, live_anchor)
}

fn resolve_trusted_now_with_mono(
    db: &Db,
    os_now_ms: i64,
    mono_anchor: Option<(i64, i64)>,
) -> (i64, bool) {
    let high_water = load_i64_setting(db, SETTINGS_KEY_CLOCK_HIGH_WATER);

    if let Some((anchor_server_ms, elapsed_ms)) = mono_anchor {
        let trusted_now = anchor_server_ms.saturating_add(elapsed_ms.max(0));
        let next_hw = high_water.max(trusted_now);
        if next_hw > high_water {
            let _ = set_setting(db, SETTINGS_KEY_CLOCK_HIGH_WATER, &next_hw.to_string());
        }
        if (os_now_ms - trusted_now).abs() > CLOCK_DRIFT_TOLERANCE_MS {
            return (trusted_now, false);
        }
        return (trusted_now, true);
    }

    if high_water > 0 {
        // Mundur > 5 menit dari high-water mark -> manipulasi kalender mundur.
        if os_now_ms + CLOCK_BACKWARD_TOLERANCE_MS < high_water {
            return (high_water, false);
        }
        // Maju > 18 jam tanpa konfirmasi waktu server -> bekukan sampai sinkron server.
        if os_now_ms > high_water + CLOCK_FORWARD_UNVERIFIED_MAX_MS {
            return (high_water, false);
        }
    }

    let next_hw = high_water.max(os_now_ms);
    if next_hw > high_water {
        let _ = set_setting(db, SETTINGS_KEY_CLOCK_HIGH_WATER, &next_hw.to_string());
    }
    (os_now_ms, true)
}

/// Bersihkan seluruh state lokal per-akun (nama profil, cache avatar Android, border/DEV,
/// collectible, progres & interaksi seasonal) saat logout atau pindah akun.
/// Sengaja TIDAK menghapus `seasonal.clock_high_water_ms` agar logout tidak bisa dipakai
/// untuk mengakali proteksi anti-time-travel.
pub fn reset_account_local_state(db: &Db) -> AppResult<()> {
    db.with(|conn| {
        conn.execute_batch(
            "DELETE FROM settings WHERE key IN (
                'profile.display_name',
                'profil_nama',
                'profil_nama_terkirim',
                'profil_avatar_pending_upload',
                'profil_avatar_reset_google',
                'profil_avatar_cached_url',
                'profil_avatar_terkirim',
                'prefs_snapshot',
                'prefs_updated_at',
                'profile.equipped_border',
                'profile.unlocked_borders',
                'profile.unlocked_collectibles',
                'profile.featured_collectibles'
             );
             DELETE FROM settings WHERE key LIKE 'seasonal.progress.%'
                OR key LIKE 'seasonal.interaction.%';",
        )?;
        Ok(())
    })
}

/// Dipanggil saat login berhasil dengan `new_user_id`. Jika berbeda dengan `auth.last_user_id`
/// sebelumnya, bersihkan total state lokal akun lama terlebih dulu lalu simpan `new_user_id`.
/// Mengembalikan `true` bila terjadi pergantian akun yang memicu reset.
pub fn prepare_account_switch(db: &Db, new_user_id: &str) -> AppResult<bool> {
    let prev = get_setting(db, SETTINGS_KEY_LAST_USER_ID)?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let next = new_user_id.trim();
    let switched = prev.as_deref().is_some_and(|p| p != next);
    if switched {
        reset_account_local_state(db)?;
    }
    if !next.is_empty() {
        set_setting(db, SETTINGS_KEY_LAST_USER_ID, next)?;
    }
    Ok(switched)
}

// ── Evaluasi Daily Quest & Unlock ────────────────────────────────────────────

fn interaction_key(today_ymd: &str) -> String {
    format!("seasonal.interaction.{today_ymd}")
}

/// Catat interaksi harian (mis. user menekan Like atau menambahkan lagu ke playlist).
/// Menggunakan Trusted Clock; jika jam perangkat tidak terverifikasi, interaksi tidak dicatat.
pub fn record_daily_interaction(db: &Db, now_ms: i64, tz_offset_min: i32) -> AppResult<()> {
    let (eff_ms, trusted) = resolve_trusted_now_ms(db, now_ms);
    if !trusted {
        return Ok(());
    }
    let tz_offset_ms = i64::from(tz_offset_min) * 60_000;
    let (y, m, d) = sipil_dari_hari(hari_lokal_ms(eff_ms, tz_offset_ms));
    let today_ymd = format_ymd(y as i32, m, d);
    let key = interaction_key(&today_ymd);
    let count: i64 = get_setting(db, &key)?
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    set_setting(db, &key, &(count + 1).to_string())
}

fn load_daily_interactions(db: &Db, today_ymd: &str) -> i64 {
    get_setting(db, &interaction_key(today_ymd))
        .ok()
        .flatten()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0)
}

fn query_today_listen_summary(db: &Db, now_ms: i64, tz_offset_min: i32) -> AppResult<(i64, i64)> {
    let tz_offset_ms = i64::from(tz_offset_min) * 60_000;
    let local_day = hari_lokal_ms(now_ms, tz_offset_ms);
    let day_start_utc = local_day * 86_400_000 - tz_offset_ms;
    let day_end_utc = day_start_utc + 86_400_000;

    db.with(|conn| {
        let (total_ms, distinct_tracks): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(delta_ms), 0), COUNT(DISTINCT video_id)
             FROM listen_events
             WHERE started_at >= ?1 AND started_at < ?2",
            rusqlite::params![day_start_utc, day_end_utc],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok((total_ms, distinct_tracks))
    })
}

fn progress_key(event_key: &str) -> String {
    format!("seasonal.progress.{event_key}")
}

fn load_event_progress(db: &Db, event_key: &str) -> StoredEventProgress {
    get_setting(db, &progress_key(event_key))
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<StoredEventProgress>(&raw).ok())
        .unwrap_or_default()
}

fn save_event_progress(db: &Db, event_key: &str, prog: &StoredEventProgress) -> AppResult<()> {
    let json = serde_json::to_string(prog)?;
    set_setting(db, &progress_key(event_key), &json)
}

/// Evaluasi semua event aktif hari ini, hitung progres Daily Quest dari `listen_events`,
/// tambahkan poin harian secara idempoten, dan buka hadiah Collectible (40 pts) & Border (100 pts).
pub fn evaluate_seasonal_events(
    db: &Db,
    now_ms: i64,
    tz_offset_min: i32,
    lang: &str,
) -> AppResult<SeasonalEvaluationResult> {
    let (eff_ms, trusted) = resolve_trusted_now_ms(db, now_ms);
    evaluate_seasonal_events_internal(db, eff_ms, trusted, tz_offset_min, lang)
}

fn evaluate_seasonal_events_internal(
    db: &Db,
    eff_ms: i64,
    clock_trusted: bool,
    tz_offset_min: i32,
    lang: &str,
) -> AppResult<SeasonalEvaluationResult> {
    let settings = load_seasonal_settings(db);
    if !settings.enabled {
        return Ok(SeasonalEvaluationResult::default());
    }

    let tz_offset_ms = i64::from(tz_offset_min) * 60_000;
    let (y, m, d) = sipil_dari_hari(hari_lokal_ms(eff_ms, tz_offset_ms));
    let today_ymd = format_ymd(y as i32, m, d);

    let include_id = should_include_id_events(settings.include_id_events, lang, tz_offset_min);
    let remote = load_remote_override(db);
    let windows = resolve_event_windows(&today_ymd, y as i32, m, include_id, &remote);

    if windows.is_empty() {
        return Ok(SeasonalEvaluationResult {
            clock_unverified: !clock_trusted,
            ..SeasonalEvaluationResult::default()
        });
    }

    let (today_listen_ms, today_tracks) = query_today_listen_summary(db, eff_ms, tz_offset_min)?;
    let today_interactions = load_daily_interactions(db, &today_ymd);

    let mut unlocked_borders = load_string_vec(db, SETTINGS_KEY_UNLOCKED_BORDERS);
    let mut unlocked_collectibles = load_string_vec(db, SETTINGS_KEY_UNLOCKED_COLLECTIBLES);
    let mut newly_unlocked_borders = Vec::new();
    let mut newly_unlocked_collectibles = Vec::new();
    let mut active_events = Vec::with_capacity(windows.len());

    for win in windows {
        let mut prog = load_event_progress(db, &win.event_key);
        let claimed_today = prog.claimed_quests.entry(today_ymd.clone()).or_default();
        let mut dirty = false;

        let quests_spec = [
            (
                QUEST_LISTEN_15M_ID,
                "Dengerin musik 15 menit",
                today_listen_ms.min(QUEST_LISTEN_15M_TARGET_MS),
                QUEST_LISTEN_15M_TARGET_MS,
                QUEST_LISTEN_15M_POINTS,
                today_listen_ms >= QUEST_LISTEN_15M_TARGET_MS,
            ),
            (
                QUEST_PLAY_3_TRACKS_ID,
                "Putar 3 lagu berbeda",
                today_tracks.min(QUEST_PLAY_3_TRACKS_TARGET),
                QUEST_PLAY_3_TRACKS_TARGET,
                QUEST_PLAY_3_TRACKS_POINTS,
                today_tracks >= QUEST_PLAY_3_TRACKS_TARGET,
            ),
            (
                QUEST_INTERACT_1_ID,
                "Like atau tambah 1 lagu ke playlist",
                today_interactions.min(QUEST_INTERACT_1_TARGET),
                QUEST_INTERACT_1_TARGET,
                QUEST_INTERACT_1_POINTS,
                today_interactions >= QUEST_INTERACT_1_TARGET,
            ),
        ];

        let mut daily_quests = Vec::with_capacity(quests_spec.len());
        for (qid, title, current, target, pts, met) in quests_spec {
            let already_claimed = claimed_today.iter().any(|c| c == qid);
            // Klaim poin hanya boleh berjalan jika Trusted Clock valid (tidak ada manipulasi tanggal).
            if clock_trusted && met && !already_claimed {
                claimed_today.push(qid.to_string());
                prog.points = prog.points.saturating_add(pts);
                dirty = true;
            }
            daily_quests.push(DailyQuestStatus {
                id: qid.to_string(),
                title: title.to_string(),
                current,
                target,
                points: pts,
                completed: (clock_trusted && met) || already_claimed,
            });
        }

        if dirty {
            save_event_progress(db, &win.event_key, &prog)?;
        }

        let collectible_id = format!("collectible_{}", win.event_key);
        let border_id = format!("border_{}", win.event_key);

        if clock_trusted
            && prog.points >= MILESTONE_COLLECTIBLE_POINTS
            && !unlocked_collectibles.iter().any(|c| c == &collectible_id)
        {
            unlocked_collectibles.push(collectible_id.clone());
            newly_unlocked_collectibles.push(collectible_id.clone());
        }

        if clock_trusted
            && prog.points >= MILESTONE_BORDER_POINTS
            && !unlocked_borders.iter().any(|b| b == &border_id)
        {
            unlocked_borders.push(border_id.clone());
            newly_unlocked_borders.push(border_id.clone());
        }

        let collectible_unlocked = unlocked_collectibles.iter().any(|c| c == &collectible_id);
        let border_unlocked = unlocked_borders.iter().any(|b| b == &border_id);

        active_events.push(ActiveSeasonalEvent {
            event_key: win.event_key,
            kind: win.kind,
            year: win.year,
            title: format!("{} {}", win.kind.display_name(), win.year),
            accent_hex: win.kind.accent_hex().to_string(),
            start_date: win.start_date,
            end_date: win.end_date,
            points: prog.points,
            collectible_id,
            collectible_unlocked,
            border_id,
            border_unlocked,
            daily_quests,
            clock_unverified: !clock_trusted,
        });
    }

    if !newly_unlocked_collectibles.is_empty() {
        save_string_vec(
            db,
            SETTINGS_KEY_UNLOCKED_COLLECTIBLES,
            &unlocked_collectibles,
        )?;
    }
    if !newly_unlocked_borders.is_empty() {
        save_string_vec(db, SETTINGS_KEY_UNLOCKED_BORDERS, &unlocked_borders)?;
    }

    Ok(SeasonalEvaluationResult {
        active_events,
        newly_unlocked_collectibles,
        newly_unlocked_borders,
        clock_unverified: !clock_trusted,
    })
}

// ── Unit Tests ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: konversi `YYYY-MM-DD` (jam 12:00 UTC) ke epoch ms.
    fn ymd_to_ms(y: i32, m: u32, d: u32) -> i64 {
        // Algoritma civil-from-days kebalikan (Howard Hinnant)
        let y_adj = if m <= 2 { y - 1 } else { y };
        let era = y_adj.div_euclid(400);
        let yoe = (y_adj - era * 400) as u32;
        let m_adj = if m > 2 { m - 3 } else { m + 9 };
        let doy = (153 * m_adj + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = i64::from(era) * 146_097 + i64::from(doe) - 719_468;
        days * 86_400_000 + 12 * 3_600_000
    }

    fn insert_listen(db: &Db, video_id: &str, started_at: i64, delta_ms: i64) {
        crate::db::ensure_track(
            db,
            &crate::models::Track {
                video_id: video_id.to_string(),
                title: "Judul".to_string(),
                artist: "Artis".to_string(),
                album: None,
                duration_ms: Some(180_000),
                cover_key: crate::models::Track::cover_key_for(video_id),
            },
        )
        .expect("ensure track");
        db.with(|conn| {
            conn.execute(
                "INSERT INTO listen_events (video_id, started_at, delta_ms)
                 VALUES (?1, ?2, ?3)",
                rusqlite::params![video_id, started_at, delta_ms],
            )?;
            Ok(())
        })
        .expect("insert listen_events");
    }

    #[test]
    fn event_musiman_berdurasi_14_hari() {
        let w = resolve_event_windows("2026-12-19", 2026, 12, false, &Default::default());
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].event_key, "winter_2026");
        assert_eq!(w[0].start_date, "2026-12-18");
        assert_eq!(w[0].end_date, "2026-12-31");

        // Di luar jendela 14 hari (mis. 15 Jan) tidak ada event aktif.
        let off = resolve_event_windows("2027-01-15", 2027, 1, false, &Default::default());
        assert!(off.is_empty());

        let sp = resolve_event_windows("2026-03-25", 2026, 3, false, &Default::default());
        assert_eq!(sp[0].event_key, "spring_2026");
        let su = resolve_event_windows("2026-06-25", 2026, 6, false, &Default::default());
        assert_eq!(su[0].event_key, "summer_2026");
        let fa = resolve_event_windows("2026-10-20", 2026, 10, false, &Default::default());
        assert_eq!(fa[0].event_key, "fall_2026");
    }

    #[test]
    fn ramadhan_dan_lebaran_aktif_otomatis_di_indo() {
        // 2026-03-10 berada di jendela 14 hari Ramadhan 2026 (6–19 Mar)
        let id_events = resolve_event_windows("2026-03-10", 2026, 3, true, &Default::default());
        assert_eq!(id_events.len(), 1);
        assert_eq!(id_events[0].event_key, "ramadhan_2026");

        // 2026-03-21 berada di jendela 14 hari Lebaran 2026 (20 Mar–2 Apr) & Spring 2026
        let leb = resolve_event_windows("2026-03-21", 2026, 3, true, &Default::default());
        assert_eq!(leb[0].event_key, "lebaran_2026");

        // Non-Indo (include_id = false) pada 2026-03-21 hanya mendapat Spring 2026
        let global = resolve_event_windows("2026-03-21", 2026, 3, false, &Default::default());
        assert_eq!(global.len(), 1);
        assert_eq!(global[0].event_key, "spring_2026");
    }

    #[test]
    fn remote_override_bisa_geser_tanggal_tanpa_update() {
        let mut ov = SeasonalRemoteOverride::default();
        ov.date_overrides.insert(
            "ramadhan_2026".to_string(),
            ("2026-03-07".to_string(), "2026-03-20".to_string()),
        );
        // 2026-03-06 tidak lagi masuk Ramadhan setelah digeser ke 7 Mar
        let ev = resolve_event_windows("2026-03-06", 2026, 3, true, &ov);
        assert!(!ev.iter().any(|e| e.event_key == "ramadhan_2026"));
    }

    #[test]
    fn daily_quest_idempoten_dan_membuka_collectible_serta_border() {
        let db = Db::open_in_memory().expect("db in-memory");
        let tz_wib = 420;

        // Hari 1 (2026-12-18): selesaikan semua 3 quest (+35 pts)
        let day1 = ymd_to_ms(2026, 12, 18);
        insert_listen(&db, "v1", day1, 5 * 60_000);
        insert_listen(&db, "v2", day1 + 1000, 5 * 60_000);
        insert_listen(&db, "v3", day1 + 2000, 5 * 60_000);
        record_daily_interaction(&db, day1, tz_wib).expect("record interaction");

        let r1 = evaluate_seasonal_events(&db, day1, tz_wib, "id").expect("eval day1");
        assert_eq!(r1.active_events[0].event_key, "winter_2026");
        assert_eq!(r1.active_events[0].points, 35);
        assert!(r1.newly_unlocked_collectibles.is_empty());

        // Evaluasi ulang di hari yang sama tidak menggandakan poin
        let r1_again =
            evaluate_seasonal_events(&db, day1 + 5000, tz_wib, "id").expect("eval again");
        assert_eq!(r1_again.active_events[0].points, 35);

        // Hari 2 (2026-12-19): konfirmasi waktu server hari 2, +35 pts -> total 70 pts (>= 40 pts -> Collectible terbuka!)
        let day2 = ymd_to_ms(2026, 12, 19);
        sync_server_time_ms(&db, day2);
        insert_listen(&db, "v1", day2, 15 * 60_000);
        insert_listen(&db, "v2", day2 + 1000, 1000);
        insert_listen(&db, "v3", day2 + 2000, 1000);
        record_daily_interaction(&db, day2, tz_wib).expect("record interaction");

        let r2 = evaluate_seasonal_events(&db, day2, tz_wib, "id").expect("eval day2");
        assert_eq!(r2.active_events[0].points, 70);
        assert_eq!(
            r2.newly_unlocked_collectibles,
            vec!["collectible_winter_2026"]
        );
        assert!(r2.newly_unlocked_borders.is_empty());

        // Hari 3 (2026-12-20): konfirmasi waktu server hari 3, +35 pts -> total 105 pts (>= 100 pts -> Border terbuka!)
        let day3 = ymd_to_ms(2026, 12, 20);
        sync_server_time_ms(&db, day3);
        insert_listen(&db, "v1", day3, 15 * 60_000);
        insert_listen(&db, "v2", day3 + 1000, 1000);
        insert_listen(&db, "v3", day3 + 2000, 1000);
        record_daily_interaction(&db, day3, tz_wib).expect("record interaction");

        let r3 = evaluate_seasonal_events(&db, day3, tz_wib, "id").expect("eval day3");
        assert_eq!(r3.active_events[0].points, 105);
        assert_eq!(r3.newly_unlocked_borders, vec!["border_winter_2026"]);

        // Validasi pasang border & pajang collectible
        assert!(set_equipped_border(&db, Some("border_summer_2027")).is_err());
        set_equipped_border(&db, Some("border_winter_2026")).expect("equip unlocked border");
        set_featured_collectibles(&db, &["collectible_winter_2026".to_string()])
            .expect("feature unlocked collectible");

        let rewards = get_profile_rewards(&db);
        assert_eq!(
            rewards.equipped_border.as_deref(),
            Some("border_winter_2026")
        );
        assert_eq!(
            rewards.featured_collectibles,
            vec!["collectible_winter_2026"]
        );
    }

    #[test]
    fn daily_quest_wib_tidak_auto_selesai_lewat_tengah_malam() {
        let db = Db::open_in_memory().expect("db in-memory");
        let tz_wib = 420; // UTC+7

        // Hari H = 2026-12-18 pukul 22:28 WIB (= 15:28 UTC)
        let day_h_2228_wib = ymd_to_ms(2026, 12, 18) + (3 * 3_600_000) + (28 * 60_000);
        insert_listen(&db, "v1", day_h_2228_wib - 10 * 60_000, 6 * 60_000);
        insert_listen(&db, "v2", day_h_2228_wib - 5 * 60_000, 5 * 60_000);
        insert_listen(&db, "v3", day_h_2228_wib - 60_000, 5 * 60_000);
        record_daily_interaction(&db, day_h_2228_wib, tz_wib).expect("record interaction hari H");

        let r_hari_h = evaluate_seasonal_events(&db, day_h_2228_wib, tz_wib, "id").expect("eval H");
        assert_eq!(r_hari_h.active_events[0].points, 35);
        assert!(r_hari_h.active_events[0]
            .daily_quests
            .iter()
            .all(|q| q.completed));

        // Hari H+1 = 2026-12-19 pukul 00:17 WIB (= 2026-12-18 17:17 UTC — masih hari H di UTC!)
        let day_h1_0017_wib = day_h_2228_wib + (109 * 60_000);
        let r_hari_h1 =
            evaluate_seasonal_events(&db, day_h1_0017_wib, tz_wib, "id").expect("eval H+1");
        let ev = &r_hari_h1.active_events[0];
        assert_eq!(
            ev.points, 35,
            "poin tidak boleh melonjak ke 70 saat lewat 00:00 WIB tanpa aktivitas baru"
        );
        for q in &ev.daily_quests {
            assert_eq!(q.current, 0, "progres quest {} harus 0 di hari H+1", q.id);
            assert!(
                !q.completed,
                "quest {} tidak boleh auto-selesai di hari H+1",
                q.id
            );
        }
    }

    #[test]
    fn hash_email_dev_tahan_huruf_besar_dan_spasi() {
        assert_eq!(
            hash_email_dev("  Foo@Bar.id "),
            hash_email_dev("foo@bar.id")
        );
        assert_ne!(hash_email_dev("foo@bar.id"), hash_email_dev("foo@bar.com"));
        let h = hash_email_dev("foo@bar.id");
        assert_eq!(h.len(), 64);
        assert!(h
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    }

    #[test]
    fn hash_dev_berbentuk_sha256_hex_dan_email_biasa_tidak_membuka_apa_pun() {
        for h in [DEV_FOUNDER_HASH, DEV_SECOND_HASH] {
            assert_eq!(h.len(), 64);
            assert!(h
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        }
        assert_ne!(DEV_FOUNDER_HASH, DEV_SECOND_HASH);
        assert!(hadiah_dev_untuk("orang.biasa@contoh.id").is_none());
        assert!(hadiah_dev_untuk("").is_none());
    }

    #[test]
    fn anti_exploit_kalender_maju_dan_mundur_dibekukan() {
        let db = Db::open_in_memory().expect("db in-memory");
        let tz_wib = 420;
        let day1 = ymd_to_ms(2026, 12, 19);
        sync_server_time_ms(&db, day1);

        // Selesaikan seluruh quest pada Hari 1 secara sah (+35 pts)
        insert_listen(&db, "v1", day1, 15 * 60_000);
        insert_listen(&db, "v2", day1 + 1000, 1000);
        insert_listen(&db, "v3", day1 + 2000, 1000);
        record_daily_interaction(&db, day1, tz_wib).expect("interaksi hari 1");
        let r1 = evaluate_seasonal_events(&db, day1, tz_wib, "id").expect("eval hari 1");
        assert!(!r1.clock_unverified);
        assert_eq!(r1.active_events[0].points, 35);

        // 1) Manipulasi kalender OS maju +1 hari tanpa konfirmasi server/monotonik
        let spoof_plus_1d = day1 + 86_400_000;
        insert_listen(&db, "v4", spoof_plus_1d, 15 * 60_000);
        insert_listen(&db, "v5", spoof_plus_1d + 1000, 1000);
        insert_listen(&db, "v6", spoof_plus_1d + 2000, 1000);
        record_daily_interaction(&db, spoof_plus_1d, tz_wib).expect("interaksi palsu +1d");
        let r_plus_1d =
            evaluate_seasonal_events(&db, spoof_plus_1d, tz_wib, "id").expect("eval +1d");
        assert!(
            r_plus_1d.clock_unverified,
            "loncatan +1 hari tanpa server harus membekukan klaim"
        );
        assert_eq!(r_plus_1d.active_events[0].points, 35);
        assert!(r_plus_1d.newly_unlocked_collectibles.is_empty());

        // 2) Manipulasi kalender OS maju +95 hari ke musim Spring 2027
        let spoof_spring = ymd_to_ms(2027, 3, 24);
        let r_spring =
            evaluate_seasonal_events(&db, spoof_spring, tz_wib, "id").expect("eval +95d");
        assert!(r_spring.clock_unverified);
        assert_eq!(
            r_spring.active_events[0].event_key, "winter_2026",
            "event palsu musim lain tidak boleh terbuka lewat ubah tanggal"
        );
        assert_eq!(r_spring.active_events[0].points, 35);

        // 3) Manipulasi kalender OS mundur -2 hari
        let spoof_minus_2d = day1 - 2 * 86_400_000;
        let r_minus =
            evaluate_seasonal_events(&db, spoof_minus_2d, tz_wib, "id").expect("eval -2d");
        assert!(r_minus.clock_unverified);
        assert_eq!(r_minus.active_events[0].points, 35);

        // 4) Uji jangkar monotonik langsung: server = day1, elapsed = 60 dtk, OS diubah +1 hari
        let (eff_ms, trusted) =
            resolve_trusted_now_with_mono(&db, spoof_plus_1d, Some((day1, 60_000)));
        assert!(!trusted);
        assert_eq!(eff_ms, day1 + 60_000);
    }

    #[test]
    fn ganti_akun_google_membersihkan_profil_dev_dan_progres_event() {
        let db = Db::open_in_memory().expect("db in-memory");
        let tz_wib = 420;
        let day1 = ymd_to_ms(2026, 12, 19);
        sync_server_time_ms(&db, day1);

        // Login Akun A: punya nama profil, border/collectible, dan poin event
        assert!(!prepare_account_switch(&db, "uid-akun-a").expect("login A"));
        set_setting(&db, "profile.display_name", "Chelo A").expect("set name desktop");
        set_setting(&db, "profil_nama", "Chelo A").expect("set name android");
        save_string_vec(
            &db,
            SETTINGS_KEY_UNLOCKED_BORDERS,
            &[BORDER_DEV_VOYAGER.to_string()],
        )
        .expect("unlock dev border");
        set_equipped_border(&db, Some(BORDER_DEV_VOYAGER)).expect("equip dev border");
        insert_listen(&db, "v1", day1, 15 * 60_000);
        insert_listen(&db, "v2", day1 + 1000, 1000);
        insert_listen(&db, "v3", day1 + 2000, 1000);
        record_daily_interaction(&db, day1, tz_wib).expect("interaksi A");
        let ra = evaluate_seasonal_events(&db, day1, tz_wib, "id").expect("eval A");
        assert_eq!(ra.active_events[0].points, 35);

        // Pindah ke Akun B -> seluruh identitas, status DEV, border, dan poin akun A dibersihkan
        assert!(prepare_account_switch(&db, "uid-akun-b").expect("switch to B"));
        assert_eq!(get_setting(&db, "profile.display_name").unwrap(), None);
        assert_eq!(get_setting(&db, "profil_nama").unwrap(), None);
        let rewards_b = get_profile_rewards(&db);
        assert_eq!(rewards_b.equipped_border, None);
        assert!(rewards_b.unlocked_borders.is_empty());
        assert!(rewards_b.unlocked_collectibles.is_empty());
        // High-water mark clock tetap terjaga agar logout/switch tidak membypass anti-exploit
        assert!(load_i64_setting(&db, SETTINGS_KEY_CLOCK_HIGH_WATER) >= day1);
        // Progres poin winter_2026 akun A tidak bocor ke akun B
        assert_eq!(load_event_progress(&db, "winter_2026").points, 0);
    }
}
