//! One-click unified desktop "Looks" (mood presets) + 9 curated Glass Materials.
//!
//! Applying a Look transforms the entire visual mood together in one click:
//! dock glass material, tint/accent/rim colors, music-reactive filament palette,
//! and (optionally) a crisp procedurally rendered 1920x1080 BMP mood wallpaper
//! with automatic backup & one-click restore of the user's original Windows wallpaper.

use crate::sound_cues::SoundPack;
use crate::storage::{AppConfig, AudioColorMode, GlassTheme, ScrollAnimStyle};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy)]
pub struct GlassMaterial {
    #[allow(dead_code)]
    pub id: &'static str,
    pub name_en: &'static str,
    pub name_ar: &'static str,
    pub tint: f32,
    pub frost: f32,
    pub opacity: f32,
    pub rim_intensity: f32,
    pub dwm_backdrop: bool,
}

/// 9 tactile Glass & Metal surface finishes for the dock and Quick Hub.
pub const GLASS_MATERIALS: &[GlassMaterial] = &[
    GlassMaterial {
        id: "crystal",
        name_en: "Crystal",
        name_ar: "كريستال",
        tint: 0.22,
        frost: 0.68,
        opacity: 0.90,
        rim_intensity: 1.30,
        dwm_backdrop: false,
    },
    GlassMaterial {
        id: "smoke",
        name_en: "Smoke",
        name_ar: "دخاني",
        tint: 0.64,
        frost: 0.88,
        opacity: 0.95,
        rim_intensity: 0.72,
        dwm_backdrop: false,
    },
    GlassMaterial {
        id: "frost",
        name_en: "Frost",
        name_ar: "جليدي",
        tint: 0.42,
        frost: 0.94,
        opacity: 0.96,
        rim_intensity: 0.90,
        dwm_backdrop: true,
    },
    GlassMaterial {
        id: "prism",
        name_en: "Prism",
        name_ar: "منشور",
        tint: 0.38,
        frost: 0.80,
        opacity: 0.94,
        rim_intensity: 1.35,
        dwm_backdrop: false,
    },
    GlassMaterial {
        id: "titanium",
        name_en: "Titanium",
        name_ar: "تيتانيوم",
        tint: 0.54,
        frost: 0.92,
        opacity: 0.97,
        rim_intensity: 1.05,
        dwm_backdrop: true,
    },
    GlassMaterial {
        id: "obsidian",
        name_en: "Obsidian",
        name_ar: "سبج",
        tint: 0.74,
        frost: 0.84,
        opacity: 0.98,
        rim_intensity: 0.86,
        dwm_backdrop: false,
    },
    GlassMaterial {
        id: "aurora",
        name_en: "Aurora",
        name_ar: "أورورا",
        tint: 0.48,
        frost: 0.76,
        opacity: 0.94,
        rim_intensity: 1.45,
        dwm_backdrop: false,
    },
    GlassMaterial {
        id: "matte",
        name_en: "Matte",
        name_ar: "مطفي",
        tint: 0.58,
        frost: 0.98,
        opacity: 0.98,
        rim_intensity: 0.45,
        dwm_backdrop: true,
    },
    GlassMaterial {
        id: "rosegold",
        name_en: "Rose Gold",
        name_ar: "ذهبي وردي",
        tint: 0.44,
        frost: 0.82,
        opacity: 0.95,
        rim_intensity: 1.25,
        dwm_backdrop: false,
    },
];

