//! Portable single-file JSON theme format (`*.prismtheme.json`) + curated built-in themes.
//!
//! Strictly validates every field, caps file size (`<= 64 KB`), rejects non-finite floats
//! and malformed hex colors, and clamps geometry ranges so a corrupt or hostile theme file
//! can never panic or corrupt `games.json`.

use crate::sound_cues::SoundPack;
use crate::storage::{parse_hex_rgb, AppConfig, AppearanceConfig, GlassTheme, ScrollAnimStyle};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const THEME_FORMAT_ID: &str = "prismdeck-theme";
pub const THEME_SCHEMA_VERSION: u32 = 1;
pub const MAX_THEME_FILE_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeFile {
    pub format: String,
    #[serde(default = "default_theme_version")]
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub glass_theme: GlassTheme,
    #[serde(default = "default_hue")]
    pub glass_custom_hue: f32,
    #[serde(default = "default_tint")]
    pub glass_tint: f32,
    #[serde(default = "default_frost")]
    pub glass_frost: f32,
    #[serde(default)]
    pub native_dwm_backdrop: bool,
    #[serde(default)]
    pub appearance: AppearanceConfig,
    #[serde(default)]
    pub sound_pack: Option<SoundPack>,
}

fn default_theme_version() -> u32 {
    THEME_SCHEMA_VERSION
}
fn default_hue() -> f32 {
    205.0
}
fn default_tint() -> f32 {
    0.34
}
fn default_frost() -> f32 {
    0.78
}

impl ThemeFile {
    pub fn from_config(name: &str, cfg: &AppConfig) -> Self {
        Self {
            format: THEME_FORMAT_ID.to_string(),
            version: THEME_SCHEMA_VERSION,
            name: name.trim().chars().take(48).collect(),
            glass_theme: cfg.glass_theme,
            glass_custom_hue: cfg.glass_custom_hue,
            glass_tint: cfg.glass_tint,
            glass_frost: cfg.glass_frost,
            native_dwm_backdrop: cfg.native_dwm_backdrop,
            appearance: cfg.appearance.clone(),
            sound_pack: Some(cfg.sounds.pack),
        }
    }

    pub fn apply_to_config(&self, cfg: &mut AppConfig) {
        cfg.glass_theme = self.glass_theme;
        cfg.glass_custom_hue = self.glass_custom_hue.clamp(0.0, 360.0);
        cfg.glass_tint = self.glass_tint.clamp(0.0, 1.0);
        cfg.glass_frost = self.glass_frost.clamp(0.0, 1.0);
        cfg.native_dwm_backdrop = self.native_dwm_backdrop;
        cfg.appearance = self.appearance.clone();
        cfg.appearance.clamp_safe();
        if let Some(pack) = self.sound_pack {
            cfg.sounds.pack = pack;
        }
    }
}

fn validate_optional_hex(raw: &str, field: &str) -> Result<(), String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(());
    }
    if parse_hex_rgb(t).is_none() {
        return Err(format!("Invalid hex color in '{field}': '{t}'"));
    }
    Ok(())
}

/// Strictly parses and validates a JSON theme payload. Never mutates user config on error.
pub fn parse_and_validate_theme_json(raw: &str) -> Result<ThemeFile, String> {
    if raw.len() > MAX_THEME_FILE_BYTES {
        return Err("Theme file exceeds 64 KB limit".to_string());
    }
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err("Theme file is empty".to_string());
    }
    let mut tf: ThemeFile =
        serde_json::from_str(trimmed).map_err(|e| format!("Invalid theme JSON: {e}"))?;

    if tf.format != THEME_FORMAT_ID {
        return Err(format!(
            "Unsupported theme format '{}' (expected '{THEME_FORMAT_ID}')",
            tf.format
        ));
    }
    if tf.version == 0 || tf.version > THEME_SCHEMA_VERSION {
        return Err(format!("Unsupported theme version {}", tf.version));
    }
    tf.name = tf.name.trim().chars().take(48).collect();
    if tf.name.is_empty() {
        return Err("Theme name must not be empty".to_string());
    }
    for (val, label) in [
        (tf.glass_custom_hue, "glass_custom_hue"),
        (tf.glass_tint, "glass_tint"),
        (tf.glass_frost, "glass_frost"),
        (tf.appearance.glass_opacity, "appearance.glass_opacity"),
        (tf.appearance.icon_size, "appearance.icon_size"),
        (tf.appearance.hover_scale, "appearance.hover_scale"),
    ] {
        if !val.is_finite() {
            return Err(format!("Non-finite number in '{label}'"));
        }
    }
    validate_optional_hex(&tf.appearance.glass_tint_hex, "glass_tint_hex")?;
    validate_optional_hex(&tf.appearance.accent_hex, "accent_hex")?;
    validate_optional_hex(&tf.appearance.rim_glow_hex, "rim_glow_hex")?;
    validate_optional_hex(&tf.appearance.label_color_hex, "label_color_hex")?;

    tf.glass_custom_hue = tf.glass_custom_hue.clamp(0.0, 360.0);
    tf.glass_tint = tf.glass_tint.clamp(0.0, 1.0);
    tf.glass_frost = tf.glass_frost.clamp(0.0, 1.0);
    tf.appearance.clamp_safe();
    Ok(tf)
}

