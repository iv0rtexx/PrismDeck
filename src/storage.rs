use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EntryCategory {
    #[default]
    Game,
    Launcher,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DisplayModeOverride {
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub refresh_hz: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameEntry {
    pub id: String,
    pub title: String,
    pub target: String,
    #[serde(default)]
    pub args: String,
    #[serde(default)]
    pub working_dir: Option<String>,
    #[serde(default)]
    pub icon_path: Option<String>,
    #[serde(default)]
    pub icon_index: i32,
    #[serde(default)]
    pub category: EntryCategory,
    #[serde(default = "default_accent")]
    pub accent_rgb: [u8; 3],
    #[serde(default)]
    pub is_uri: bool,
    #[serde(default)]
    pub exe_name: Option<String>,
    #[serde(default)]
    pub tracked_process: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub manual_tags: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub config_dir: Option<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub run_as_admin: bool,
    #[serde(default)]
    pub high_priority: bool,
    #[serde(default)]
    pub save_dir: Option<String>,
    #[serde(default)]
    pub auto_close_launcher: Option<String>,
    #[serde(default)]
    pub pre_launch_cmd: Option<String>,
    #[serde(default)]
    pub post_exit_cmd: Option<String>,
    #[serde(default)]
    pub auto_high_perf_power: bool,
    #[serde(default)]
    pub audio_output_device_id: Option<String>,
    #[serde(default)]
    pub audio_output_device_name: Option<String>,
    #[serde(default)]
    pub enable_hdr: bool,
    #[serde(default)]
    pub disable_fso: bool,
    #[serde(default)]
    pub display_mode: Option<DisplayModeOverride>,
    #[serde(default)]
    pub cpu_affinity_mask: Option<usize>,
    #[serde(default)]
    pub companion_app: Option<String>,
    #[serde(default)]
    pub companion_close_on_exit: bool,
    #[serde(default)]
    pub focus_audio: bool,
    #[serde(default)]
    pub auto_backup_saves: bool,
    #[serde(default)]
    pub total_play_secs: u64,
    #[serde(default)]
    pub last_played_unix: Option<u64>,
    #[serde(default)]
    pub launch_count: u64,
}

impl GameEntry {
    /// Returns all categories/tags associated with this entry (merges multi-tag `tags`
    /// with the legacy single `tag` field for full backward compatibility).
    pub fn effective_tags(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for t in &self.tags {
            let trimmed = t.trim();
            if !trimmed.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(trimmed)) {
                out.push(trimmed.to_string());
            }
        }
        if let Some(ref legacy) = self.tag {
            let trimmed = legacy.trim();
            if !trimmed.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(trimmed)) {
                out.push(trimmed.to_string());
            }
        }
        out
    }

    /// Returns `true` if this entry belongs to `collection` (case-insensitive).
    pub fn matches_collection(&self, collection: &str) -> bool {
        let needle = collection.trim();
        if needle.is_empty() {
            return true;
        }
        self.tags.iter().any(|t| t.trim().eq_ignore_ascii_case(needle))
            || self
                .tag
                .as_deref()
                .map(|t| t.trim().eq_ignore_ascii_case(needle))
                .unwrap_or(false)
    }
}