impl GlassMaterial {
    pub fn apply(self, cfg: &mut AppConfig) {
        cfg.glass_tint = self.tint;
        cfg.glass_frost = self.frost;
        cfg.appearance.glass_opacity = self.opacity;
        cfg.appearance.rim_glow_intensity = self.rim_intensity;
        cfg.native_dwm_backdrop = self.dwm_backdrop;
        cfg.appearance.clamp_safe();
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct LookPreset {
    pub id: &'static str,
    pub name_en: &'static str,
    pub name_ar: &'static str,
    pub glass_theme: GlassTheme,
    pub glass_hue: f32,
    pub glass_tint: f32,
    pub glass_frost: f32,
    pub dwm_backdrop: bool,
    pub tint_hex: &'static str,
    pub accent_hex: &'static str,
    pub rim_hex: &'static str,
    pub label_hex: &'static str,
    pub rim_intensity: f32,
    pub audio_mode: AudioColorMode,
    pub audio_custom_hex: &'static str,
    pub sound_pack: SoundPack,
    pub scroll_anim: ScrollAnimStyle,
    /// Procedural atmospheric wallpaper gradient stops (`top`, `mid`, `orb_core`, `orb_edge`, `orb_x`, `orb_y`).
    pub wp_top: [u8; 3],
    pub wp_mid: [u8; 3],
    pub wp_bot: [u8; 3],
    pub orb_a: [u8; 3],
    pub orb_b: [u8; 3],
    pub orb_pos: [f32; 2],
}

/// 10 cohesive full-desktop Looks inspired by moody cinema and gaming rigs.
pub const LOOK_PRESETS: &[LookPreset] = &[
    LookPreset {
        id: "obsidian_rain",
        name_en: "Obsidian Rain",
        name_ar: "مطر سبجي",
        glass_theme: GlassTheme::Prism,
        glass_hue: 205.0,
        glass_tint: 0.44,
        glass_frost: 0.84,
        dwm_backdrop: false,
        tint_hex: "#0B1120",
        accent_hex: "#38BDF8",
        rim_hex: "#93C5FD",
        label_hex: "#F1F5F9",
        rim_intensity: 1.15,
        audio_mode: AudioColorMode::Ice,
        audio_custom_hex: "#38BDF8",
        sound_pack: SoundPack::Glass,
        scroll_anim: ScrollAnimStyle::SmoothGlide,
        wp_top: [4, 7, 16],
        wp_mid: [10, 22, 46],
        wp_bot: [6, 12, 24],
        orb_a: [20, 120, 210],
        orb_b: [64, 42, 140],
        orb_pos: [0.50, 0.72],
    },
    LookPreset {
        id: "neon_rain",
        name_en: "Neon Rain",
        name_ar: "مطر نيون",
        glass_theme: GlassTheme::Violet,
        glass_hue: 295.0,
        glass_tint: 0.48,
        glass_frost: 0.80,
        dwm_backdrop: false,
        tint_hex: "#0F1028",
        accent_hex: "#22D3EE",
        rim_hex: "#F472B6",
        label_hex: "#F8FAFC",
        rim_intensity: 1.40,
        audio_mode: AudioColorMode::NeonCyber,
        audio_custom_hex: "#00F0FF",
        sound_pack: SoundPack::Arcade,
        scroll_anim: ScrollAnimStyle::WaveMagnify,
        wp_top: [6, 8, 22],
        wp_mid: [18, 12, 44],
        wp_bot: [8, 28, 38],
        orb_a: [0, 200, 230],
        orb_b: [220, 42, 130],
        orb_pos: [0.62, 0.66],
    },
    LookPreset {
        id: "red_forest",
        name_en: "Red Forest",
        name_ar: "غابة قرمزية",
        glass_theme: GlassTheme::Rose,
        glass_hue: 350.0,
        glass_tint: 0.50,
        glass_frost: 0.82,
        dwm_backdrop: false,
        tint_hex: "#1C0B14",
        accent_hex: "#F43F5E",
        rim_hex: "#FDA4AF",
        label_hex: "#FFF1F2",
        rim_intensity: 1.25,
        audio_mode: AudioColorMode::Sunset,
        audio_custom_hex: "#F43F5E",
        sound_pack: SoundPack::Soft,
        scroll_anim: ScrollAnimStyle::SmoothGlide,
        wp_top: [14, 5, 10],
        wp_mid: [48, 12, 24],
        wp_bot: [22, 6, 12],
        orb_a: [195, 32, 68],
        orb_b: [120, 18, 48],
        orb_pos: [0.46, 0.58],
    },
    LookPreset {
        id: "violet_hour",
        name_en: "Violet Hour",
        name_ar: "ساعة بنفسجية",
        glass_theme: GlassTheme::Violet,
        glass_hue: 272.0,
        glass_tint: 0.48,
        glass_frost: 0.82,
        dwm_backdrop: false,
        tint_hex: "#180F30",
        accent_hex: "#A78BFA",
        rim_hex: "#C4B5FD",
        label_hex: "#F5F3FF",
        rim_intensity: 1.30,
        audio_mode: AudioColorMode::Prism,
        audio_custom_hex: "#A78BFA",
        sound_pack: SoundPack::Glass,
        scroll_anim: ScrollAnimStyle::CarouselFocus,
        wp_top: [10, 6, 24],
        wp_mid: [36, 20, 74],
        wp_bot: [14, 10, 32],
        orb_a: [128, 72, 224],
        orb_b: [68, 108, 210],
        orb_pos: [0.52, 0.62],
    },
    LookPreset {
        id: "pink_sunset",
        name_en: "Pink Sunset",
        name_ar: "غروب وردي",
        glass_theme: GlassTheme::Rose,
        glass_hue: 332.0,
        glass_tint: 0.44,
        glass_frost: 0.86,
        dwm_backdrop: false,
        tint_hex: "#261224",
        accent_hex: "#FB7185",
        rim_hex: "#FDE68A",
        label_hex: "#FFF7ED",
        rim_intensity: 1.20,
        audio_mode: AudioColorMode::Sunset,
        audio_custom_hex: "#FB7185",
        sound_pack: SoundPack::Soft,
        scroll_anim: ScrollAnimStyle::WaveMagnify,
        wp_top: [24, 12, 34],
        wp_mid: [96, 36, 72],
        wp_bot: [34, 16, 32],
        orb_a: [244, 118, 122],
        orb_b: [238, 164, 96],
        orb_pos: [0.50, 0.78],
    },
    LookPreset {
        id: "peach_fog",
        name_en: "Peach Fog",
        name_ar: "ضباب خوخي",
        glass_theme: GlassTheme::Amber,
        glass_hue: 28.0,
        glass_tint: 0.40,
        glass_frost: 0.88,
        dwm_backdrop: true,
        tint_hex: "#2A1B16",
        accent_hex: "#FDBA74",
        rim_hex: "#FED7AA",
        label_hex: "#FFF7ED",
        rim_intensity: 0.95,
        audio_mode: AudioColorMode::Sunset,
        audio_custom_hex: "#FDBA74",
        sound_pack: SoundPack::Soft,
        scroll_anim: ScrollAnimStyle::SmoothGlide,
        wp_top: [32, 22, 24],
        wp_mid: [82, 54, 48],
        wp_bot: [34, 22, 22],
        orb_a: [236, 152, 112],
        orb_b: [164, 98, 96],
        orb_pos: [0.38, 0.64],
    },
    LookPreset {
        id: "snow_walk",
        name_en: "Snow Walk",
        name_ar: "مشي ثلجي",
        glass_theme: GlassTheme::Frost,
        glass_hue: 214.0,
        glass_tint: 0.40,
        glass_frost: 0.92,
        dwm_backdrop: true,
        tint_hex: "#EAF1FA",
        accent_hex: "#2563EB",
        rim_hex: "#FFFFFF",
        label_hex: "#0F172A",
        rim_intensity: 0.90,
        audio_mode: AudioColorMode::Ice,
        audio_custom_hex: "#60A5FA",
        sound_pack: SoundPack::Glass,
        scroll_anim: ScrollAnimStyle::WaveMagnify,
        wp_top: [196, 214, 236],
        wp_mid: [226, 236, 248],
        wp_bot: [182, 202, 228],
        orb_a: [255, 255, 255],
        orb_b: [148, 190, 244],
        orb_pos: [0.54, 0.34],
    },
    LookPreset {
        id: "old_roses",
        name_en: "Old Roses",
        name_ar: "ورود عتيقة",
        glass_theme: GlassTheme::Rose,
        glass_hue: 342.0,
        glass_tint: 0.48,
        glass_frost: 0.88,
        dwm_backdrop: true,
        tint_hex: "#23141E",
        accent_hex: "#E879A6",
        rim_hex: "#F5D0FE",
        label_hex: "#FDF2F8",
        rim_intensity: 0.90,
        audio_mode: AudioColorMode::Custom,
        audio_custom_hex: "#E879A6",
        sound_pack: SoundPack::Soft,
        scroll_anim: ScrollAnimStyle::CarouselFocus,
        wp_top: [26, 16, 24],
        wp_mid: [72, 42, 58],
        wp_bot: [24, 14, 20],
        orb_a: [186, 102, 134],
        orb_b: [110, 68, 92],
        orb_pos: [0.60, 0.56],
    },
    LookPreset {
        id: "deep_space",
        name_en: "Deep Space",
        name_ar: "فضاء عميق",
        glass_theme: GlassTheme::Prism,
        glass_hue: 222.0,
        glass_tint: 0.62,
        glass_frost: 0.86,
        dwm_backdrop: false,
        tint_hex: "#060912",
        accent_hex: "#67E8F9",
        rim_hex: "#818CF8",
        label_hex: "#F8FAFC",
        rim_intensity: 1.35,
        audio_mode: AudioColorMode::Prism,
        audio_custom_hex: "#67E8F9",
        sound_pack: SoundPack::Glass,
        scroll_anim: ScrollAnimStyle::SmoothGlide,
        wp_top: [2, 4, 10],
        wp_mid: [8, 12, 28],
        wp_bot: [3, 5, 14],
        orb_a: [38, 112, 224],
        orb_b: [116, 48, 210],
        orb_pos: [0.50, 0.48],
    },
    LookPreset {
        id: "emerald_calm",
        name_en: "Emerald Calm",
        name_ar: "هدوء زمردي",
        glass_theme: GlassTheme::Emerald,
        glass_hue: 162.0,
        glass_tint: 0.46,
        glass_frost: 0.86,
        dwm_backdrop: false,
        tint_hex: "#071C19",
        accent_hex: "#34D399",
        rim_hex: "#6EE7B7",
        label_hex: "#ECFDF5",
        rim_intensity: 1.15,
        audio_mode: AudioColorMode::Emerald,
        audio_custom_hex: "#34D399",
        sound_pack: SoundPack::Glass,
        scroll_anim: ScrollAnimStyle::SmoothGlide,
        wp_top: [4, 16, 16],
        wp_mid: [12, 46, 42],
        wp_bot: [6, 20, 20],
        orb_a: [20, 178, 132],
        orb_b: [18, 118, 148],
        orb_pos: [0.44, 0.68],
    },
];

impl LookPreset {
    pub fn label(self, is_ar: bool) -> &'static str {
        if is_ar {
            self.name_ar
        } else {
            self.name_en
        }
    }

    pub fn apply_to_config(self, cfg: &mut AppConfig) {
        cfg.active_look_id = Some(self.id.to_string());
        cfg.glass_theme = self.glass_theme;
        cfg.glass_custom_hue = self.glass_hue;
        cfg.glass_tint = self.glass_tint;
        cfg.glass_frost = self.glass_frost;
        cfg.native_dwm_backdrop = self.dwm_backdrop;
        cfg.appearance.glass_tint_hex = self.tint_hex.to_string();
        cfg.appearance.accent_hex = self.accent_hex.to_string();
        cfg.appearance.rim_glow_hex = self.rim_hex.to_string();
        cfg.appearance.label_color_hex = self.label_hex.to_string();
        cfg.appearance.rim_glow_intensity = self.rim_intensity;
        cfg.appearance.scroll_anim = self.scroll_anim;
        cfg.audio_color_mode = self.audio_mode;
        cfg.audio_color_custom_hex = self.audio_custom_hex.to_string();
        cfg.sounds.pack = self.sound_pack;
        cfg.appearance.clamp_safe();
    }
}

#[allow(dead_code)]
pub fn find_look(id: &str) -> Option<&'static LookPreset> {
    LOOK_PRESETS.iter().find(|l| l.id == id)
}

