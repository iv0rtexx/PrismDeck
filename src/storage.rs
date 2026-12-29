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
    pub total_play_secs: u64,
    #[serde(default)]
    pub last_played_unix: Option<u64>,
    #[serde(default)]
    pub launch_count: u64,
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

    pub fn label(self) -> &'static str {
        match self {
            GlassTheme::Adaptive => "Auto",
            GlassTheme::Aurora => "Aurora",
            GlassTheme::Prism => "Cyan",
            GlassTheme::Violet => "Violet",
            GlassTheme::Rose => "Rose",
            GlassTheme::Emerald => "Mint",
            GlassTheme::Amber => "Gold",
            GlassTheme::Frost => "Frost",
            GlassTheme::Custom => "Custom",
        }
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
    pub capture_backend: CaptureBackend,
    #[serde(default)]
    pub hotkey: HotkeyConfig,
    #[serde(default)]
    pub glass_theme: GlassTheme,
    #[serde(default = "default_custom_hue")]
    pub glass_custom_hue: f32,
    #[serde(default = "default_glass_tint")]
    pub glass_tint: f32,
    #[serde(default = "default_glass_frost")]
    pub glass_frost: f32,
    #[serde(default = "default_collections")]
    pub collections: Vec<String>,
    #[serde(default)]
    pub active_collection: Option<String>,
    #[serde(default)]
    pub steamgriddb_api_key: Option<String>,
    #[serde(default)]
    pub entries: Vec<GameEntry>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            dock_edge: DockEdge::Bottom,
            bottom_anchor: None,
            show_in_streams: true,
            fullscreen_guard: false,
            suppress_hotkey_in_fullscreen: false,
            capture_backend: CaptureBackend::BitBlt,
            hotkey: HotkeyConfig::default(),
            glass_theme: GlassTheme::Adaptive,
            glass_custom_hue: 205.0,
            glass_tint: 0.34,
            glass_frost: 0.78,
            collections: default_collections(),
            active_collection: None,
            steamgriddb_api_key: None,
            entries: Vec::new(),
        }
    }
}

fn default_collections() -> Vec<String> {
    vec![
        "Competitive".to_string(),
        "Co-op".to_string(),
        "Singleplayer".to_string(),
    ]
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
                            if fs::rename(&src, &dst).is_err() {
                                if fs::copy(&src, &dst).is_ok() {
                                    let _ = fs::remove_file(&src);
                                }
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

pub fn load_config() -> AppConfig {
    let path = config_path();
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<AppConfig>(&text) {
            return cfg;
        }
    }
    // Auto-recover from the last good backup if games.json was corrupted.
    let bak = path.with_extension("json.bak");
    if let Ok(text) = fs::read_to_string(&bak) {
        if let Ok(cfg) = serde_json::from_str::<AppConfig>(&text) {
            return cfg;
        }
    }
    AppConfig::default()
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    let tmp = path.with_extension("json.tmp");
    let bak = path.with_extension("json.bak");
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    if path.exists() {
        let _ = fs::copy(&path, &bak);
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path).map_err(|e| e.to_string())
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

pub fn format_last_played(last_unix: Option<u64>, is_running: bool) -> String {
    if is_running {
        return "Playing now".to_string();
    }
    let Some(ts) = last_unix else {
        return "Never played".to_string();
    };
    let now = now_unix();
    if now <= ts {
        return "Just now".to_string();
    }
    let diff = now - ts;
    if diff < 60 {
        "Just now".to_string()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else if diff < 172_800 {
        "Yesterday".to_string()
    } else if diff < 2_592_000 {
        format!("{}d ago", diff / 86_400)
    } else {
        format!("{}mo ago", diff / 2_592_000)
    }
}