fn default_accent() -> [u8; 3] {
    [56, 189, 248]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DockEdge {
    #[default]
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CaptureBackend {
    #[default]
    BitBlt,
    Wgc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlassPreset {
    pub name: String,
    pub theme: GlassTheme,
    pub custom_hue: f32,
    pub tint: f32,
    pub frost: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SortOrder {
    #[default]
    Custom,
    RecentlyPlayed,
    MostPlayed,
    Alphabetical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GlassTheme {
    #[default]
    Adaptive,
    Aurora,
    Prism,
    Violet,
    Rose,
    Emerald,
    Amber,
    Frost,
    Custom,
}

impl GlassTheme {
    pub const ALL: &'static [GlassTheme] = &[
        GlassTheme::Adaptive,
        GlassTheme::Aurora,
        GlassTheme::Prism,
        GlassTheme::Violet,
        GlassTheme::Rose,
        GlassTheme::Emerald,
        GlassTheme::Amber,
        GlassTheme::Frost,
        GlassTheme::Custom,
    ];

    pub fn label_for(self, lang: crate::i18n::Language) -> String {
        let (en, ar) = match self {
            GlassTheme::Adaptive => ("Auto", "تلقائي"),
            GlassTheme::Aurora => ("Aurora", "أورورا"),
            GlassTheme::Prism => ("Cyan", "سماوي"),
            GlassTheme::Violet => ("Violet", "بنفسجي"),
            GlassTheme::Rose => ("Rose", "وردي"),
            GlassTheme::Emerald => ("Mint", "نعناعي"),
            GlassTheme::Amber => ("Gold", "ذهبي"),
            GlassTheme::Frost => ("Frost", "جليدي"),
            GlassTheme::Custom => ("Custom", "مخصّص"),
        };
        crate::i18n::tr(lang, en, ar)
    }

    pub fn rgb(self, custom_hue: f32) -> [f32; 3] {
        match self {
            GlassTheme::Adaptive => [0.09, 0.12, 0.20],
            GlassTheme::Aurora => [0.28, 0.72, 0.98],
            GlassTheme::Prism => [0.14, 0.68, 0.98],
            GlassTheme::Violet => [0.56, 0.34, 0.98],
            GlassTheme::Rose => [0.96, 0.36, 0.62],
            GlassTheme::Emerald => [0.14, 0.82, 0.60],
            GlassTheme::Amber => [0.98, 0.68, 0.18],
            GlassTheme::Frost => [0.88, 0.93, 0.99],
            GlassTheme::Custom => hsl_to_rgb(custom_hue, 0.82, 0.56),
        }
    }

    pub fn swatch_rgb(self, custom_hue: f32) -> [u8; 3] {
        let c = self.rgb(custom_hue);
        [
            (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    }
}

pub fn hsl_to_rgb(hue_deg: f32, s: f32, l: f32) -> [f32; 3] {
    let h = hue_deg.rem_euclid(360.0) / 60.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r1, g1, b1) = if h < 1.0 {
        (c, x, 0.0)
    } else if h < 2.0 {
        (x, c, 0.0)
    } else if h < 3.0 {
        (0.0, c, x)
    } else if h < 4.0 {
        (0.0, x, c)
    } else if h < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let m = l - c * 0.5;
    [r1 + m, g1 + m, b1 + m]
}

/// Physical screen-space anchor for the island window (interpreted by dock_edge).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BottomAnchor {
    pub center_x: i32,
    pub bottom_y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyConfig {
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default = "default_true")]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default = "default_vk_g")]
    pub vk: u32,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            ctrl: false,
            alt: true,
            shift: false,
            vk: 0x47, // 'G'
        }
    }
}

impl HotkeyConfig {
    pub fn display(self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        parts.push(vk_display_name(self.vk));
        parts.join("+")
    }
}

fn default_vk_g() -> u32 {
    0x47
}

pub fn vk_display_name(vk: u32) -> String {
    match vk {
        0x20 => "Space".to_string(),
        0x09 => "Tab".to_string(),
        0xC0 => "`".to_string(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0xBA => ";".to_string(),
        0xBC => ",".to_string(),
        0xBE => ".".to_string(),
        0xBF => "/".to_string(),
        0xDB => "[".to_string(),
        0xDD => "]".to_string(),
        _ => format!("0x{vk:02X}"),
    }
}

pub fn guess_companion_launcher(entry: &GameEntry) -> Option<&'static str> {
    let hay = format!("{} {}", entry.target.to_ascii_lowercase(), entry.title.to_ascii_lowercase());
    if hay.contains("epicgames") || hay.contains("com.epicgames.launcher") {
        Some("epicgameslauncher.exe")
    } else if hay.contains("uplay://") || hay.contains("ubisoft") {
        Some("upc.exe")
    } else if hay.contains("origin://") || hay.contains("ea games") || hay.contains("ea desktop") {
        Some("eadesktop.exe")
    } else if hay.contains("rockstar") {
        Some("launcher.exe")
    } else if hay.contains("battlenet://") || hay.contains("battle.net") {
        Some("battle.net.exe")
    } else if hay.contains("goggalaxy://") || hay.contains("gog") {
        Some("galaxyclient.exe")
    } else {
        None
    }
}