#[allow(dead_code)]
fn looks_cache_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("PrismDeck").join("looks")
}

/// Renders a clean, band-free 1920x1080 24-bit BMP atmospheric wallpaper in pure Rust.
/// Uses smooth multi-stop gradients, dual soft glowing orbs, a whisper-quiet horizon arc,
/// and deterministic sub-LSB dithering so dark themes never show banding.
#[allow(dead_code)]
pub fn ensure_look_wallpaper_file(look: &LookPreset) -> Result<PathBuf, String> {
    let dir = looks_cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("create looks dir: {e}"))?;
    let path = dir.join(format!("{}.bmp", look.id));
    if path.exists() {
        return Ok(path);
    }

    const W: usize = 1920;
    const H: usize = 1080;
    let row_bytes = W * 3;
    let img_bytes = row_bytes * H;
    let file_size = 54 + img_bytes;
    let mut buf = vec![0u8; file_size];

    // Standard uncompressed 24-bit BMP header (bottom-up rows)
    buf[0..2].copy_from_slice(b"BM");
    buf[2..6].copy_from_slice(&(file_size as u32).to_le_bytes());
    buf[10..14].copy_from_slice(&54u32.to_le_bytes());
    buf[14..18].copy_from_slice(&40u32.to_le_bytes());
    buf[18..22].copy_from_slice(&(W as i32).to_le_bytes());
    buf[22..26].copy_from_slice(&(H as i32).to_le_bytes());
    buf[26..28].copy_from_slice(&1u16.to_le_bytes());
    buf[28..30].copy_from_slice(&24u16.to_le_bytes());
    buf[34..38].copy_from_slice(&(img_bytes as u32).to_le_bytes());

    let lerp3 = |a: [u8; 3], b: [u8; 3], t: f32| -> [f32; 3] {
        [
            a[0] as f32 + (b[0] as f32 - a[0] as f32) * t,
            a[1] as f32 + (b[1] as f32 - a[1] as f32) * t,
            a[2] as f32 + (b[2] as f32 - a[2] as f32) * t,
        ]
    };

    let ox = look.orb_pos[0];
    let oy = look.orb_pos[1];
    let ox2 = (1.0 - ox * 0.72).clamp(0.18, 0.85);
    let oy2 = (oy - 0.16).clamp(0.22, 0.78);
    let aspect = W as f32 / H as f32;

    for y in 0..H {
        let v = y as f32 / (H - 1) as f32; // 0 = top, 1 = bottom
        let base = if v < 0.56 {
            let t = (v / 0.56).powf(0.92);
            lerp3(look.wp_top, look.wp_mid, t)
        } else {
            let t = ((v - 0.56) / 0.44).powf(1.08);
            lerp3(look.wp_mid, look.wp_bot, t)
        };
        let row_out = 54 + (H - 1 - y) * row_bytes;
        for x in 0..W {
            let u = x as f32 / (W - 1) as f32;
            let dx1 = (u - ox) * aspect;
            let dy1 = v - oy;
            let d1 = (dx1 * dx1 + dy1 * dy1).sqrt();
            let g1 = (-d1 * d1 * 2.55).exp() * 0.62;

            let dx2 = (u - ox2) * aspect;
            let dy2 = v - oy2;
            let d2 = (dx2 * dx2 + dy2 * dy2).sqrt();
            let g2 = (-d2 * d2 * 3.10).exp() * 0.42;

            // Subtle refracted glass sphere rim arc for cinematic depth
            let arc_d = (d1 - 0.44).abs();
            let rim = (-arc_d * arc_d * 2400.0).exp() * (0.24 * (1.0 - (u - 0.5).abs() * 1.4).max(0.0));

            // Tiny deterministic triangle-free hash dither (+-0.6 LSB) to kill 8-bit gradient banding
            let mut h = (x as u32).wrapping_mul(374_761_393)
                ^ (y as u32).wrapping_mul(668_265_263);
            h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
            let dither = (((h >> 24) as f32) / 255.0 - 0.5) * 1.25;

            // Gentle corner vignette
            let vx = (u - 0.5) * 2.0;
            let vy = (v - 0.5) * 2.0;
            let vig = (1.0 - (vx * vx + vy * vy) * 0.16).clamp(0.74, 1.0);

            let r = ((base[0] + look.orb_a[0] as f32 * g1 + look.orb_b[0] as f32 * g2 + 255.0 * rim) * vig + dither)
                .clamp(0.0, 255.0) as u8;
            let g = ((base[1] + look.orb_a[1] as f32 * g1 + look.orb_b[1] as f32 * g2 + 240.0 * rim) * vig + dither)
                .clamp(0.0, 255.0) as u8;
            let b = ((base[2] + look.orb_a[2] as f32 * g1 + look.orb_b[2] as f32 * g2 + 255.0 * rim) * vig + dither)
                .clamp(0.0, 255.0) as u8;

            let off = row_out + x * 3;
            buf[off] = b;
            buf[off + 1] = g;
            buf[off + 2] = r;
        }
    }

    std::fs::write(&path, buf).map_err(|e| format!("write wallpaper bmp: {e}"))?;
    Ok(path)
}