pub fn load_theme_from_path(path: &Path) -> Result<ThemeFile, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() as usize > MAX_THEME_FILE_BYTES {
        return Err("Theme file exceeds 64 KB limit".to_string());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse_and_validate_theme_json(&text)
}

pub fn export_theme_to_path(path: &Path, theme: &ThemeFile) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = serde_json::to_string_pretty(theme).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

/// Curated built-in themes (both dark and light) designed for real dock size over rich wallpapers.
pub fn builtin_themes() -> Vec<ThemeFile> {
    vec![
        ThemeFile {
            format: THEME_FORMAT_ID.to_string(),
            version: THEME_SCHEMA_VERSION,
            name: "Obsidian Glass".to_string(),
            glass_theme: GlassTheme::Prism,
            glass_custom_hue: 205.0,
            glass_tint: 0.44,
            glass_frost: 0.84,
            native_dwm_backdrop: false,
            appearance: AppearanceConfig {
                glass_tint_hex: "#0B1120".to_string(),
                accent_hex: "#38BDF8".to_string(),
                rim_glow_hex: "#93C5FD".to_string(),
                label_color_hex: "#F1F5F9".to_string(),
                glass_opacity: 0.94,
                rim_glow_intensity: 1.1,
                scroll_anim: ScrollAnimStyle::SmoothGlide,
                ..AppearanceConfig::default()
            },
            sound_pack: Some(SoundPack::Glass),
        },
        ThemeFile {
            format: THEME_FORMAT_ID.to_string(),
            version: THEME_SCHEMA_VERSION,
            name: "Alabaster Light".to_string(),
            glass_theme: GlassTheme::Frost,
            glass_custom_hue: 215.0,
            glass_tint: 0.42,
            glass_frost: 0.90,
            native_dwm_backdrop: true,
            appearance: AppearanceConfig {
                glass_tint_hex: "#EAF1FA".to_string(),
                accent_hex: "#2563EB".to_string(),
                rim_glow_hex: "#FFFFFF".to_string(),
                label_color_hex: "#0F172A".to_string(),
                glass_opacity: 0.96,
                rim_glow_intensity: 0.85,
                scroll_anim: ScrollAnimStyle::WaveMagnify,
                ..AppearanceConfig::default()
            },
            sound_pack: Some(SoundPack::Soft),
        },
        ThemeFile {
            format: THEME_FORMAT_ID.to_string(),
            version: THEME_SCHEMA_VERSION,
            name: "Cyber Dusk".to_string(),
            glass_theme: GlassTheme::Violet,
            glass_custom_hue: 288.0,
            glass_tint: 0.50,
            glass_frost: 0.78,
            native_dwm_backdrop: false,
            appearance: AppearanceConfig {
                glass_tint_hex: "#1B1035".to_string(),
                accent_hex: "#F472B6".to_string(),
                rim_glow_hex: "#67E8F9".to_string(),
                label_color_hex: "#FDF4FF".to_string(),
                glass_opacity: 0.95,
                rim_glow_intensity: 1.35,
                scroll_anim: ScrollAnimStyle::SpringBounce,
                ..AppearanceConfig::default()
            },
            sound_pack: Some(SoundPack::Arcade),
        },
        ThemeFile {
            format: THEME_FORMAT_ID.to_string(),
            version: THEME_SCHEMA_VERSION,
            name: "Nordic Slate".to_string(),
            glass_theme: GlassTheme::Adaptive,
            glass_custom_hue: 212.0,
            glass_tint: 0.46,
            glass_frost: 0.92,
            native_dwm_backdrop: true,
            appearance: AppearanceConfig {
                glass_tint_hex: "#1E293B".to_string(),
                accent_hex: "#60A5FA".to_string(),
                rim_glow_hex: "#CBD5E1".to_string(),
                label_color_hex: "#E2E8F0".to_string(),
                glass_opacity: 0.95,
                rim_glow_intensity: 0.75,
                scroll_anim: ScrollAnimStyle::CarouselFocus,
                ..AppearanceConfig::default()
            },
            sound_pack: Some(SoundPack::Soft),
        },
        ThemeFile {
            format: THEME_FORMAT_ID.to_string(),
            version: THEME_SCHEMA_VERSION,
            name: "Warm Daylight".to_string(),
            glass_theme: GlassTheme::Frost,
            glass_custom_hue: 36.0,
            glass_tint: 0.40,
            glass_frost: 0.86,
            native_dwm_backdrop: true,
            appearance: AppearanceConfig {
                glass_tint_hex: "#F6EFE4".to_string(),
                accent_hex: "#D97706".to_string(),
                rim_glow_hex: "#FEF3C7".to_string(),
                label_color_hex: "#1E293B".to_string(),
                glass_opacity: 0.96,
                rim_glow_intensity: 0.80,
                scroll_anim: ScrollAnimStyle::SmoothGlide,
                ..AppearanceConfig::default()
            },
            sound_pack: Some(SoundPack::Glass),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_themes_are_all_valid_and_round_trip_cleanly() {
        let list = builtin_themes();
        assert!(list.len() >= 5);
        for theme in &list {
            let json = serde_json::to_string_pretty(theme).expect("serialize builtin theme");
            let parsed = parse_and_validate_theme_json(&json).expect("validate builtin theme");
            assert_eq!(parsed.name, theme.name);
            let mut cfg = AppConfig::default();
            parsed.apply_to_config(&mut cfg);
            assert_eq!(cfg.glass_theme, theme.glass_theme);
            assert_eq!(cfg.native_dwm_backdrop, theme.native_dwm_backdrop);
        }
    }

    #[test]
    fn malformed_and_hostile_theme_json_is_rejected_without_panic() {
        let bad_cases = [
            "",
            "{ broken json",
            r#"{"format":"other","version":1,"name":"X"}"#,
            r#"{"format":"prismdeck-theme","version":99,"name":"Future"}"#,
            r#"{"format":"prismdeck-theme","version":1,"name":"   "}"#,
            r#"{"format":"prismdeck-theme","version":1,"name":"BadHex","appearance":{"accent_hex":"not-a-color"}}"#,
            r#"{"format":"prismdeck-theme","version":1,"name":"BadType","glass_tint":"oops"}"#,
        ];
        for raw in bad_cases {
            assert!(
                parse_and_validate_theme_json(raw).is_err(),
                "expected rejection for: {raw}"
            );
        }
        // Oversized payload rejected before JSON parsing
        let giant = " ".repeat(MAX_THEME_FILE_BYTES + 16);
        assert!(parse_and_validate_theme_json(&giant).is_err());

        // Extreme out-of-range numeric values are safely clamped
        let clamped = parse_and_validate_theme_json(
            r#"{"format":"prismdeck-theme","version":1,"name":"Extreme","glass_tint":99.0,"glass_frost":-5.0,"appearance":{"icon_size":999.0,"hover_scale":-2.0}}"#,
        )
        .expect("finite out-of-range numbers should clamp");
        assert_eq!(clamped.glass_tint, 1.0);
        assert_eq!(clamped.glass_frost, 0.0);
        assert_eq!(clamped.appearance.icon_size, 62.0);
        assert_eq!(clamped.appearance.hover_scale, 1.0);
    }
}