/// Default gamepad summon combo bitmask: LB/L1/L (0x0100) + RB/R1/R (0x0200) + View/Create/Minus (0x0020).
pub const DEFAULT_GAMEPAD_SUMMON_MASK: u16 = 0x0320;

fn default_gamepad_summon_mask() -> u16 {
    DEFAULT_GAMEPAD_SUMMON_MASK
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub dock_edge: DockEdge,
    #[serde(default)]
    pub bottom_anchor: Option<BottomAnchor>,
    #[serde(default = "default_true")]
    pub show_in_streams: bool,
    #[serde(default)]
    pub fullscreen_guard: bool,
    #[serde(default)]
    pub suppress_hotkey_in_fullscreen: bool,
    #[serde(default)]
    pub win_key_lock: bool,
    #[serde(default)]
    pub prevent_sleep: bool,
    #[serde(default)]
    pub smart_monitor_summon: bool,
    #[serde(default)]
    pub audio_reactive_rim: bool,
    #[serde(default)]
    pub discord_rpc_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_detect_games: bool,
    #[serde(default)]
    pub ignored_detected_paths: Vec<String>,
    #[serde(default)]
    pub glass_presets: Vec<GlassPreset>,
    #[serde(default)]
    pub daily_play_secs: std::collections::HashMap<String, u64>,
    #[serde(default)]
    pub capture_backend: CaptureBackend,
    #[serde(default)]
    pub hotkey: HotkeyConfig,
    #[serde(default)]
    pub quick_resume_enabled: bool,
    #[serde(default = "default_quick_resume_hotkey")]
    pub quick_resume_hotkey: HotkeyConfig,
    #[serde(default)]
    pub sort_order: SortOrder,
    #[serde(default = "default_gamepad_summon_mask")]
    pub gamepad_summon_mask: u16,
    #[serde(default)]
    pub glass_theme: GlassTheme,
    #[serde(default = "default_custom_hue")]
    pub glass_custom_hue: f32,
    #[serde(default = "default_glass_tint")]
    pub glass_tint: f32,
    #[serde(default = "default_glass_frost")]
    pub glass_frost: f32,
    #[serde(default)]
    pub language: crate::i18n::Language,
    #[serde(default, skip_serializing)]
    pub steamgriddb_api_key: String,
    #[serde(default = "default_collections")]
    pub collections: Vec<String>,
    #[serde(default)]
    pub active_collection: Option<String>,
    #[serde(default)]
    pub entries: Vec<GameEntry>,
}

fn default_quick_resume_hotkey() -> HotkeyConfig {
    HotkeyConfig {
        ctrl: false,
        alt: true,
        shift: true,
        vk: 0x47, // Alt+Shift+G
    }
}

