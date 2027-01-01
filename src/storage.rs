use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EntryCategory {
    #[default]
    #[serde(alias = "game")]
    Game,
    #[serde(alias = "launcher")]
    Launcher,
    #[serde(alias = "app")]
    App,
    #[serde(alias = "folder")]
    Folder,
    #[serde(alias = "file")]
    File,
    #[serde(alias = "url")]
    Url,
    #[serde(alias = "stack")]
    Stack,
    #[serde(alias = "separator")]
    Separator,
}

impl EntryCategory {
    pub fn is_game(self) -> bool {
        self == Self::Game
    }

    pub fn is_executable(self) -> bool {
        matches!(self, Self::Game | Self::Launcher | Self::App)
    }

    pub fn is_utility(self) -> bool {
        matches!(
            self,
            Self::Launcher | Self::App | Self::Folder | Self::File | Self::Url | Self::Stack
        )
    }

    pub fn is_stack(self) -> bool {
        self == Self::Stack
    }

    pub fn is_separator(self) -> bool {
        self == Self::Separator
    }

    pub fn label(self, lang: crate::i18n::Language) -> String {
        use crate::i18n::tr;
        match self {
            Self::Game => tr(lang, "Game", "لعبة"),
            Self::Launcher => tr(lang, "Launcher", "مشغّل"),
            Self::App => tr(lang, "App", "تطبيق"),
            Self::Folder => tr(lang, "Folder", "مجلد"),
            Self::File => tr(lang, "File", "ملف"),
            Self::Url => tr(lang, "URL", "رابط"),
            Self::Stack => tr(lang, "Stack", "مجموعة"),
            Self::Separator => tr(lang, "Separator", "فاصل"),
        }
    }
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
    pub notes: String,
    #[serde(default)]
    pub run_as_admin: bool,
    #[serde(default)]
    pub high_priority: bool,
    #[serde(default)]
    pub allow_multi_instance: bool,
    #[serde(default)]
    pub save_dir: Option<String>,
    #[serde(default)]
    pub auto_close_launcher: Option<String>,
    #[serde(default)]
    pub total_play_secs: u64,
    #[serde(default)]
    pub last_played_unix: Option<u64>,
    #[serde(default)]
    pub launch_count: u64,
    #[serde(default)]
    pub stack_items: Vec<GameEntry>,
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
pub enum GlassTheme {
    #[default]
    Adaptive,
    Aurora,
    Nebula,
    Sunset,
    Oceanic,
    Sakura,
    Prism,
    Violet,
    Rose,
    Emerald,
    Amber,
    Frost,
    Custom,
}

impl GlassTheme {
    pub fn flow_mode(self) -> f32 {
        match self {
            GlassTheme::Aurora => 1.0,
            GlassTheme::Nebula => 2.0,
            GlassTheme::Sunset => 3.0,
            GlassTheme::Oceanic => 4.0,
            GlassTheme::Sakura => 5.0,
            _ => 0.0,
        }
    }

    pub fn is_flowing(self) -> bool {
        self.flow_mode() > 0.5
    }