/// Reads the current Windows desktop wallpaper path using `SPI_GETDESKWALLPAPER`.
#[allow(dead_code)]
pub fn current_windows_wallpaper() -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER};
    let mut wide = vec![0u16; 1024];
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            wide.len() as u32,
            Some(wide.as_mut_ptr() as *mut std::ffi::c_void),
            windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_err() {
        return None;
    }
    let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    let s = String::from_utf16_lossy(&wide[..len]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Sets the Windows desktop wallpaper immediately via `SPI_SETDESKWALLPAPER`.
pub fn set_windows_wallpaper(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER,
    };
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_mut_ptr() as *mut std::ffi::c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    ok.map_err(|e| format!("SPI_SETDESKWALLPAPER failed: {e}"))
}

/// Wallpaper swapping is intentionally disabled for now (kept as a no-op for API compatibility).
pub fn apply_look_wallpaper_async(_look: &'static LookPreset, _cfg: &mut AppConfig) {}

pub fn restore_original_wallpaper(cfg: &mut AppConfig) -> Result<(), String> {
    let orig = cfg
        .original_wallpaper_path
        .clone()
        .ok_or_else(|| "No saved original wallpaper".to_string())?;
    let p = Path::new(&orig);
    if !p.exists() {
        return Err("Original wallpaper file no longer exists".to_string());
    }
    set_windows_wallpaper(p)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_and_materials_are_complete_and_safe() {
        assert_eq!(LOOK_PRESETS.len(), 10);
        assert_eq!(GLASS_MATERIALS.len(), 9);
        let mut cfg = AppConfig::default();
        for look in LOOK_PRESETS {
            look.apply_to_config(&mut cfg);
            assert_eq!(cfg.active_look_id.as_deref(), Some(look.id));
            assert!(crate::storage::parse_hex_rgb(look.tint_hex).is_some());
            assert!(crate::storage::parse_hex_rgb(look.accent_hex).is_some());
            assert!(crate::storage::parse_hex_rgb(look.rim_hex).is_some());
            assert!(crate::storage::parse_hex_rgb(look.label_hex).is_some());
        }
        for mat in GLASS_MATERIALS {
            mat.apply(&mut cfg);
            assert!((0.0..=1.0).contains(&cfg.glass_tint));
            assert!((0.0..=1.0).contains(&cfg.glass_frost));
        }
    }
}