fn default_collections() -> Vec<String> {
    vec![
        "Shooter".to_string(),
        "Co-op".to_string(),
        "Offline / Story".to_string(),
        "Competitive".to_string(),
        "Sports & Racing".to_string(),
    ]
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            dock_edge: DockEdge::Bottom,
            bottom_anchor: None,
            show_in_streams: true,
            fullscreen_guard: false,
            suppress_hotkey_in_fullscreen: false,
            win_key_lock: false,
            prevent_sleep: false,
            smart_monitor_summon: false,
            audio_reactive_rim: false,
            discord_rpc_enabled: false,
            auto_detect_games: true,
            ignored_detected_paths: Vec::new(),
            glass_presets: Vec::new(),
            daily_play_secs: std::collections::HashMap::new(),
            capture_backend: CaptureBackend::BitBlt,
            hotkey: HotkeyConfig::default(),
            quick_resume_enabled: false,
            quick_resume_hotkey: default_quick_resume_hotkey(),
            sort_order: SortOrder::Custom,
            gamepad_summon_mask: DEFAULT_GAMEPAD_SUMMON_MASK,
            glass_theme: GlassTheme::Adaptive,
            glass_custom_hue: 205.0,
            glass_tint: 0.34,
            glass_frost: 0.78,
            language: crate::i18n::Language::En,
            steamgriddb_api_key: String::new(),
            collections: default_collections(),
            active_collection: None,
            entries: Vec::new(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_custom_hue() -> f32 {
    205.0
}

fn default_glass_tint() -> f32 {
    0.34
}

fn default_glass_frost() -> f32 {
    0.78
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Converts a Unix timestamp (seconds) to a UTC `YYYY-MM-DD` date key for the local 30-day heatmap.
pub fn unix_to_date_key(unix_secs: u64) -> String {
    let z = (unix_secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    exe_dir().join("games.json")
}

pub fn icon_cache_dir() -> PathBuf {
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("PrismDeck").join("icon_cache"))
        .unwrap_or_else(|| exe_dir().join("icon_cache"));
    let _ = fs::create_dir_all(&dir);

    // One-time seamless migration from legacy .\icon_cache beside the executable
    let legacy = exe_dir().join("icon_cache");
    if legacy != dir && legacy.is_dir() {
        if let Ok(entries) = fs::read_dir(&legacy) {
            for ent in entries.flatten() {
                let src = ent.path();
                if src.is_file() {
                    if let Some(name) = src.file_name() {
                        let dst = dir.join(name);
                        if !dst.exists() {
                            if fs::rename(&src, &dst).is_err() && fs::copy(&src, &dst).is_ok() {
                                let _ = fs::remove_file(&src);
                            }
                        } else {
                            let _ = fs::remove_file(&src);
                        }
                    }
                }
            }
        }
        let _ = fs::remove_dir(&legacy);
    }

    dir
}

pub fn icon_cache_path(id: &str) -> PathBuf {
    icon_cache_dir().join(format!("{id}.png"))
}

pub fn app_local_data_dir() -> PathBuf {
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("PrismDeck"))
        .unwrap_or_else(exe_dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn sgdb_key_path() -> PathBuf {
    app_local_data_dir().join("sgdb_key.dpapi")
}

pub fn save_sgdb_key(key: &str) -> Result<(), String> {
    save_sgdb_key_to(&sgdb_key_path(), key, |raw| {
        crate::win_utils::dpapi_protect(raw)
            .ok_or_else(|| "Windows DPAPI encryption unavailable".to_string())
    })
}

fn save_sgdb_key_to<F>(path: &Path, key: &str, protect: F) -> Result<(), String>
where
    F: FnOnce(&[u8]) -> Result<Vec<u8>, String>,
{
    let trimmed = key.trim();
    if trimmed.is_empty() {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let sealed = protect(trimmed.as_bytes())?;
    let tmp = path.with_extension("dpapi.tmp");
    fs::write(&tmp, sealed).map_err(|e| e.to_string())?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn load_sgdb_key_from<F>(path: &Path, unprotect: F) -> String
where
    F: FnOnce(&[u8]) -> Option<Vec<u8>>,
{
    let Ok(bytes) = fs::read(path) else {
        return String::new();
    };
    let Some(plain) = unprotect(&bytes) else {
        return String::new();
    };
    String::from_utf8(plain).unwrap_or_default().trim().to_string()
}

/// Repairs double-encoded UTF-8 ("mojibake") strings such as `"Rocket LeagueÂ®"` -> `"Rocket League®"`
/// caused when UTF-8 bytes were mistakenly decoded as Latin-1/Windows-1252 and re-saved as UTF-8.
/// Immediately returns legitimate non-ASCII scripts (e.g. Arabic, CJK, emoji) untouched.
pub fn repair_mojibake(input: &str) -> String {
    if input.is_ascii() {
        return input.to_string();
    }
    let mut bytes = Vec::with_capacity(input.len());
    let mut has_high = false;
    for ch in input.chars() {
        let Some(b) = char_to_win1252_byte(ch) else {
            return input.to_string();
        };
        if b >= 0x80 {
            has_high = true;
        }
        bytes.push(b);
    }
    if !has_high {
        return input.to_string();
    }
    let Ok(repaired) = String::from_utf8(bytes) else {
        return input.to_string();
    };
    if repaired.chars().count() < input.chars().count()
        && !repaired.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
    {
        repaired
    } else {
        input.to_string()
    }
}

fn char_to_win1252_byte(ch: char) -> Option<u8> {
    let code = ch as u32;
    if code <= 0xFF {
        return Some(code as u8);
    }
    let b = match ch {
        '\u{20AC}' => 0x80,
        '\u{201A}' => 0x82,
        '\u{0192}' => 0x83,
        '\u{201E}' => 0x84,
        '\u{2026}' => 0x85,
        '\u{2020}' => 0x86,
        '\u{2021}' => 0x87,
        '\u{02C6}' => 0x88,
        '\u{2030}' => 0x89,
        '\u{0160}' => 0x8A,
        '\u{2039}' => 0x8B,
        '\u{0152}' => 0x8C,
        '\u{017D}' => 0x8E,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201C}' => 0x93,
        '\u{201D}' => 0x94,
        '\u{2022}' => 0x95,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{02DC}' => 0x98,
        '\u{2122}' => 0x99,
        '\u{0161}' => 0x9A,
        '\u{203A}' => 0x9B,
        '\u{0153}' => 0x9C,
        '\u{017E}' => 0x9E,
        '\u{0178}' => 0x9F,
        _ => return None,
    };
    Some(b)
}

fn repair_config_mojibake(cfg: &mut AppConfig) {
    for entry in &mut cfg.entries {
        let fixed = repair_mojibake(&entry.title);
        if fixed != entry.title {
            entry.title = fixed;
        }
    }
}

pub fn load_config_from(path: &Path) -> AppConfig {
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&text) {
            repair_config_mojibake(&mut cfg);
            return cfg;
        }
    }
    // Auto-recover from the last good backup if games.json was corrupted or missing.
    let bak = path.with_extension("json.bak");
    if let Ok(text) = fs::read_to_string(&bak) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&text) {
            repair_config_mojibake(&mut cfg);
            return cfg;
        }
    }
    AppConfig::default()
}

pub fn save_config_to(path: &Path, cfg: &AppConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    let bak = path.with_extension("json.bak");
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    if path.exists() {
        let _ = fs::copy(path, &bak);
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn load_and_migrate_sgdb_key<P, U>(
    cfg_path: &Path,
    key_path: &Path,
    cfg: &mut AppConfig,
    protect: P,
    unprotect: U,
) where
    P: FnOnce(&[u8]) -> Result<Vec<u8>, String>,
    U: FnOnce(&[u8]) -> Option<Vec<u8>>,
{
    let legacy = cfg.steamgriddb_api_key.trim().to_string();
    if !legacy.is_empty() {
        // Move legacy plaintext key out of games.json into the DPAPI secret store
        // and immediately rewrite games.json (which skips serializing the key).
        if save_sgdb_key_to(key_path, &legacy, protect).is_ok() {
            let _ = save_config_to(cfg_path, cfg);
        }
        cfg.steamgriddb_api_key = legacy;
    } else {
        cfg.steamgriddb_api_key = load_sgdb_key_from(key_path, unprotect);
    }
}

pub fn load_config() -> AppConfig {
    let cfg_path = config_path();
    let key_path = sgdb_key_path();
    let mut cfg = load_config_from(&cfg_path);
    load_and_migrate_sgdb_key(
        &cfg_path,
        &key_path,
        &mut cfg,
        |raw| {
            crate::win_utils::dpapi_protect(raw)
                .ok_or_else(|| "Windows DPAPI encryption unavailable".to_string())
        },
        crate::win_utils::dpapi_unprotect,
    );
    cfg
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    save_config_to(&config_path(), cfg)
}

pub fn remove_cached_icon(id: &str) {
    let p = icon_cache_path(id);
    if p.exists() {
        let _ = fs::remove_file(p);
    }
}

pub fn generate_id(seed: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in seed.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash ^= now as u64;
    format!("{hash:016x}")
}

pub fn clean_title(raw: &str) -> String {
    let trimmed = raw.trim();
    let no_ext = trimmed
        .strip_suffix(".lnk")
        .or_else(|| trimmed.strip_suffix(".url"))
        .or_else(|| trimmed.strip_suffix(".exe"))
        .or_else(|| trimmed.strip_suffix(".LNK"))
        .or_else(|| trimmed.strip_suffix(".URL"))
        .or_else(|| trimmed.strip_suffix(".EXE"))
        .unwrap_or(trimmed);
    let cleaned = no_ext
        .replace(" - Shortcut", "")
        .replace('_', " ")
        .trim()
        .to_string();
    if cleaned.is_empty() {
        "Game".to_string()
    } else {
        cleaned
    }
}

pub fn detect_category(title: &str, target: &str) -> EntryCategory {
    let hay = format!("{} {}", title.to_ascii_lowercase(), target.to_ascii_lowercase());
    const LAUNCHER_HINTS: &[&str] = &[
        "steam.exe",
        "epicgameslauncher",
        "epic games",
        "riotclient",
        "riot client",
        "battle.net",
        "battlenet",
        "galaxyclient",
        "gog galaxy",
        "ubisoftconnect",
        "ubisoft connect",
        "eadesktop",
        "ea app",
        "playnite",
        "heroic",
        "prismlauncher",
        "sklauncher",
        "modorganizer",
        "curseforge",
    ];
    if LAUNCHER_HINTS.iter().any(|h| hay.contains(h)) {
        EntryCategory::Launcher
    } else {
        EntryCategory::Game
    }
}

pub fn format_playtime(total_secs: u64) -> String {
    if total_secs < 60 {
        return "0m".to_string();
    }
    if total_secs < 3600 {
        return format!("{}m", total_secs / 60);
    }
    let hours = total_secs as f64 / 3600.0;
    if hours >= 100.0 {
        format!("{:.0}h", hours)
    } else {
        format!("{:.1}h", hours)
    }
}

pub fn format_session_timer(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn format_last_played_lang(
    last_unix: Option<u64>,
    is_running: bool,
    lang: crate::i18n::Language,
) -> String {
    if is_running {
        return crate::i18n::tr(lang, "Playing now", "قيد اللعب الآن");
    }
    let Some(ts) = last_unix else {
        return crate::i18n::tr(lang, "Never played", "لم تُلعب بعد");
    };
    let now = now_unix();
    if now <= ts || now - ts < 60 {
        return crate::i18n::tr(lang, "Just now", "الآن");
    }
    let diff = now - ts;
    if diff < 3600 {
        let m = diff / 60;
        crate::i18n::tr(lang, &format!("{m}m ago"), &format!("قبل {m} د"))
    } else if diff < 86_400 {
        let h = diff / 3600;
        crate::i18n::tr(lang, &format!("{h}h ago"), &format!("قبل {h} س"))
    } else if diff < 172_800 {
        crate::i18n::tr(lang, "Yesterday", "أمس")
    } else if diff < 2_592_000 {
        let d = diff / 86_400;
        crate::i18n::tr(lang, &format!("{d}d ago"), &format!("قبل {d} ي"))
    } else {
        let mo = diff / 2_592_000;
        crate::i18n::tr(lang, &format!("{mo}mo ago"), &format!("قبل {mo} ش"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "prismdeck_test_{label}_{}_{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            let _ = fs::create_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_config() -> AppConfig {
        AppConfig {
            dock_edge: DockEdge::Right,
            glass_theme: GlassTheme::Rose,
            language: crate::i18n::Language::Ar,
            entries: vec![GameEntry {
                id: "abc123".to_string(),
                title: "Test Game".to_string(),
                target: "C:\\Games\\Test.exe".to_string(),
                args: "-novid".to_string(),
                working_dir: Some("C:\\Games".to_string()),
                icon_path: None,
                icon_index: 0,
                category: EntryCategory::Game,
                accent_rgb: [10, 20, 30],
                is_uri: false,
                exe_name: Some("test.exe".to_string()),
                tracked_process: None,
                tag: Some("FPS".to_string()),
                run_as_admin: false,
                high_priority: true,
                save_dir: None,
                auto_close_launcher: None,
                total_play_secs: 3600,
                last_played_unix: Some(1_700_000_000),
                launch_count: 3,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn save_and_load_round_trip() {
        let tmp = TempDir::new("roundtrip");
        let cfg_path = tmp.0.join("games.json");
        let orig = sample_config();
        save_config_to(&cfg_path, &orig).expect("save should succeed");
        let loaded = load_config_from(&cfg_path);
        assert_eq!(loaded.dock_edge, DockEdge::Right);
        assert_eq!(loaded.glass_theme, GlassTheme::Rose);
        assert_eq!(loaded.language, crate::i18n::Language::Ar);
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].title, "Test Game");
        assert_eq!(loaded.entries[0].total_play_secs, 3600);
        assert!(loaded.entries[0].high_priority);
    }

    #[test]
    fn recovers_from_bak_when_main_is_corrupt() {
        let tmp = TempDir::new("bak_corrupt");
        let cfg_path = tmp.0.join("games.json");
        let bak_path = tmp.0.join("games.json.bak");
        let orig = sample_config();
        let json = serde_json::to_string_pretty(&orig).expect("serialize");
        fs::write(&bak_path, json).expect("write bak");
        fs::write(&cfg_path, "{ not valid json !!!").expect("write corrupt");

        let loaded = load_config_from(&cfg_path);
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].id, "abc123");
    }

    #[test]
    fn recovers_from_bak_when_main_is_missing() {
        let tmp = TempDir::new("bak_missing");
        let cfg_path = tmp.0.join("games.json");
        let bak_path = tmp.0.join("games.json.bak");
        let orig = sample_config();
        let json = serde_json::to_string_pretty(&orig).expect("serialize");
        fs::write(&bak_path, json).expect("write bak");

        let loaded = load_config_from(&cfg_path);
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].title, "Test Game");
    }

    #[test]
    fn legacy_key_migrates_and_is_scrubbed_from_games_json() {
        let tmp = TempDir::new("migrate_key");
        let cfg_path = tmp.0.join("games.json");
        let key_path = tmp.0.join("sgdb_key.dpapi");
        let legacy_json = r#"{
  "dock_edge": "Bottom",
  "steamgriddb_api_key": "legacy-secret-123",
  "entries": []
}"#;
        fs::write(&cfg_path, legacy_json).expect("write legacy");

        // Simple deterministic reversible seal for offline unit test
        let seal = |b: &[u8]| -> Result<Vec<u8>, String> { Ok(b.iter().map(|x| x ^ 0x5A).collect()) };
        let unseal = |b: &[u8]| -> Option<Vec<u8>> { Some(b.iter().map(|x| x ^ 0x5A).collect()) };

        let mut cfg = load_config_from(&cfg_path);
        assert_eq!(cfg.steamgriddb_api_key, "legacy-secret-123");
        load_and_migrate_sgdb_key(&cfg_path, &key_path, &mut cfg, seal, unseal);

        assert!(key_path.exists(), "secret file must be created");
        let scrubbed = fs::read_to_string(&cfg_path).expect("read scrubbed games.json");
        assert!(
            !scrubbed.contains("legacy-secret-123"),
            "plaintext API key must be scrubbed from games.json"
        );
        assert!(
            !scrubbed.contains("steamgriddb_api_key"),
            "steamgriddb_api_key field must not be serialized to games.json"
        );

        let mut reloaded = load_config_from(&cfg_path);
        load_and_migrate_sgdb_key(&cfg_path, &key_path, &mut reloaded, seal, unseal);
        assert_eq!(reloaded.steamgriddb_api_key, "legacy-secret-123");
    }

    #[test]
    fn tolerates_unknown_fields_in_games_json() {
        let tmp = TempDir::new("unknown_fields");
        let cfg_path = tmp.0.join("games.json");
        let fixture = r#"{
  "future_flag": true,
  "unknown_object": { "nested": 42 },
  "dock_edge": "Left",
  "entries": [
    {
      "id": "e1",
      "title": "Unknown Proof",
      "target": "C:\\g.exe",
      "some_new_v2_field": "hello"
    }
  ]
}"#;
        fs::write(&cfg_path, fixture).expect("write fixture");
        let loaded = load_config_from(&cfg_path);
        assert_eq!(loaded.dock_edge, DockEdge::Left);
        assert_eq!(loaded.gamepad_summon_mask, DEFAULT_GAMEPAD_SUMMON_MASK);
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].title, "Unknown Proof");
    }

    #[test]
    fn gamepad_summon_mask_round_trips() {
        let tmp = TempDir::new("pad_mask");
        let cfg_path = tmp.0.join("games.json");
        let mut cfg = sample_config();
        cfg.gamepad_summon_mask = 0x0100 | 0x0200; // LB+RB
        save_config_to(&cfg_path, &cfg).expect("save should succeed");
        let loaded = load_config_from(&cfg_path);
        assert_eq!(loaded.gamepad_summon_mask, 0x0300);
    }

    #[test]
    fn repairs_mojibake_without_corrupting_arabic_or_clean_utf8() {
        // Double-encoded UTF-8 cases
        assert_eq!(repair_mojibake("Rocket League\u{00C2}\u{00AE}"), "Rocket League\u{00AE}");
        assert_eq!(repair_mojibake("Game\u{00E2}\u{201E}\u{00A2}"), "Game\u{2122}");
        assert_eq!(repair_mojibake("Pok\u{00C3}\u{00A9}mon"), "Pok\u{00E9}mon");
        // Already-clean UTF-8 and Arabic titles must remain byte-for-byte untouched
        assert_eq!(repair_mojibake("Rocket League\u{00AE}"), "Rocket League\u{00AE}");
        assert_eq!(repair_mojibake("Cyberpunk 2077"), "Cyberpunk 2077");
        assert_eq!(repair_mojibake("لعبة عربية"), "لعبة عربية");
        assert_eq!(repair_mojibake("إضافة GoWR ®"), "إضافة GoWR ®");
    }

    #[test]
    fn dpapi_round_trip_on_windows() {
        let secret = b"sgdb_dpapi_test_key_9876";
        let sealed = crate::win_utils::dpapi_protect(secret).expect("dpapi_protect should work");
        assert_ne!(sealed.as_slice(), secret, "ciphertext must differ from plaintext");
        let opened = crate::win_utils::dpapi_unprotect(&sealed).expect("dpapi_unprotect should work");
        assert_eq!(opened.as_slice(), secret);
    }
}