    pub fn label_for(self, lang: crate::i18n::Language) -> String {
        let (en, ar) = match self {
            GlassTheme::Adaptive => ("Auto", "تلقائي"),
            GlassTheme::Aurora => ("Aurora", "أورورا"),
            GlassTheme::Nebula => ("Nebula", "سديم"),
            GlassTheme::Sunset => ("Sunset", "غروب"),
            GlassTheme::Oceanic => ("Ocean", "محيط"),
            GlassTheme::Sakura => ("Sakura", "ساكورا"),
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
            GlassTheme::Nebula => [0.58, 0.34, 0.98],
            GlassTheme::Sunset => [0.98, 0.44, 0.36],
            GlassTheme::Oceanic => [0.08, 0.72, 0.80],
            GlassTheme::Sakura => [0.92, 0.46, 0.70],
            GlassTheme::Prism => [0.14, 0.68, 0.98],
            GlassTheme::Violet => [0.56, 0.34, 0.98],
            GlassTheme::Rose => [0.96, 0.36, 0.62],
            GlassTheme::Emerald => [0.14, 0.82, 0.60],
            GlassTheme::Amber => [0.98, 0.68, 0.18],
            GlassTheme::Frost => [0.54, 0.62, 0.72],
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
        // Skip generic "launcher.exe" so unrelated programs are never force-closed.
        None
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ScrollAnimStyle {
    #[default]
    SmoothGlide,
    SpringBounce,
    WaveMagnify,
    CarouselFocus,
    InstantSnap,
}

impl ScrollAnimStyle {
    pub const ALL: [Self; 5] = [
        Self::SmoothGlide,
        Self::SpringBounce,
        Self::WaveMagnify,
        Self::CarouselFocus,
        Self::InstantSnap,
    ];

    pub fn label(self, lang: crate::i18n::Language) -> String {
        use crate::i18n::tr;
        match self {
            Self::SmoothGlide => tr(lang, "Smooth Glide", "انزلاق سلس"),
            Self::SpringBounce => tr(lang, "Spring Bounce", "ارتداد مرن"),
            Self::WaveMagnify => tr(lang, "Wave Magnify", "موجة تكبير"),
            Self::CarouselFocus => tr(lang, "Carousel Focus", "تركيز دائري"),
            Self::InstantSnap => tr(lang, "Instant Snap", "فوري"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppearanceConfig {
    #[serde(default = "default_icon_size")]
    pub icon_size: f32,
    #[serde(default = "default_icon_gap")]
    pub icon_gap: f32,
    #[serde(default = "default_dock_padding")]
    pub dock_padding: f32,
    #[serde(default = "default_dock_corner_radius")]
    pub dock_corner_radius: f32,
    #[serde(default = "default_dock_edge_offset")]
    pub dock_edge_offset: f32,
    #[serde(default = "default_hover_scale")]
    pub hover_scale: f32,
    #[serde(default = "default_hover_smoothness")]
    pub hover_smoothness: f32,
    #[serde(default = "default_glass_opacity")]
    pub glass_opacity: f32,
    #[serde(default)]
    pub glass_tint_hex: String,
    #[serde(default = "default_rim_glow_intensity")]
    pub rim_glow_intensity: f32,
    #[serde(default = "default_rim_border_thickness")]
    pub rim_border_thickness: f32,
    #[serde(default)]
    pub rim_glow_hex: String,
    #[serde(default = "default_shadow_strength")]
    pub shadow_strength: f32,
    #[serde(default)]
    pub accent_hex: String,
    #[serde(default)]
    pub label_color_hex: String,
    #[serde(default = "default_label_scale")]
    pub label_scale: f32,
    #[serde(default = "default_true")]
    pub show_tooltips: bool,
    #[serde(default = "default_separator_opacity")]
    pub separator_opacity: f32,
    #[serde(default)]
    pub scroll_anim: ScrollAnimStyle,
}

fn default_icon_size() -> f32 { 46.0 }
fn default_icon_gap() -> f32 { 12.0 }
fn default_dock_padding() -> f32 { 18.0 }
fn default_dock_corner_radius() -> f32 { 28.0 }
fn default_dock_edge_offset() -> f32 { 14.0 }
fn default_hover_scale() -> f32 { 1.36 }
fn default_hover_smoothness() -> f32 { 1.0 }
fn default_glass_opacity() -> f32 { 1.0 }
fn default_rim_glow_intensity() -> f32 { 1.0 }
fn default_rim_border_thickness() -> f32 { 1.0 }
fn default_shadow_strength() -> f32 { 1.0 }
fn default_label_scale() -> f32 { 1.0 }
fn default_separator_opacity() -> f32 { 0.45 }

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            icon_size: default_icon_size(),
            icon_gap: default_icon_gap(),
            dock_padding: default_dock_padding(),
            dock_corner_radius: default_dock_corner_radius(),
            dock_edge_offset: default_dock_edge_offset(),
            hover_scale: default_hover_scale(),
            hover_smoothness: default_hover_smoothness(),
            glass_opacity: default_glass_opacity(),
            glass_tint_hex: String::new(),
            rim_glow_intensity: default_rim_glow_intensity(),
            rim_border_thickness: default_rim_border_thickness(),
            rim_glow_hex: String::new(),
            shadow_strength: default_shadow_strength(),
            accent_hex: String::new(),
            label_color_hex: String::new(),
            label_scale: default_label_scale(),
            show_tooltips: true,
            separator_opacity: default_separator_opacity(),
            scroll_anim: ScrollAnimStyle::SmoothGlide,
        }
    }
}

impl AppearanceConfig {
    /// Clamps every numeric parameter to safe ranges so the dock can never become
    /// invisible or unclickable at 100/125/150% DPI.
    pub fn clamp_safe(&mut self) {
        self.icon_size = self.icon_size.clamp(32.0, 62.0);
        self.icon_gap = self.icon_gap.clamp(4.0, 26.0);
        self.dock_padding = self.dock_padding.clamp(8.0, 32.0);
        self.dock_corner_radius = self.dock_corner_radius.clamp(10.0, 38.0);
        self.dock_edge_offset = self.dock_edge_offset.clamp(4.0, 48.0);
        self.hover_scale = self.hover_scale.clamp(1.0, 1.55);
        self.hover_smoothness = self.hover_smoothness.clamp(0.4, 2.0);
        self.glass_opacity = self.glass_opacity.clamp(0.35, 1.0);
        self.rim_glow_intensity = self.rim_glow_intensity.clamp(0.0, 2.0);
        self.rim_border_thickness = self.rim_border_thickness.clamp(0.0, 3.0);
        self.shadow_strength = self.shadow_strength.clamp(0.0, 2.0);
        self.label_scale = self.label_scale.clamp(0.75, 1.4);
        self.separator_opacity = self.separator_opacity.clamp(0.1, 1.0);
    }
}

/// Parses `#RRGGBB` or `RRGGBB` hex color strings into `[r, g, b]`.
pub fn parse_hex_rgb(raw: &str) -> Option<[u8; 3]> {
    let s = raw.trim().trim_start_matches('#');
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DockProfile {
    pub name: String,
    #[serde(default)]
    pub entry_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AmbientHideMode {
    /// Stays visible as a slim, music-reactive glass pill at the anchored screen edge.
    #[default]
    EdgePill,
    /// Completely hides the OS window (`SW_HIDE`, literal `0.00%` idle GPU).
    FullyHidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AmbientPillPlacement {
    /// Sits flush against the anchored desktop edge (0px floating gap).
    #[default]
    Flush,
    /// Floats calmly slightly above/away from the edge.
    Floating,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AmbientPillTrigger {
    /// Only reveals the dock when hovering directly on the ambient pill itself.
    #[default]
    PillOnly,
    /// Reveals the dock when hovering anywhere along the anchored screen edge.
    FullEdge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AmbientPillShow {
    /// Always tucked calmly along the edge whenever the dock is hidden.
    #[default]
    Always,
    /// Appears only while music/audio is playing (0% GPU when silent).
    MusicOnly,
    /// Stays completely invisible until the cursor approaches the center pill spot.
    HoverSpot,
}

/// Color palette for Music-Reactive Light on both the dock bezel and Ambient Edge Pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AudioColorMode {
    #[default]
    Prism,
    NeonCyber,
    Sunset,
    Emerald,
    Ice,
    Custom,
}

impl AudioColorMode {
    pub const ALL: &'static [AudioColorMode] = &[
        AudioColorMode::Prism,
        AudioColorMode::NeonCyber,
        AudioColorMode::Sunset,
        AudioColorMode::Emerald,
        AudioColorMode::Ice,
        AudioColorMode::Custom,
    ];

    pub fn label(self, is_ar: bool) -> &'static str {
        match (self, is_ar) {
            (AudioColorMode::Prism, false) => "Prism",
            (AudioColorMode::Prism, true) => "منشور",
            (AudioColorMode::NeonCyber, false) => "Cyber",
            (AudioColorMode::NeonCyber, true) => "سايبر",
            (AudioColorMode::Sunset, false) => "Sunset",
            (AudioColorMode::Sunset, true) => "غروب",
            (AudioColorMode::Emerald, false) => "Emerald",
            (AudioColorMode::Emerald, true) => "زمرد",
            (AudioColorMode::Ice, false) => "Ice",
            (AudioColorMode::Ice, true) => "جليد",
            (AudioColorMode::Custom, false) => "Custom",
            (AudioColorMode::Custom, true) => "مخصص",
        }
    }

    /// Returns `(color_a, color_b, use_custom_palette)` in normalized `[0..1]` RGB.
    pub fn palette_rgb(self, custom_hex: &str) -> ([f32; 3], [f32; 3], bool) {
        match self {
            AudioColorMode::Prism => ([0.22, 0.74, 0.98], [0.91, 0.47, 0.98], false),
            AudioColorMode::NeonCyber => ([0.00, 0.94, 1.00], [1.00, 0.16, 0.52], true),
            AudioColorMode::Sunset => ([1.00, 0.54, 0.00], [0.92, 0.18, 0.44], true),
            AudioColorMode::Emerald => ([0.06, 0.96, 0.63], [0.00, 0.76, 1.00], true),
            AudioColorMode::Ice => ([0.88, 0.95, 1.00], [0.22, 0.74, 0.98], true),
            AudioColorMode::Custom => {
                let [r, g, b] = parse_hex_rgb(custom_hex).unwrap_or([56, 189, 248]);
                let a = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0];
                let b_col = [
                    (a[0] * 0.65 + 0.35).clamp(0.0, 1.0),
                    (a[1] * 0.65 + 0.35).clamp(0.0, 1.0),
                    (a[2] * 0.65 + 0.35).clamp(0.0, 1.0),
                ];
                (a, b_col, true)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum IconHoverEffect {
    #[default]
    Bar,
    Glow,
    Ring,
    Frame,
    Prism,
}

impl IconHoverEffect {
    pub const ALL: [IconHoverEffect; 5] = [
        IconHoverEffect::Bar,
        IconHoverEffect::Glow,
        IconHoverEffect::Ring,
        IconHoverEffect::Frame,
        IconHoverEffect::Prism,
    ];

    pub fn label(self) -> &'static str {
        match self {
            IconHoverEffect::Bar => "Bar",
            IconHoverEffect::Glow => "Glow",
            IconHoverEffect::Ring => "Ring",
            IconHoverEffect::Frame => "Frame",
            IconHoverEffect::Prism => "Prism",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NotchShape {
    /// Hardware-style flush attached cutout (`nw=0, ne=0, sw=24, se=24`).
    #[default]
    Attached,
    /// Detached floating capsule pill (`y=8px`, all 4 corners rounded `26px`).
    Island,
    /// Wide low-profile top glass bar (`16px` bottom corners).
    Bar,
}

impl NotchShape {
    pub const ALL: [NotchShape; 3] = [NotchShape::Attached, NotchShape::Island, NotchShape::Bar];

    pub fn label(self, is_ar: bool) -> &'static str {
        match (self, is_ar) {
            (NotchShape::Attached, false) => "Notch",
            (NotchShape::Attached, true) => "نوتش",
            (NotchShape::Island, false) => "Island",
            (NotchShape::Island, true) => "جزيرة",
            (NotchShape::Bar, false) => "Bar",
            (NotchShape::Bar, true) => "شريط",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NotchTheme {
    /// PrismDeck signature: translucent slate + cyan/violet optical refraction.
    #[default]
    PrismGlass,
    /// Dark smoked obsidian glass + crisp ice specular rim.
    Obsidian,
    /// Deep forest-teal translucent glass (moody green refraction).
    EmeraldMist,
    /// Warm rose-crimson frosted glass.
    RoseSunset,
    /// Warm espresso-amber glowing glass.
    AmberSmoke,
    /// Cosmic indigo + orchid inner light.
    VioletNebula,
    /// Bright daylight frosted glass with dark crisp ink.
    CrystalFrost,
    /// Animated slow-shifting iridescent glass sheen.
    Aurora,
    /// Deep cobalt-to-aqua ocean glass.
    Ocean,
    /// Soft blush-to-lavender sakura glass.
    Sakura,
    /// Vivid cyber lime-to-teal glass.
    Cyber,
    /// User-picked custom color tint + accent (configured live inside Notch Studio).
    Custom,
}

impl NotchTheme {
    pub const ALL: [NotchTheme; 12] = [
        NotchTheme::PrismGlass,
        NotchTheme::Obsidian,
        NotchTheme::EmeraldMist,
        NotchTheme::RoseSunset,
        NotchTheme::AmberSmoke,
        NotchTheme::VioletNebula,
        NotchTheme::CrystalFrost,
        NotchTheme::Aurora,
        NotchTheme::Ocean,
        NotchTheme::Sakura,
        NotchTheme::Cyber,
        NotchTheme::Custom,
    ];

    pub fn label(self, is_ar: bool) -> &'static str {
        match (self, is_ar) {
            (NotchTheme::PrismGlass, false) => "Prism",
            (NotchTheme::PrismGlass, true) => "بريزم",
            (NotchTheme::Obsidian, false) => "Carbon",
            (NotchTheme::Obsidian, true) => "كربون",
            (NotchTheme::EmeraldMist, false) => "Emerald",
            (NotchTheme::EmeraldMist, true) => "زمرد",
            (NotchTheme::RoseSunset, false) => "Rose",
            (NotchTheme::RoseSunset, true) => "وردي",
            (NotchTheme::AmberSmoke, false) => "Amber",
            (NotchTheme::AmberSmoke, true) => "عنبر",
            (NotchTheme::VioletNebula, false) => "Violet",
            (NotchTheme::VioletNebula, true) => "بنفسجي",
            (NotchTheme::CrystalFrost, false) => "Pearl",
            (NotchTheme::CrystalFrost, true) => "لؤلؤي",
            (NotchTheme::Aurora, false) => "Aurora",
            (NotchTheme::Aurora, true) => "شفق",
            (NotchTheme::Ocean, false) => "Ocean",
            (NotchTheme::Ocean, true) => "محيط",
            (NotchTheme::Sakura, false) => "Sakura",
            (NotchTheme::Sakura, true) => "ساكورا",
            (NotchTheme::Cyber, false) => "Cyber",
            (NotchTheme::Cyber, true) => "سايبر",
            (NotchTheme::Custom, false) => "Custom",
            (NotchTheme::Custom, true) => "مخصص",
        }
    }

    /// Returns `(tint_rgb, glow_rgb, accent_rgb, rim_rgb, fill_alpha, is_light)`.
    pub fn palette(self) -> ([u8; 3], [u8; 3], [u8; 3], [u8; 3], u8, bool) {
        match self {
            NotchTheme::PrismGlass => ([12, 22, 44], [56, 189, 248], [56, 189, 248], [196, 234, 255], 188, false),
            NotchTheme::Obsidian => ([13, 18, 30], [100, 148, 200], [147, 197, 253], [219, 234, 254], 196, false),
            NotchTheme::EmeraldMist => ([9, 34, 30], [52, 211, 153], [52, 211, 153], [178, 248, 218], 188, false),
            NotchTheme::RoseSunset => ([42, 14, 28], [251, 113, 133], [251, 113, 133], [254, 210, 220], 188, false),
            NotchTheme::AmberSmoke => ([40, 24, 12], [251, 191, 36], [251, 191, 36], [254, 234, 160], 188, false),
            NotchTheme::VioletNebula => ([24, 14, 50], [192, 132, 252], [192, 132, 252], [234, 216, 255], 188, false),
            NotchTheme::CrystalFrost => ([118, 134, 158], [108, 156, 206], [37, 99, 235], [178, 194, 218], 204, true),
            NotchTheme::Aurora => ([12, 20, 38], [94, 234, 212], [129, 140, 248], [224, 242, 254], 182, false),
            NotchTheme::Ocean => ([8, 28, 56], [14, 165, 233], [45, 212, 191], [186, 230, 253], 188, false),
            NotchTheme::Sakura => ([48, 22, 42], [244, 114, 182], [249, 168, 212], [252, 231, 243], 186, false),
            NotchTheme::Cyber => ([10, 30, 28], [163, 230, 53], [45, 212, 191], [217, 249, 157], 188, false),
            NotchTheme::Custom => ([14, 22, 38], [56, 189, 248], [56, 189, 248], [210, 232, 255], 188, false),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TodoItem {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub done: bool,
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
    pub native_dwm_backdrop: bool,
    #[serde(default)]
    pub smart_monitor_summon: bool,
    #[serde(default)]
    pub auto_hide_edge: bool,
    #[serde(default = "default_auto_hide_delay_ms")]
    pub auto_hide_delay_ms: u32,
    #[serde(default)]
    pub ambient_hide_mode: AmbientHideMode,
    #[serde(default)]
    pub ambient_pill_placement: AmbientPillPlacement,
    #[serde(default)]
    pub ambient_pill_trigger: AmbientPillTrigger,
    #[serde(default = "default_ambient_trigger_half_px")]
    pub ambient_trigger_half_px: u32,
    #[serde(default)]
    pub ambient_pill_show: AmbientPillShow,
    #[serde(default = "default_true")]
    pub audio_reactive: bool,
    #[serde(default = "default_audio_reactive_intensity")]
    pub audio_reactive_intensity: f32,
    #[serde(default = "default_audio_reactive_sensitivity")]
    pub audio_reactive_sensitivity: f32,
    #[serde(default)]
    pub audio_color_mode: AudioColorMode,
    #[serde(default = "default_audio_custom_hex")]
    pub audio_color_custom_hex: String,
    #[serde(default = "default_true")]
    pub auto_game_mode: bool,
    #[serde(default = "default_true")]
    pub suppress_edge_in_fullscreen: bool,
    #[serde(default)]
    pub discord_rpc_enabled: bool,
    #[serde(default)]
    pub discord_client_id: String,
    #[serde(default)]
    pub appearance: AppearanceConfig,
    #[serde(default)]
    pub tiles: crate::tiles::GlassTilesConfig,
    #[serde(default)]
    pub sounds: crate::sound_cues::SoundCueConfig,
    #[serde(default)]
    pub auto_detect_games: bool,
    #[serde(default)]
    pub ignored_detected_paths: Vec<String>,
    #[serde(default)]
    pub glass_presets: Vec<GlassPreset>,
    #[serde(default)]
    pub daily_play_secs: std::collections::HashMap<String, u64>,
    #[serde(default)]
    pub hotkey: HotkeyConfig,
    #[serde(default)]
    pub sort_order: SortOrder,
    #[serde(default = "default_gamepad_summon_mask")]
    pub gamepad_summon_mask: u16,
    #[serde(default = "default_hold_reorder_secs")]
    pub hold_reorder_secs: f32,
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
    pub profiles: Vec<DockProfile>,
    #[serde(default)]
    pub active_profile: String,
    #[serde(default)]
    pub active_look_id: Option<String>,
    #[serde(default = "default_true")]
    pub apply_look_wallpaper: bool,
    #[serde(default)]
    pub original_wallpaper_path: Option<String>,
    #[serde(default)]
    pub dot_matrix_clock: bool,
    #[serde(default)]
    pub icon_hover_effect: IconHoverEffect,
    #[serde(default)]
    pub show_companion: bool,
    #[serde(default = "default_true")]
    pub notch_enabled: bool,
    #[serde(default)]
    pub reduced_motion: bool,
    #[serde(default = "default_true")]
    pub notch_lyrics_enabled: bool,
    #[serde(default)]
    pub notch_shape: NotchShape,
    #[serde(default)]
    pub notch_theme: NotchTheme,
    #[serde(default = "default_notch_custom_hex")]
    pub notch_custom_hex: String,
    #[serde(default)]
    pub notch_24h_clock: bool,
    #[serde(default)]
    pub notch_stealth: bool,
    #[serde(default)]
    pub notch_click_to_open: bool,
    #[serde(default = "default_notch_unit_one")]
    pub notch_flow_mode: u8,
    #[serde(default = "default_notch_unit_one")]
    pub notch_glass_density: u8,
    #[serde(default = "default_true")]
    pub notch_hide_in_games: bool,
    #[serde(default)]
    pub todos_by_profile: std::collections::HashMap<String, Vec<TodoItem>>,
    #[serde(default)]
    pub entries: Vec<GameEntry>,
}

impl AppConfig {
    pub fn ensure_profiles_initialized(&mut self) {
        if self.profiles.is_empty() {
            let ids: Vec<String> = self.entries.iter().map(|e| e.id.clone()).collect();
            self.profiles.push(DockProfile {
                name: "Gaming".to_string(),
                entry_ids: ids,
            });
            self.active_profile = "Gaming".to_string();
            return;
        }
        // Keep only IDs that still exist in entries
        let valid: std::collections::HashSet<&str> =
            self.entries.iter().map(|e| e.id.as_str()).collect();
        for p in &mut self.profiles {
            p.entry_ids.retain(|id| valid.contains(id.as_str()));
        }
        if !self
            .profiles
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(&self.active_profile))
        {
            self.active_profile = self.profiles[0].name.clone();
        }
        // If only a single default profile exists, ensure any unreferenced entries appear in it
        if self.profiles.len() == 1 {
            let p = &mut self.profiles[0];
            for e in &self.entries {
                if !p.entry_ids.contains(&e.id) {
                    p.entry_ids.push(e.id.clone());
                }
            }
        }
    }

    pub fn active_profile_contains(&self, entry_id: &str) -> bool {
        if self.profiles.len() <= 1 {
            return true;
        }
        self.profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(&self.active_profile))
            .map(|p| p.entry_ids.iter().any(|id| id == entry_id))
            .unwrap_or(true)
    }

    pub fn add_entry_to_active_profile(&mut self, entry_id: &str) {
        self.ensure_profiles_initialized();
        if let Some(p) = self
            .profiles
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&self.active_profile))
        {
            if !p.entry_ids.iter().any(|id| id == entry_id) {
                p.entry_ids.push(entry_id.to_string());
            }
        }
    }

    pub fn toggle_entry_in_active_profile(&mut self, entry_id: &str) {
        self.ensure_profiles_initialized();
        if let Some(p) = self
            .profiles
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&self.active_profile))
        {
            if let Some(pos) = p.entry_ids.iter().position(|id| id == entry_id) {
                p.entry_ids.remove(pos);
            } else {
                p.entry_ids.push(entry_id.to_string());
            }
        }
    }

    pub fn create_profile(&mut self, raw_name: &str, seed_all: bool) -> bool {
        let name = raw_name.trim();
        if name.is_empty() || name.len() > 28 {
            return false;
        }
        self.ensure_profiles_initialized();
        if self.profiles.iter().any(|p| p.name.eq_ignore_ascii_case(name)) {
            return false;
        }
        let entry_ids = if seed_all {
            self.entries.iter().map(|e| e.id.clone()).collect()
        } else {
            Vec::new()
        };
        self.profiles.push(DockProfile {
            name: name.to_string(),
            entry_ids,
        });
        self.active_profile = name.to_string();
        true
    }

    pub fn switch_profile(&mut self, name: &str) -> bool {
        self.ensure_profiles_initialized();
        if let Some(found) = self
            .profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
        {
            self.active_profile = found.name.clone();
            true
        } else {
            false
        }
    }

    pub fn cycle_profile(&mut self, forward: bool) -> Option<String> {
        self.ensure_profiles_initialized();
        if self.profiles.len() < 2 {
            return None;
        }
        let cur = self
            .profiles
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(&self.active_profile))
            .unwrap_or(0);
        let next = if forward {
            (cur + 1) % self.profiles.len()
        } else {
            (cur + self.profiles.len() - 1) % self.profiles.len()
        };
        self.active_profile = self.profiles[next].name.clone();
        Some(self.active_profile.clone())
    }

    pub fn delete_profile(&mut self, name: &str) -> bool {
        self.ensure_profiles_initialized();
        if self.profiles.len() <= 1 {
            return false;
        }
        let before = self.profiles.len();
        self.profiles.retain(|p| !p.name.eq_ignore_ascii_case(name));
        if self.profiles.len() < before {
            self.ensure_profiles_initialized();
            true
        } else {
            false
        }
    }

    pub fn move_entry_into_stack(&mut self, entry_id: &str, stack_id: &str) -> bool {
        if entry_id == stack_id {
            return false;
        }
        let Some(src_idx) = self.entries.iter().position(|e| e.id == entry_id) else {
            return false;
        };
        if self.entries[src_idx].category.is_stack() || self.entries[src_idx].category.is_separator()
        {
            return false;
        }
        if !self
            .entries
            .iter()
            .any(|e| e.id == stack_id && e.category.is_stack())
        {
            return false;
        }
        let item = self.entries.remove(src_idx);
        for p in &mut self.profiles {
            p.entry_ids.retain(|id| id != entry_id);
        }
        if let Some(stack) = self
            .entries
            .iter_mut()
            .find(|e| e.id == stack_id && e.category.is_stack())
        {
            stack.stack_items.push(item);
            return true;
        }
        false
    }

    pub fn pop_entry_from_stack(&mut self, stack_id: &str, item_id: &str) -> bool {
        let popped = self
            .entries
            .iter_mut()
            .find(|e| e.id == stack_id && e.category.is_stack())
            .and_then(|stack| {
                stack
                    .stack_items
                    .iter()
                    .position(|x| x.id == item_id)
                    .map(|idx| stack.stack_items.remove(idx))
            });
        let Some(item) = popped else {
            return false;
        };
        let id = item.id.clone();
        self.entries.push(item);
        self.add_entry_to_active_profile(&id);
        true
    }

    pub fn reorder_stack_item(&mut self, stack_id: &str, item_id: &str, dir: isize) -> bool {
        let Some(stack) = self
            .entries
            .iter_mut()
            .find(|e| e.id == stack_id && e.category.is_stack())
        else {
            return false;
        };
        let Some(pos) = stack.stack_items.iter().position(|x| x.id == item_id) else {
            return false;
        };
        let target = pos as isize + dir;
        if target < 0 || target >= stack.stack_items.len() as isize {
            return false;
        }
        stack.stack_items.swap(pos, target as usize);
        true
    }

    pub fn reset_appearance_defaults(&mut self) {
        self.glass_theme = GlassTheme::Adaptive;
        self.glass_custom_hue = default_custom_hue();
        self.glass_tint = default_glass_tint();
        self.glass_frost = default_glass_frost();
        self.appearance = AppearanceConfig::default();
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
            native_dwm_backdrop: false,
            smart_monitor_summon: false,
            auto_hide_edge: false,
            auto_hide_delay_ms: default_auto_hide_delay_ms(),
            ambient_hide_mode: AmbientHideMode::EdgePill,
            ambient_pill_placement: AmbientPillPlacement::Flush,
            ambient_pill_trigger: AmbientPillTrigger::PillOnly,
            ambient_trigger_half_px: default_ambient_trigger_half_px(),
            ambient_pill_show: AmbientPillShow::Always,
            audio_reactive: true,
            audio_reactive_intensity: default_audio_reactive_intensity(),
            audio_reactive_sensitivity: default_audio_reactive_sensitivity(),
            audio_color_mode: AudioColorMode::Prism,
            audio_color_custom_hex: default_audio_custom_hex(),
            auto_game_mode: true,
            suppress_edge_in_fullscreen: true,
            discord_rpc_enabled: false,
            discord_client_id: String::new(),
            appearance: AppearanceConfig::default(),
            tiles: crate::tiles::GlassTilesConfig::default(),
            sounds: crate::sound_cues::SoundCueConfig::default(),
            auto_detect_games: false,
            ignored_detected_paths: Vec::new(),
            glass_presets: Vec::new(),
            daily_play_secs: std::collections::HashMap::new(),
            hotkey: HotkeyConfig::default(),
            sort_order: SortOrder::Custom,
            gamepad_summon_mask: DEFAULT_GAMEPAD_SUMMON_MASK,
            hold_reorder_secs: default_hold_reorder_secs(),
            glass_theme: GlassTheme::Adaptive,
            glass_custom_hue: 205.0,
            glass_tint: 0.34,
            glass_frost: 0.78,
            language: crate::i18n::Language::En,
            steamgriddb_api_key: String::new(),
            collections: default_collections(),
            active_collection: None,
            profiles: Vec::new(),
            active_profile: "Gaming".to_string(),
            active_look_id: None,
            apply_look_wallpaper: false,
            original_wallpaper_path: None,
            dot_matrix_clock: false,
            icon_hover_effect: IconHoverEffect::Bar,
            show_companion: false,
            notch_enabled: true,
            reduced_motion: false,
            notch_lyrics_enabled: true,
            notch_shape: NotchShape::Attached,
            notch_theme: NotchTheme::PrismGlass,
            notch_custom_hex: default_notch_custom_hex(),
            notch_24h_clock: false,
            notch_stealth: false,
            notch_click_to_open: false,
            notch_flow_mode: 1,
            notch_glass_density: 1,
            notch_hide_in_games: true,
            todos_by_profile: std::collections::HashMap::new(),
            entries: Vec::new(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_notch_custom_hex() -> String {
    "#38BDF8".to_string()
}

fn default_notch_unit_one() -> u8 {
    1
}

fn default_ambient_trigger_half_px() -> u32 {
    92
}

fn default_auto_hide_delay_ms() -> u32 {
    250
}

fn default_audio_reactive_intensity() -> f32 {
    1.0
}

fn default_audio_reactive_sensitivity() -> f32 {
    1.25
}

fn default_audio_custom_hex() -> String {
    "#38BDF8".to_string()
}

fn default_hold_reorder_secs() -> f32 {
    2.0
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

/// Permanent config path under `%LOCALAPPDATA%\PrismDeck\games.json` so downloading
/// a new release folder preserves every game, app, profile, stack, stat, and setting!
pub fn config_path() -> PathBuf {
    app_local_data_dir().join("games.json")
}

/// Non-destructively copies a user's richest existing `games.json` (most entries, tie-broken
/// by newest timestamp) from beside the executable or sibling `PrismDeck*` folders into
/// `%LOCALAPPDATA%\PrismDeck\games.json` whenever the permanent file is missing OR empty (0 entries)!
fn migrate_legacy_games_json_if_needed(dst: &Path) {
    let existing_count = if dst.exists() {
        fs::read_to_string(dst)
            .ok()
            .and_then(|t| serde_json::from_str::<AppConfig>(t.trim_start_matches('\u{feff}')).ok())
            .map(|c| c.entries.len())
            .unwrap_or(0)
    } else {
        0
    };
    if dst.exists() && existing_count > 0 {
        return;
    }

    let mut best: Option<(usize, std::time::SystemTime, PathBuf)> = None;
    let mut consider = |candidate: PathBuf| {
        if candidate == dst || !candidate.is_file() {
            return;
        }
        let Ok(raw) = fs::read_to_string(&candidate) else { return };
        let Ok(parsed) = serde_json::from_str::<AppConfig>(raw.trim_start_matches('\u{feff}')) else { return };
        let count = parsed.entries.len();
        if count == 0 && dst.exists() {
            return;
        }
        let mtime = fs::metadata(&candidate)
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        let replace = best
            .as_ref()
            .map(|(bc, bt, _)| count > *bc || (count == *bc && mtime > *bt))
            .unwrap_or(true);
        if replace {
            best = Some((count, mtime, candidate));
        }
    };

    let exe = exe_dir();
    consider(exe.join("games.json"));
    consider(exe.join("games.json.bak"));
    if let Some(parent) = exe.parent() {
        if let Ok(read) = fs::read_dir(parent) {
            for ent in read.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if name.starts_with("prismdeck") {
                        consider(p.join("games.json"));
                    }
                }
            }
        }
    }

    if let Some((_, _, src)) = best {
        if let Some(parent) = dst.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if dst.exists() {
            let _ = fs::copy(dst, dst.with_extension("json.empty.bak"));
        }
        let _ = fs::copy(&src, dst);
        let src_bak = src.with_extension("json.bak");
        if src_bak.is_file() {
            let _ = fs::copy(&src_bak, dst.with_extension("json.bak"));
        }
    }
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

/// Restricts an entry ID to a safe icon-cache filename stem (ASCII alnum, `-`, `_`, max 64 chars).
/// Prevents path traversal (e.g. `../../evil`) if `games.json` is edited externally.
pub fn sanitize_icon_cache_id(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(64)
        .collect();
    if cleaned.is_empty() {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in id.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        format!("entry_{h:016x}")
    } else {
        cleaned
    }
}

pub fn icon_cache_path(id: &str) -> PathBuf {
    icon_cache_dir().join(format!("{}.png", sanitize_icon_cache_id(id)))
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
        let trimmed = text.trim_start_matches('\u{feff}');
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(trimmed) {
            repair_config_mojibake(&mut cfg);
            cfg.appearance.clamp_safe();
            cfg.sounds.clamp_safe();
            cfg.auto_hide_delay_ms = cfg.auto_hide_delay_ms.min(1500);
            if !cfg.audio_reactive_intensity.is_finite() {
                cfg.audio_reactive_intensity = default_audio_reactive_intensity();
            }
            cfg.audio_reactive_intensity = cfg.audio_reactive_intensity.clamp(0.2, 2.5);
            if !cfg.audio_reactive_sensitivity.is_finite() {
                cfg.audio_reactive_sensitivity = default_audio_reactive_sensitivity();
            }
            cfg.audio_reactive_sensitivity = cfg.audio_reactive_sensitivity.clamp(0.3, 3.0);
            cfg.ensure_profiles_initialized();
            return cfg;
        }
    }
    // Auto-recover from the last good backup if games.json was corrupted or missing.
    let bak = path.with_extension("json.bak");
    if let Ok(text) = fs::read_to_string(&bak) {
        let trimmed = text.trim_start_matches('\u{feff}');
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(trimmed) {
            repair_config_mojibake(&mut cfg);
            cfg.appearance.clamp_safe();
            cfg.sounds.clamp_safe();
            cfg.auto_hide_delay_ms = cfg.auto_hide_delay_ms.min(1500);
            if !cfg.audio_reactive_intensity.is_finite() {
                cfg.audio_reactive_intensity = default_audio_reactive_intensity();
            }
            cfg.audio_reactive_intensity = cfg.audio_reactive_intensity.clamp(0.2, 2.5);
            if !cfg.audio_reactive_sensitivity.is_finite() {
                cfg.audio_reactive_sensitivity = default_audio_reactive_sensitivity();
            }
            cfg.audio_reactive_sensitivity = cfg.audio_reactive_sensitivity.clamp(0.3, 3.0);
            cfg.ensure_profiles_initialized();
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
    migrate_legacy_games_json_if_needed(&cfg_path);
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
        "ealauncher",
        "ea desktop",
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
                tags: vec!["FPS".to_string()],
                manual_tags: false,
                pinned: false,
                notes: String::new(),
                run_as_admin: false,
                high_priority: true,
                allow_multi_instance: false,
                save_dir: None,
                auto_close_launcher: None,
                total_play_secs: 3600,
                last_played_unix: Some(1_700_000_000),
                launch_count: 3,
                stack_items: Vec::new(),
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
    fn sanitizes_icon_cache_ids_against_path_traversal() {
        assert_eq!(sanitize_icon_cache_id("a5827c1a17173aaf"), "a5827c1a17173aaf");
        assert_eq!(sanitize_icon_cache_id("game-1_ok"), "game-1_ok");
        let trav = sanitize_icon_cache_id("../../Windows/evil");
        assert!(!trav.contains('.') && !trav.contains('/') && !trav.contains('\\'));
        let empty = sanitize_icon_cache_id("...///");
        assert!(empty.starts_with("entry_"));
        let p = icon_cache_path("../../outside");
        assert_eq!(p.parent(), Some(icon_cache_dir().as_path()));
    }

    #[test]
    fn dpapi_round_trip_on_windows() {
        let secret = b"sgdb_dpapi_test_key_9876";
        let sealed = crate::win_utils::dpapi_protect(secret).expect("dpapi_protect should work");
        assert_ne!(sealed.as_slice(), secret, "ciphertext must differ from plaintext");
        let opened = crate::win_utils::dpapi_unprotect(&sealed).expect("dpapi_unprotect should work");
        assert_eq!(opened.as_slice(), secret);
    }

    #[test]
    fn migrates_legacy_games_json_and_round_trips_general_entries() {
        let tmp = TempDir::new("general_entries");
        let cfg_path = tmp.0.join("games.json");
        let legacy_json = r#"{
  "entries": [
    { "id": "g1", "title": "Legacy Game", "target": "C:\\Games\\a.exe", "category": "Game" },
    { "id": "l1", "title": "Steam", "target": "C:\\Steam\\steam.exe", "category": "Launcher" },
    { "id": "g2", "title": "Implicit Default", "target": "C:\\Games\\b.exe" },
    { "id": "a1", "title": "VS Code", "target": "C:\\Code.exe", "category": "app" },
    { "id": "f1", "title": "Projects", "target": "C:\\Projects", "category": "folder" },
    { "id": "d1", "title": "Notes", "target": "C:\\notes.txt", "category": "file" },
    { "id": "u1", "title": "Rustyard", "target": "https://rustyard.store", "category": "url", "is_uri": true },
    { "id": "s1", "title": "Work", "target": "", "category": "separator" }
  ]
}"#;
        fs::write(&cfg_path, legacy_json).expect("write legacy fixture");
        let loaded = load_config_from(&cfg_path);
        assert_eq!(loaded.entries.len(), 8);
        assert_eq!(loaded.entries[0].category, EntryCategory::Game);
        assert_eq!(loaded.entries[1].category, EntryCategory::Launcher);
        assert_eq!(loaded.entries[2].category, EntryCategory::Game);
        assert_eq!(loaded.entries[3].category, EntryCategory::App);
        assert_eq!(loaded.entries[4].category, EntryCategory::Folder);
        assert_eq!(loaded.entries[5].category, EntryCategory::File);
        assert_eq!(loaded.entries[6].category, EntryCategory::Url);
        assert_eq!(loaded.entries[7].category, EntryCategory::Separator);
        assert!(loaded.entries[0].category.is_executable());
        assert!(loaded.entries[3].category.is_executable());
        assert!(!loaded.entries[4].category.is_executable());
        assert!(!loaded.entries[5].category.is_executable());
        assert!(!loaded.entries[6].category.is_executable());

        save_config_to(&cfg_path, &loaded).expect("round-trip save");
        let reloaded = load_config_from(&cfg_path);
        assert_eq!(reloaded.entries.len(), 8);
        assert_eq!(reloaded.entries[4].category, EntryCategory::Folder);
        assert_eq!(reloaded.entries[6].category, EntryCategory::Url);
        assert_eq!(reloaded.entries[7].category, EntryCategory::Separator);
    }

    #[test]
    fn appearance_clamp_and_hex_parsing_stay_safe() {
        let mut ap = AppearanceConfig {
            icon_size: 2.0,
            glass_opacity: 0.0,
            hover_scale: 9.0,
            label_scale: 0.1,
            ..Default::default()
        };
        ap.clamp_safe();
        assert_eq!(ap.icon_size, 32.0);
        assert_eq!(ap.glass_opacity, 0.35);
        assert_eq!(ap.hover_scale, 1.55);
        assert_eq!(ap.label_scale, 0.75);

        assert_eq!(parse_hex_rgb("#38BDF8"), Some([0x38, 0xBD, 0xF8]));
        assert_eq!(parse_hex_rgb("ff00aa"), Some([0xFF, 0x00, 0xAA]));
        assert_eq!(parse_hex_rgb("#12345"), None);
        assert_eq!(parse_hex_rgb("zzzzzz"), None);

        let mut cfg = AppConfig {
            glass_tint: 0.99,
            ..Default::default()
        };
        cfg.appearance.icon_size = 60.0;
        cfg.reset_appearance_defaults();
        assert_eq!(cfg.appearance.icon_size, 46.0);
        assert_eq!(cfg.glass_theme, GlassTheme::Adaptive);

        // Regression test: unsafe hand-edited values in games.json are clamped on load
        let tmp = TempDir::new("appearance_clamp_load");
        let cfg_path = tmp.0.join("games.json");
        fs::write(
            &cfg_path,
            r#"{ "appearance": { "icon_size": 1.0, "glass_opacity": 0.0, "dock_edge_offset": 999.0 } }"#,
        )
        .expect("write unsafe appearance fixture");
        let loaded = load_config_from(&cfg_path);
        assert_eq!(loaded.appearance.icon_size, 32.0);
        assert_eq!(loaded.appearance.glass_opacity, 0.35);
        assert_eq!(loaded.appearance.dock_edge_offset, 48.0);
        assert_eq!(loaded.appearance.scroll_anim, ScrollAnimStyle::SmoothGlide);

        // ScrollAnimStyle round-trip persistence
        let mut cfg_anim = AppConfig::default();
        cfg_anim.appearance.scroll_anim = ScrollAnimStyle::SpringBounce;
        save_config_to(&cfg_path, &cfg_anim).expect("save scroll anim");
        let loaded_anim = load_config_from(&cfg_path);
        assert_eq!(
            loaded_anim.appearance.scroll_anim,
            ScrollAnimStyle::SpringBounce
        );
    }

    #[test]
    fn migrates_beta8_games_json_losslessly() {
        let tmp = TempDir::new("beta8_migration");
        let cfg_path = tmp.0.join("games.json");
        // Exact v1.3.0-beta.8 schema (no v1.4 appearance/auto_hide/acrylic/collections/notes fields)
        let beta8_json = r#"{
  "dock_edge": "Bottom",
  "bottom_anchor": { "center_x": 960, "bottom_y": 1020 },
  "show_in_streams": true,
  "hotkey": { "ctrl": false, "alt": true, "shift": false, "vk": 71 },
  "gamepad_summon_mask": 800,
  "glass_theme": "Aurora",
  "glass_custom_hue": 205.0,
  "glass_tint": 0.42,
  "glass_frost": 0.80,
  "language": "En",
  "entries": [
    {
      "id": "steam_252950",
      "title": "Rocket LeagueÂ®",
      "target": "steam://rungameid/252950",
      "args": "-novid",
      "working_dir": "C:\\Program Files (x86)\\Steam\\steamapps\\common\\rocketleague",
      "icon_path": "C:\\Program Files (x86)\\Steam\\steamapps\\common\\rocketleague\\Binaries\\Win64\\RocketLeague.exe",
      "icon_index": 0,
      "category": "Game",
      "accent_rgb": [56, 189, 248],
      "is_uri": true,
      "exe_name": "rocketleague.exe",
      "tracked_process": "RocketLeague.exe",
      "tag": "Competitive",
      "run_as_admin": false,
      "high_priority": true,
      "save_dir": "C:\\Users\\Ziad\\Documents\\My Games\\Rocket League",
      "auto_close_launcher": "epicgameslauncher.exe",
      "total_play_secs": 153000,
      "last_played_unix": 1735400000,
      "launch_count": 47
    },
    {
      "id": "launcher_steam",
      "title": "Steam",
      "target": "C:\\Program Files (x86)\\Steam\\steam.exe",
      "category": "Launcher",
      "total_play_secs": 0,
      "launch_count": 12
    }
  ]
}"#;
        fs::write(&cfg_path, beta8_json).expect("write beta8 fixture");
        let loaded = load_config_from(&cfg_path);

        // Zero lost entries, repaired mojibake, and every beta.8 field preserved
        assert_eq!(loaded.entries.len(), 2);
        assert_eq!(loaded.dock_edge, DockEdge::Bottom);
        assert_eq!(loaded.bottom_anchor.as_ref().map(|a| (a.center_x, a.bottom_y)), Some((960, 1020)));
        assert!(loaded.show_in_streams);
        assert_eq!(loaded.glass_theme, GlassTheme::Aurora);
        assert_eq!(loaded.gamepad_summon_mask, 800);

        // Verify V34-V36 options round-trip cleanly without losing any fields
        let mut custom = loaded.clone();
        custom.glass_theme = GlassTheme::Nebula;
        custom.notch_click_to_open = true;
        custom.notch_flow_mode = 2;
        custom.notch_glass_density = 0;
        custom.ambient_pill_placement = AmbientPillPlacement::Floating;
        custom.ambient_pill_trigger = AmbientPillTrigger::FullEdge;
        custom.ambient_trigger_half_px = 160;
        custom.ambient_pill_show = AmbientPillShow::HoverSpot;
        let saved = serde_json::to_string_pretty(&custom).expect("serialize v36 options");
        fs::write(&cfg_path, saved).expect("write v36 fixture");
        let reloaded = load_config_from(&cfg_path);
        assert_eq!(reloaded.glass_theme, GlassTheme::Nebula);
        assert!(reloaded.notch_click_to_open);
        assert_eq!(reloaded.notch_flow_mode, 2);
        assert_eq!(reloaded.notch_glass_density, 0);
        assert_eq!(reloaded.ambient_pill_placement, AmbientPillPlacement::Floating);
        assert_eq!(reloaded.ambient_pill_trigger, AmbientPillTrigger::FullEdge);
        assert_eq!(reloaded.ambient_trigger_half_px, 160);
        assert_eq!(reloaded.ambient_pill_show, AmbientPillShow::HoverSpot);

        let g = &loaded.entries[0];
        assert_eq!(g.id, "steam_252950");
        assert_eq!(g.title, "Rocket League®");
        assert_eq!(g.args, "-novid");
        assert!(g.high_priority);
        assert_eq!(g.total_play_secs, 153000);
        assert_eq!(g.last_played_unix, Some(1735400000));
        assert_eq!(g.launch_count, 47);
        assert_eq!(g.tag.as_deref(), Some("Competitive"));
        assert!(g.matches_collection("Competitive"));
        assert_eq!(g.auto_close_launcher.as_deref(), Some("epicgameslauncher.exe"));

        let l = &loaded.entries[1];
        assert_eq!(l.category, EntryCategory::Launcher);
        assert_eq!(l.launch_count, 12);

        // Safe v1.4 defaults
        assert!(!loaded.native_dwm_backdrop);
        assert!(!loaded.auto_hide_edge);
        assert_eq!(loaded.auto_hide_delay_ms, 250);
        assert!(loaded.auto_game_mode);
        assert!(loaded.suppress_edge_in_fullscreen);
        assert_eq!(loaded.hold_reorder_secs, 2.0);
        assert_eq!(loaded.appearance.icon_size, 46.0);
        assert_eq!(loaded.appearance.scroll_anim, ScrollAnimStyle::SmoothGlide);

        // Round-trip save & reload stays lossless
        save_config_to(&cfg_path, &loaded).expect("save migrated config");
        let reloaded = load_config_from(&cfg_path);
        assert_eq!(reloaded.entries.len(), 2);
        assert_eq!(reloaded.entries[0].title, "Rocket League®");
        assert_eq!(reloaded.entries[0].total_play_secs, 153000);

        // UTF-8 BOM (e.g. edited in Notepad or PowerShell) still loads losslessly
        let mut with_bom = String::from("\u{feff}");
        with_bom.push_str(beta8_json);
        fs::write(&cfg_path, with_bom.as_bytes()).expect("write BOM fixture");
        let bom_loaded = load_config_from(&cfg_path);
        assert_eq!(bom_loaded.entries.len(), 2);
        assert_eq!(bom_loaded.entries[0].title, "Rocket League®");
    }

    #[test]
    fn migrates_existing_config_to_default_profile_and_switches_loadouts() {
        let mut cfg = sample_config();
        let first_id = cfg.entries[0].id.clone();
        assert!(cfg.profiles.is_empty());
        cfg.ensure_profiles_initialized();
        assert_eq!(cfg.profiles.len(), 1);
        assert_eq!(cfg.active_profile, "Gaming");
        assert!(cfg.active_profile_contains(&first_id));

        assert!(cfg.create_profile("Work", false));
        assert_eq!(cfg.active_profile, "Work");
        assert!(!cfg.active_profile_contains(&first_id));

        assert_eq!(cfg.cycle_profile(true).as_deref(), Some("Gaming"));
        assert!(cfg.active_profile_contains(&first_id));
        assert_eq!(cfg.cycle_profile(false).as_deref(), Some("Work"));
        assert!(cfg.delete_profile("Work"));
        assert_eq!(cfg.profiles.len(), 1);
        assert!(!cfg.delete_profile("Gaming"));
    }

    #[test]
    fn stack_items_persist_order_and_move_in_out() {
        let tmp = TempDir::new("stack_roundtrip");
        let cfg_path = tmp.0.join("games.json");
        let mut cfg = sample_config();
        let first_id = cfg.entries[0].id.clone();
        let mut second = cfg.entries[0].clone();
        second.id = "game_2".to_string();
        second.title = "Second".to_string();
        cfg.entries.push(second);
        let stack = GameEntry {
            id: "stack_fps".to_string(),
            title: "Shooters".to_string(),
            target: String::new(),
            args: String::new(),
            working_dir: None,
            icon_path: None,
            icon_index: 0,
            category: EntryCategory::Stack,
            accent_rgb: [56, 189, 248],
            is_uri: false,
            exe_name: None,
            tracked_process: None,
            tag: None,
            tags: Vec::new(),
            manual_tags: false,
            pinned: false,
            notes: String::new(),
            run_as_admin: false,
            high_priority: false,
            allow_multi_instance: false,
            save_dir: None,
            auto_close_launcher: None,
            total_play_secs: 0,
            last_played_unix: None,
            launch_count: 0,
            stack_items: Vec::new(),
        };
        cfg.entries.push(stack);
        cfg.ensure_profiles_initialized();

        assert!(cfg.move_entry_into_stack(&first_id, "stack_fps"));
        assert!(cfg.move_entry_into_stack("game_2", "stack_fps"));
        assert!(cfg.reorder_stack_item("stack_fps", "game_2", -1));

        save_config_to(&cfg_path, &cfg).expect("save stack config");
        let mut reloaded = load_config_from(&cfg_path);
        let st = reloaded
            .entries
            .iter()
            .find(|e| e.id == "stack_fps")
            .expect("stack exists");
        assert_eq!(st.stack_items.len(), 2);
        assert_eq!(st.stack_items[0].id, "game_2");
        assert_eq!(st.stack_items[1].id, first_id);

        assert!(reloaded.pop_entry_from_stack("stack_fps", "game_2"));
        assert!(reloaded.entries.iter().any(|e| e.id == "game_2"));
    }
}
