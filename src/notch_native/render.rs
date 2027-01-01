//! Edge-to-edge Liquid Acrylic Glass renderer for the native Direct2D Notch.
//! All fills, gradients, ambient glows, and specular rims clip cleanly to the exact
//! per-corner rounded silhouette (`Attached` / `Island` / `Bar`) — ZERO corner gap bugs!

use crate::discord_voice::DiscordVoiceSnapshot;
use crate::hub_engine::{format_mm_ss, LyricsLine, NowPlayingInfo};
use crate::notch_native::gfx::{FRect, Renderer, Rgba};
use crate::notch_native::panels::{CallStatus, ClipCard, ShelfEntry};
use crate::storage::{NotchShape, NotchTheme, TodoItem};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
use windows::Win32::Graphics::DirectWrite::*;

pub const CUSTOM_QUICK_HEX: [&str; 8] = [
    "#38BDF8", "#2DD4BF", "#4ADE80", "#FACC15", "#FB923C", "#F43F5E", "#C084FC", "#E2E8F0",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotchPanel {
    Call = 0,
    #[default]
    Music = 1,
    Files = 2,
    Todo = 3,
    Focus = 4,
    Record = 5,
    Notifs = 6,
}

impl NotchPanel {
    pub const ALL: [NotchPanel; 6] = [
        NotchPanel::Call,
        NotchPanel::Music,
        NotchPanel::Files,
        NotchPanel::Todo,
        NotchPanel::Focus,
        NotchPanel::Record,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn target_size(self, has_lyrics: bool, shape: NotchShape) -> (f32, f32) {
        let extra_w = if shape == NotchShape::Bar { 36.0 } else { 0.0 };
        match self {
            NotchPanel::Call => (444.0 + extra_w, 204.0),
            NotchPanel::Music => {
                // Sleek wide side-by-side layout: song on the left, synced lyrics on the right!
                if has_lyrics {
                    (632.0 + extra_w, 178.0)
                } else {
                    (426.0 + extra_w, 178.0)
                }
            }
            NotchPanel::Files => (468.0 + extra_w, 250.0),
            NotchPanel::Todo => (418.0 + extra_w, 258.0),
            NotchPanel::Focus => (376.0 + extra_w, 212.0),
            NotchPanel::Record => (518.0 + extra_w, 248.0),
            NotchPanel::Notifs => (456.0 + extra_w, 282.0),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum HitAction {
    Expand,
    Tab(NotchPanel),
    ToggleNotifs,
    NotifOpen(usize),
    NotifDismiss(usize),
    NotifClearAll,
    ToggleMenu,
    ToggleLyrics,
    Close,
    RestoreStealth,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaSeek,
    MediaSessionPrev,
    MediaSessionNext,
    FocusToggle,
    FocusReset,
    FocusPreset(u32),
    TodoFocusInput,
    TodoAdd,
    TodoToggle(usize),
    TodoDelete(usize),
    SetShape(NotchShape),
    SetTheme(NotchTheme),
    SetClickToOpen(bool),
    SetFlowMode(u8),
    SetGlassDensity(u8),
    SetCustomHueBar,
    SetCustomPreset(usize),
    ClickToast,
    CallToggleMic,
    CallToggleDeafen,
    CallMember(usize),
    CallMemberLocalMute(usize),
    CallMemberServerMute(usize),
    CallMemberServerDeafen(usize),
    CallMemberDisconnect(usize),
    CallMemberKick(usize),
    CallMemberMove(usize, usize),
    CallLeaveChannel,
    CallJoinLastChannel,
    CallDisconnectRpc,
    CallConnectRpc,
    CallOpenDiscord,
    ShelfAddDialog,
    ShelfClear,
    ShelfOpen(usize),
    ShelfReveal(usize),
    ShelfRemove(usize),
    ClipSnip,
    ClipOpenFolder,
    ClipRefresh,
    ClipOpen(usize),
    ClipReveal(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct HitTarget {
    pub rect: FRect,
    pub action: HitAction,
}

#[derive(Clone, Debug)]
pub struct NotchToast {
    pub app: String,
    pub title: String,
    pub body: String,
    pub badge: String,
    pub accent: [u8; 3],
    pub icon_key: u64,
}

#[derive(Clone, Debug)]
pub struct NotifHistoryItem {
    pub toast: NotchToast,
    pub aumid: String,
    pub app_hint: String,
    pub received_at: std::time::Instant,
    pub target_panel: Option<NotchPanel>,
}

pub struct DrawSnapshot<'a> {
    pub shape: NotchShape,
    pub theme: NotchTheme,
    pub custom_hex: &'a str,
    pub stealth: bool,
    pub stealth_hover_frac: f32,
    pub click_to_open: bool,
    pub flow_mode: u8,
    pub glass_density: u8,
    pub expanded: bool,
    pub panel: NotchPanel,
    pub tab_pill_x: f32,
    pub content_alpha: f32,
    pub rest_alpha: f32,
    pub toast: Option<&'a NotchToast>,
    pub toast_progress: f32,
    pub notifs: &'a [NotifHistoryItem],
    pub notif_scroll: f32,
    pub unread_notifs: usize,
    pub clock_text: &'a str,
    pub media: &'a NowPlayingInfo,
    pub lyrics: Option<&'a [LyricsLine]>,
    pub lyrics_shown: bool,
    #[allow(dead_code)]
    pub lyrics_source: &'a str,
    pub focus_running: bool,
    pub focus_text: &'a str,
    pub focus_frac: f32,
    pub todos: &'a [TodoItem],
    pub todo_input: &'a str,
    pub todo_focused: bool,
    pub todo_scroll: f32,
    pub call: &'a CallStatus,
    pub voice: &'a DiscordVoiceSnapshot,
    pub shelf: &'a [ShelfEntry],
    pub clip_preview: Option<&'a str>,
    pub clips: &'a [ClipCard],
    pub menu_open: bool,
    pub member_menu: Option<usize>,
    pub hovered_pt: Option<(f32, f32)>,
    pub elapsed_s: f32,
    pub notch_rect: FRect,
}

pub struct DrawOutput {
    pub hits: Vec<HitTarget>,
    pub menu_rect: Option<FRect>,
    pub hue_bar_rect: Option<FRect>,
    pub seek_bar_rect: Option<FRect>,
}

pub fn corner_radii(shape: NotchShape, stealth: bool) -> (f32, f32, f32, f32) {
    if stealth {
        return (5.5, 5.5, 5.5, 5.5);
    }
    match shape {
        NotchShape::Attached => (0.0, 0.0, 22.0, 22.0),
        NotchShape::Island => (22.0, 22.0, 22.0, 22.0),
        NotchShape::Bar => (0.0, 0.0, 15.0, 15.0),
    }
}

pub fn hsv_to_rgb_u8(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h as u32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8,
    ]
}

pub fn rgb_to_hue(rgb: [u8; 3]) -> f32 {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    if d < 0.001 {
        return 205.0;
    }
    let h = if (max - r).abs() < 0.001 {
        ((g - b) / d) % 6.0
    } else if (max - g).abs() < 0.001 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    ((h * 60.0) + 360.0) % 360.0
}

pub fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return [r, g, b];
        }
    }
    [56, 189, 248]
}

pub fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 * (1.0 - t) + b[0] as f32 * t).round() as u8,
        (a[1] as f32 * (1.0 - t) + b[1] as f32 * t).round() as u8,
        (a[2] as f32 * (1.0 - t) + b[2] as f32 * t).round() as u8,
    ]
}

type ThemeColors = ([u8; 3], [u8; 3], [u8; 3], [u8; 3], [u8; 3], bool);

fn theme_colors(
    theme: NotchTheme,
    custom_hex: &str,
    elapsed_s: f32,
    flow_mode: u8,
) -> ThemeColors {
    // Returns `(tint_base, glow_left, glow_right_duotone, accent, rim, is_light)`
    let speed = match flow_mode {
        0 => 0.0,
        2 => 1.55,
        _ => 0.72,
    };
    let t = elapsed_s * speed;
    let s1 = 0.5 + 0.5 * (t * 0.85).sin();
    let s2 = 0.5 + 0.5 * (t * 0.62 + 2.094).sin();
    let blend3 = |c0: [u8; 3], c1: [u8; 3], c2: [u8; 3], a: f32, b: f32| {
        mix_rgb(mix_rgb(c0, c1, a), c2, b * 0.68)
    };
    let (tint, mut g1, mut g2, mut acc, rim, is_light) = match theme {
        NotchTheme::PrismGlass => (
            [12, 22, 44],
            [56, 189, 248],
            [139, 92, 246],
            [56, 189, 248],
            [204, 238, 255],
            false,
        ),
        NotchTheme::Obsidian => (
            [13, 18, 30],
            [96, 140, 198],
            [71, 85, 105],
            [147, 197, 253],
            [219, 234, 254],
            false,
        ),
        NotchTheme::EmeraldMist => (
            [9, 34, 30],
            [52, 211, 153],
            [34, 211, 238],
            [52, 211, 153],
            [178, 248, 218],
            false,
        ),
        NotchTheme::RoseSunset => {
            let a = blend3([251, 113, 133], [251, 146, 60], [244, 63, 94], s1, s2);
            let b = blend3([192, 132, 252], [251, 113, 133], [253, 186, 116], s2, s1);
            ([42, 14, 28], a, b, a, [254, 214, 224], false)
        }
        NotchTheme::AmberSmoke => (
            [40, 24, 12],
            [251, 191, 36],
            [244, 63, 94],
            [251, 191, 36],
            [254, 234, 160],
            false,
        ),
        NotchTheme::VioletNebula => {
            let a = blend3([148, 62, 250], [240, 76, 178], [56, 189, 248], s1, s2);
            let b = blend3([56, 189, 248], [168, 85, 247], [244, 114, 182], s2, s1);
            ([24, 14, 50], a, b, a, [234, 216, 255], false)
        }
        NotchTheme::CrystalFrost => (
            [118, 134, 158],
            [108, 156, 206],
            [140, 132, 196],
            [37, 99, 235],
            [178, 194, 218],
            true,
        ),
        NotchTheme::Ocean => {
            let a = blend3([14, 165, 233], [52, 211, 153], [56, 189, 248], s1, s2);
            let b = blend3([45, 212, 191], [99, 102, 241], [14, 165, 233], s2, s1);
            ([8, 28, 56], a, b, mix_rgb(a, [56, 189, 248], 0.35), [186, 230, 253], false)
        }
        NotchTheme::Sakura => {
            let a = blend3([244, 114, 182], [251, 146, 162], [196, 181, 253], s1, s2);
            let b = blend3([196, 181, 253], [249, 168, 212], [255, 196, 178], s2, s1);
            ([48, 22, 42], a, b, a, [252, 231, 243], false)
        }
        NotchTheme::Cyber => (
            [10, 30, 28],
            [163, 230, 53],
            [45, 212, 191],
            [163, 230, 53],
            [217, 249, 157],
            false,
        ),
        NotchTheme::Aurora => {
            let phase = t * 34.0;
            let a = hsv_to_rgb_u8(172.0 + phase, 0.80, 0.98);
            let b = hsv_to_rgb_u8(264.0 + phase * 1.18, 0.78, 0.98);
            let ac = hsv_to_rgb_u8(212.0 + phase * 0.95, 0.76, 0.98);
            let tn = hsv_to_rgb_u8(215.0 + phase * 0.65, 0.52, 0.18);
            return (tn, a, b, ac, [224, 242, 254], false);
        }
        NotchTheme::Custom => {
            let base = parse_hex_rgb(custom_hex);
            let h = rgb_to_hue(base);
            let shift = if flow_mode > 0 { (t * 22.0).sin() * 28.0 } else { 0.0 };
            let a = hsv_to_rgb_u8(h + shift, 0.82, 0.96);
            let b = hsv_to_rgb_u8(h + 48.0 - shift * 0.8, 0.80, 0.94);
            let tn = mix_rgb([12, 16, 28], a, 0.30);
            let rm = mix_rgb(a, [255, 255, 255], 0.62);
            return (tn, a, b, a, rm, false);
        }
    };
    // Allow Still/Drift/Vivid to breathe ANY static theme smoothly too!
    if flow_mode > 0 && !is_light && !matches!(theme, NotchTheme::Ocean | NotchTheme::Sakura | NotchTheme::RoseSunset | NotchTheme::VioletNebula) {
        let k = if flow_mode == 2 { 0.62 } else { 0.36 };
        let orig_g1 = g1;
        let orig_g2 = g2;
        g1 = mix_rgb(orig_g1, orig_g2, s1 * k);
        g2 = mix_rgb(orig_g2, orig_g1, s2 * k);
        acc = mix_rgb(acc, g1, 0.40);
    }
    (tint, g1, g2, acc, rim, is_light)
}

pub fn render_notch(gfx: &mut Renderer, snap: &DrawSnapshot<'_>, vp_w: f32, vp_h: f32) -> DrawOutput {
    let mut hits = Vec::with_capacity(32);
    let r = snap.notch_rect;
    let (nw, ne, sw, se) = corner_radii(snap.shape, snap.stealth);
    let (tint, glow1, glow2, accent_rgb, rim, is_light) =
        theme_colors(snap.theme, snap.custom_hex, snap.elapsed_s, snap.flow_mode);
    let accent = Rgba::rgb(accent_rgb[0], accent_rgb[1], accent_rgb[2]);
    let accent_lum = accent_rgb[0] as u16 * 3 + accent_rgb[1] as u16 * 6 + accent_rgb[2] as u16;
    let on_accent = if accent_lum > 1350 {
        Rgba::rgb(10, 14, 24)
    } else {
        Rgba::white(255)
    };
    let fg = if is_light {
        Rgba::rgb(15, 23, 42)
    } else {
        Rgba::rgb(248, 250, 252)
    };
    let muted = if is_light {
        Rgba::new(51, 65, 85, 225)
    } else {
        Rgba::new(208, 218, 230, 218)
    };
    let card_fill = if is_light {
        Rgba::new(255, 255, 255, 148)
    } else {
        Rgba::new(0, 0, 0, 74)
    };
    let card_stroke = if is_light {
        Rgba::new(15, 23, 42, 34)
    } else {
        Rgba::new(255, 255, 255, 36)
    };

    if snap.stealth {
        // Rehauled Liquid Glass & Acrylic Hidden Strip (frosted duotone + sheen + caustic handle!)
        let hf = snap.stealth_hover_frac.clamp(0.0, 1.0);
        let breath = if snap.media.playing { 0.5 + 0.5 * (snap.elapsed_s * 3.0).sin() } else { 0.25 };
        let st_top = mix_rgb(tint, glow1, if is_light { 0.34 } else { 0.42 });
        let st_bot = mix_rgb(tint, glow2, if is_light { 0.28 } else { 0.36 });
        let st_alpha = if is_light { 196 } else { 186 };

        if let Some((_layer, geom)) = gfx.push_pill_clip(r, nw, ne, sw, se, 1.0) {
            if let Some(lb) = gfx.linear_brush(
                (r.x, r.y),
                (r.right(), r.bottom()),
                &[
                    (0.0, Rgba::new(st_top[0], st_top[1], st_top[2], st_alpha)),
                    (0.5, Rgba::new(tint[0], tint[1], tint[2], st_alpha + 14)),
                    (1.0, Rgba::new(st_bot[0], st_bot[1], st_bot[2], st_alpha)),
                ],
            ) {
                unsafe { gfx.rt().FillGeometry(&geom, &lb, None); }
            }
            // Dual internal frosted acrylic glow pools
            if let Some(rb1) = gfx.radial_brush(
                r.x + r.w * (0.22 + 0.08 * breath),
                r.cy(),
                r.w * 0.46,
                r.h * 1.4,
                &[
                    (0.0, Rgba::new(glow1[0], glow1[1], glow1[2], (72.0 + 48.0 * hf) as u8)),
                    (1.0, Rgba::new(glow1[0], glow1[1], glow1[2], 0)),
                ],
            ) {
                unsafe { gfx.rt().FillGeometry(&geom, &rb1, None); }
            }
            if let Some(rb2) = gfx.radial_brush(
                r.right() - r.w * (0.22 + 0.06 * breath),
                r.cy(),
                r.w * 0.42,
                r.h * 1.4,
                &[
                    (0.0, Rgba::new(glow2[0], glow2[1], glow2[2], (64.0 + 44.0 * hf) as u8)),
                    (1.0, Rgba::new(glow2[0], glow2[1], glow2[2], 0)),
                ],
            ) {
                unsafe { gfx.rt().FillGeometry(&geom, &rb2, None); }
            }
            // Upper optical glass specular sheen
            if let Some(sheen) = gfx.linear_brush(
                (r.x, r.y),
                (r.x, r.y + r.h * 0.56),
                &[
                    (0.0, Rgba::white(if is_light { 135 } else { 88 })),
                    (1.0, Rgba::white(0)),
                ],
            ) {
                unsafe { gfx.rt().FillGeometry(&geom, &sheen, None); }
            }
            gfx.pop_layer();
        }
        // Crisp liquid chrome outer rim
        if let Some(geom) = gfx.pill_geometry(r.shrink(0.5), (nw - 0.5).max(0.0), (ne - 0.5).max(0.0), (sw - 0.5).max(0.0), (se - 0.5).max(0.0)) {
            if let Some(b) = gfx.solid_brush(Rgba::new(rim[0], rim[1], rim[2], (148.0 + 68.0 * hf) as u8)) {
                unsafe { gfx.rt().DrawGeometry(&geom, &b, 1.0, None); }
            }
        }
        // Soft bloomed liquid caustic center handle (smoothly expands on hover!)
        let bar_w = 50.0 + 76.0 * hf + 10.0 * breath;
        let bar_r = FRect::new(r.cx() - bar_w * 0.5, r.cy() - 1.4, bar_w, 2.8);
        gfx.fill_rr(bar_r.expand(5.0, 2.6), 4.0, accent.with_alpha((52.0 + 44.0 * hf) as u8));
        gfx.fill_rr(bar_r.expand(2.0, 1.1), 2.5, accent.with_alpha((105.0 + 55.0 * hf) as u8));
        if let Some(hb) = gfx.linear_brush(
            (bar_r.x, bar_r.y),
            (bar_r.right(), bar_r.y),
            &[
                (0.0, accent.with_alpha(95)),
                (0.5, Rgba::white((210.0 + 45.0 * hf) as u8)),
                (1.0, accent.with_alpha(95)),
            ],
        ) {
            unsafe {
                gfx.rt().FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: bar_r.to_d2d(), radiusX: 1.4, radiusY: 1.4 },
                    &hb,
                );
            }
        }
        hits.push(HitTarget { rect: r.expand(10.0, 10.0), action: HitAction::RestoreStealth });
        return DrawOutput { hits, menu_rect: None, hue_bar_rect: None, seek_bar_rect: None };
    }

    // ── DECK-MATCHING LUMINOUS DUOTONE LIQUID ACRYLIC GLASS ──────────────────
    let top_tint = mix_rgb(tint, glow1, if is_light { 0.24 } else { 0.36 });
    let bot_tint = mix_rgb(tint, glow2, if is_light { 0.22 } else { 0.32 });
    let base_alpha = match (is_light, snap.glass_density) {
        (true, 0) => 162,
        (true, 2) => 236,
        (true, _) => 204,
        (false, 0) => 164,
        (false, 2) => 238,
        (false, _) => 210,
    };
    let flow_spd = match snap.flow_mode {
        0 => 0.0,
        2 => 1.35,
        _ => 0.62,
    };
    let orb_shift_x = if flow_spd > 0.0 { (snap.elapsed_s * flow_spd).sin() * r.w * 0.26 } else { 0.0 };
    let orb_shift_y = if flow_spd > 0.0 { (snap.elapsed_s * flow_spd * 0.72).cos() * r.h * 0.20 } else { 0.0 };
    let glow_boost: u8 = if snap.flow_mode == 2 { 28 } else { 0 };

    if let Some((_layer, geom)) = gfx.push_pill_clip(r, nw, ne, sw, se, 1.0) {
        if let Some(lb) = gfx.linear_brush(
            (r.x, r.y),
            (r.right(), r.bottom()),
            &[
                (0.0, Rgba::new(top_tint[0], top_tint[1], top_tint[2], base_alpha)),
                (0.5, Rgba::new(tint[0], tint[1], tint[2], base_alpha.saturating_add(8))),
                (1.0, Rgba::new(bot_tint[0], bot_tint[1], bot_tint[2], base_alpha)),
            ],
        ) {
            unsafe { gfx.rt().FillGeometry(&geom, &lb, None); }
        }
        let max_dim = r.w.max(r.h);
        if let Some(rb1) = gfx.radial_brush(
            r.x + r.w * 0.22 + orb_shift_x,
            r.bottom() - r.h * 0.14 - orb_shift_y,
            max_dim * 0.80,
            max_dim * 0.64,
            &[
                (0.0, Rgba::new(glow1[0], glow1[1], glow1[2], if is_light { 86 } else { 122u8.saturating_add(glow_boost) })),
                (0.45, Rgba::new(glow1[0], glow1[1], glow1[2], if is_light { 34 } else { 52u8.saturating_add(glow_boost / 2) })),
                (1.0, Rgba::new(glow1[0], glow1[1], glow1[2], 0)),
            ],
        ) {
            unsafe { gfx.rt().FillGeometry(&geom, &rb1, None); }
        }
        if let Some(rb2) = gfx.radial_brush(
            r.right() - r.w * 0.18 - orb_shift_x,
            r.y + r.h * 0.20 + orb_shift_y,
            max_dim * 0.72,
            max_dim * 0.58,
            &[
                (0.0, Rgba::new(glow2[0], glow2[1], glow2[2], if is_light { 74 } else { 102u8.saturating_add(glow_boost) })),
                (0.48, Rgba::new(glow2[0], glow2[1], glow2[2], if is_light { 24 } else { 38u8.saturating_add(glow_boost / 2) })),
                (1.0, Rgba::new(glow2[0], glow2[1], glow2[2], 0)),
            ],
        ) {
            unsafe { gfx.rt().FillGeometry(&geom, &rb2, None); }
        }
        // Subtle drifting liquid caustic ribbon sweeping softly across when Motion is Drift/Vivid!
        if flow_spd > 0.0 && !is_light {
            let sweep_cx = r.x + ((snap.elapsed_s * flow_spd * 0.16).fract()) * (r.w + 180.0) - 90.0;
            if let Some(swb) = gfx.radial_brush(
                sweep_cx,
                r.cy(),
                120.0,
                r.h * 1.15,
                &[
                    (0.0, accent.with_alpha(if snap.flow_mode == 2 { 44 } else { 24 })),
                    (1.0, accent.with_alpha(0)),
                ],
            ) {
                unsafe { gfx.rt().FillGeometry(&geom, &swb, None); }
            }
        }
        // Optical glass sheen across upper third
        if let Some(sheen) = gfx.linear_brush(
            (r.x, r.y),
            (r.x, r.y + r.h * 0.48),
            &[
                (0.0, Rgba::white(if is_light { 24 } else { 44 })),
                (0.32, Rgba::white(if is_light { 8 } else { 14 })),
                (1.0, Rgba::white(0)),
            ],
        ) {
            unsafe { gfx.rt().FillGeometry(&geom, &sheen, None); }
        }
        // Subtle bottom inner bounce light
        let pad = if snap.shape == NotchShape::Island { nw * 0.65 } else { 0.0 };
        gfx.line(r.x + pad, r.y + 0.9, r.right() - pad, r.y + 0.9, 1.3, Rgba::white(if is_light { 170 } else { 72 }));
        gfx.line(r.x + nw, r.bottom() - 0.9, r.right() - ne, r.bottom() - 0.9, 1.0, accent.with_alpha(if is_light { 62 } else { 74 }));
        gfx.pop_layer();
    }

    if let Some(geom) = gfx.pill_geometry(r.shrink(0.5), (nw - 0.5).max(0.0), (ne - 0.5).max(0.0), (sw - 0.5).max(0.0), (se - 0.5).max(0.0)) {
        if let Some(b) = gfx.solid_brush(Rgba::new(rim[0], rim[1], rim[2], if is_light { 185 } else { 128 })) {
            unsafe { gfx.rt().DrawGeometry(&geom, &b, 1.0, None); }
        }
        if snap.shape != NotchShape::Island {
            gfx.line(r.x, r.y + 0.5, r.right(), r.y + 0.5, 2.0, Rgba::new(top_tint[0], top_tint[1], top_tint[2], base_alpha));
        }
    }

    // ── SLEEK NOTIFICATION BANNER (when a toast fires while collapsed!) ──────
    if let (false, Some(toast)) = (snap.expanded, snap.toast) {
        let ta = Rgba::rgb(toast.accent[0], toast.accent[1], toast.accent[2]);
        let hov = snap.hovered_pt.map(|(x, y)| r.contains(x, y)).unwrap_or(false);
        if hov {
            if let Some(geom) = gfx.pill_geometry(r.shrink(0.8), (nw - 0.8).max(0.0), (ne - 0.8).max(0.0), (sw - 0.8).max(0.0), (se - 0.8).max(0.0)) {
                if let Some(b) = gfx.solid_brush(ta.with_alpha(190)) {
                    unsafe { gfx.rt().DrawGeometry(&geom, &b, 1.5, None); }
                }
            }
        }
        let ic_sz = 30.0;
        let ic_r = FRect::new(r.x + 13.0, r.cy() - ic_sz * 0.5, ic_sz, ic_sz);
        if gfx.draw_notif_icon_rounded(toast.icon_key, ic_r, 8.0) {
            gfx.stroke_rr(ic_r, 8.0, 0.9, Rgba::white(if hov { 155 } else { 72 }));
        } else {
            gfx.fill_rr(ic_r, 8.0, ta.with_alpha(if hov { 232 } else { 195 }));
            gfx.stroke_rr(ic_r, 8.0, 1.0, Rgba::white(if hov { 185 } else { 95 }));
            gfx.draw_text(&toast.badge, ic_r, 12.6, DWRITE_FONT_WEIGHT_BOLD, Rgba::white(255), 1, false, false);
        }

        // App label + click cue top-right (matches sleek notification look!)
        let right_lbl = if hov { "Open →" } else { toast.app.as_str() };
        gfx.draw_text(right_lbl, FRect::new(r.right() - 106.0, r.y + 8.0, 92.0, 16.0), 10.2, if hov { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_MEDIUM }, if hov { ta } else { muted }, 2, false, false);
        gfx.draw_text(&toast.title, FRect::new(r.x + 52.0, r.y + 8.0, (r.w - 164.0).max(60.0), 19.0), 12.8, DWRITE_FONT_WEIGHT_SEMI_BOLD, fg, 0, false, false);
        gfx.draw_text(&toast.body, FRect::new(r.x + 52.0, r.y + 27.0, (r.w - 70.0).max(80.0), 18.0), 11.2, DWRITE_FONT_WEIGHT_NORMAL, muted, 0, false, false);

        // Razor-thin 5-second countdown bar tucked cleanly inside the bottom rounded glass edge
        let prog = snap.toast_progress.clamp(0.0, 1.0);
        let pad_x = (nw.max(18.0) * 1.18).min(r.w * 0.25);
        let track_w = (r.w - pad_x * 2.0).max(20.0);
        let bar_y = r.bottom() - 4.4;
        gfx.fill_rr(FRect::new(r.x + pad_x, bar_y, track_w, 2.0), 1.0, Rgba::white(28));
        if prog > 0.01 {
            gfx.fill_rr(FRect::new(r.x + pad_x, bar_y, track_w * prog, 2.0), 1.0, ta.with_alpha(230));
        }

        hits.push(HitTarget { rect: r, action: HitAction::ClickToast });
        return DrawOutput { hits, menu_rect: None, hue_bar_rect: None, seek_bar_rect: None };
    }

    // ── RESTING PILL CONTENT ─────────────────────────────────────────────────
    if snap.rest_alpha > 0.02 {
        let a = snap.rest_alpha;
        let music_mode = snap.media.playing && !snap.media.title.is_empty();
        let show_eq = snap.media.playing;
        let show_dot = snap.focus_running;
        let left_x = r.x + 15.0;
        if show_eq {
            draw_equalizer(gfx, left_x, r.cy(), 5, 13.0, accent.scale_alpha(a), snap.elapsed_s, true);
        } else if show_dot {
            let pulse = 0.72 + 0.28 * (snap.elapsed_s * 3.8).sin().abs();
            gfx.fill_ellipse(left_x + 4.0, r.cy(), 4.2, 4.2, Rgba::rgb(248, 113, 113).scale_alpha(a * pulse));
        } else {
            gfx.fill_ellipse(left_x + 4.0, r.cy(), 3.6, 3.6, accent.scale_alpha(a * 0.9));
        }
        // Spinning circular vinyl/album cover disc on the right side when music is playing!
        let right_pad = if music_mode {
            let disc_r = 11.5;
            let disc_cx = r.right() - 16.5;
            let disc_cy = r.cy();
            let angle = snap.elapsed_s * 1.15; // smooth ~66 deg/s spin
            let has_cover = gfx.draw_cover_spinning_circle(disc_cx, disc_cy, disc_r, angle, a);
            if !has_cover {
                gfx.fill_ellipse(disc_cx, disc_cy, disc_r, disc_r, accent.with_alpha(78).scale_alpha(a));
                gfx.draw_text("♪", FRect::new(disc_cx - disc_r, disc_cy - disc_r, disc_r * 2.0, disc_r * 2.0), 11.8, DWRITE_FONT_WEIGHT_BOLD, fg.scale_alpha(a), 1, false, false);
            }
            // Crisp accent rim; vinyl spindle hole only on real cover art so fallback `♪` stays clean!
            gfx.stroke_ellipse(disc_cx, disc_cy, disc_r + 0.5, disc_r + 0.5, 1.1, accent.with_alpha(205).scale_alpha(a));
            if has_cover {
                gfx.fill_ellipse(disc_cx, disc_cy, 2.3, 2.3, Rgba::new(14, 18, 28, 225).scale_alpha(a));
                gfx.stroke_ellipse(disc_cx, disc_cy, 2.3, 2.3, 0.7, Rgba::white(175).scale_alpha(a));
            }
            35.0
        } else {
            14.0
        };
        let clk_x = left_x + 19.0;
        let clk_w = (r.right() - right_pad - clk_x).max(40.0);
        // Never gate song title on `r.w` — prevents the clock from flashing on collapse undershoot!
        if music_mode {
            gfx.draw_text(
                snap.media.title.as_str(),
                FRect::new(clk_x, r.y, clk_w, r.h),
                12.6,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                fg.scale_alpha(a),
                1,
                true,
                false,
            );
        } else {
            // Render the Notch clock in crisp glowing LED dot-matrix digits!
            let clk_cx = clk_x + clk_w * 0.5;
            draw_dot_matrix_text(
                gfx,
                snap.clock_text,
                clk_cx,
                r.cy(),
                1.92,
                fg.scale_alpha(a),
                accent.scale_alpha(a),
                false,
                snap.elapsed_s,
            );
        }
        if !snap.expanded {
            hits.push(HitTarget { rect: r, action: HitAction::Expand });
        }
    }

    // ── EXPANDED CONTENT ─────────────────────────────────────────────────────
    let mut seek_bar_rect: Option<FRect> = None;
    if snap.content_alpha > 0.02 {
        let a = snap.content_alpha;
        if gfx.push_pill_clip(r.shrink(1.5), (nw - 1.5).max(0.0), (ne - 1.5).max(0.0), (sw - 1.5).max(0.0), (se - 1.5).max(0.0), a).is_some() {
            let inner = FRect::new(r.x + 14.0, r.y + 10.0, (r.w - 28.0).max(40.0), (r.h - 20.0).max(24.0));
            draw_header(gfx, snap, inner, accent, on_accent, fg, muted, &mut hits);

            let body = FRect::new(inner.x, inner.y + 36.0, inner.w, (inner.h - 36.0).max(20.0));
            match snap.panel {
                NotchPanel::Call => draw_call_panel(gfx, snap, body, card_fill, card_stroke, accent, on_accent, fg, muted, &mut hits),
                NotchPanel::Music => {
                    seek_bar_rect = draw_music_panel(gfx, snap, body, card_fill, card_stroke, accent, on_accent, fg, muted, &mut hits);
                }
                NotchPanel::Files => draw_files_panel(gfx, snap, body, card_fill, card_stroke, accent, on_accent, fg, muted, &mut hits),
                NotchPanel::Todo => draw_todo_panel(gfx, snap, body, card_fill, card_stroke, accent, on_accent, fg, muted, is_light, &mut hits),
                NotchPanel::Focus => draw_focus_panel(gfx, snap, body, card_fill, card_stroke, accent, on_accent, fg, muted, &mut hits),
                NotchPanel::Record => draw_clips_panel(gfx, snap, body, card_fill, card_stroke, accent, on_accent, fg, muted, &mut hits),
                NotchPanel::Notifs => draw_notifs_panel(gfx, snap, body, card_fill, card_stroke, accent, on_accent, fg, muted, &mut hits),
            }
            gfx.pop_layer();
        }
    }

    // ── CLEAN `⋯` NOTCH STUDIO MENU OR DISCORD MEMBER CONTEXT MENU ──────────
    let (menu_rect, hue_bar_rect) = if snap.menu_open {
        let (mr, hr) = draw_studio_menu(gfx, snap, vp_w, vp_h, tint, accent, on_accent, fg, muted, rim, is_light, &mut hits);
        (Some(mr), hr)
    } else if let Some(mi) = snap.member_menu {
        (draw_member_context_menu(gfx, snap, mi, vp_w, vp_h, tint, accent, fg, muted, rim, is_light, &mut hits), None)
    } else {
        (None, None)
    };

    DrawOutput { hits, menu_rect, hue_bar_rect, seek_bar_rect }
}

#[allow(clippy::too_many_arguments)]
fn draw_header(
    gfx: &mut Renderer,
    snap: &DrawSnapshot<'_>,
    inner: FRect,
    accent: Rgba,
    on_accent: Rgba,
    fg: Rgba,
    muted: Rgba,
    hits: &mut Vec<HitTarget>,
) {
    let tab_w = 36.0;
    let tab_h = 28.0;
    let gap = 3.0;
    if snap.panel != NotchPanel::Notifs {
        let pill_x = inner.x + snap.tab_pill_x * (tab_w + gap);
        gfx.fill_rr(FRect::new(pill_x, inner.y, tab_w, tab_h), 14.0, accent);
    }

    for (i, panel) in NotchPanel::ALL.iter().enumerate() {
        let tr = FRect::new(inner.x + i as f32 * (tab_w + gap), inner.y, tab_w, tab_h);
        let active = snap.panel == *panel;
        let hov = snap.hovered_pt.map(|(x, y)| tr.contains(x, y)).unwrap_or(false);
        if hov && !active {
            gfx.fill_rr(tr, 14.0, Rgba::white(22));
        }
        let icon_col = if active { on_accent } else { fg.with_alpha(205) };
        draw_panel_icon(gfx, tr.cx(), tr.cy(), *panel, icon_col);
        hits.push(HitTarget { rect: tr, action: HitAction::Tab(*panel) });
    }

    let close_r = FRect::new(inner.right() - 26.0, inner.y + 1.0, 26.0, 26.0);
    let menu_r = FRect::new(close_r.x - 30.0, inner.y + 1.0, 26.0, 26.0);
    let bell_r = FRect::new(menu_r.x - 30.0, inner.y + 1.0, 26.0, 26.0);
    if snap.panel == NotchPanel::Music {
        let lyr_r = FRect::new(bell_r.x - 56.0, inner.y + 2.0, 50.0, 24.0);
        let lyr_hov = snap.hovered_pt.map(|(x, y)| lyr_r.contains(x, y)).unwrap_or(false);
        let (lf, ls, lt) = if snap.lyrics_shown {
            (Rgba::white(if lyr_hov { 248 } else { 228 }), Rgba::white(255), Rgba::rgb(16, 20, 30))
        } else {
            (Rgba::white(if lyr_hov { 38 } else { 20 }), Rgba::white(58), fg.with_alpha(225))
        };
        gfx.fill_rr(lyr_r, 12.0, lf);
        gfx.stroke_rr(lyr_r, 12.0, 0.9, ls);
        gfx.draw_text("Lyrics", lyr_r, 10.6, DWRITE_FONT_WEIGHT_SEMI_BOLD, lt, 1, false, false);
        hits.push(HitTarget { rect: lyr_r, action: HitAction::ToggleLyrics });
    }

    // Crisp Notifications History Bell Button (always reachable from every tab!)
    let bell_active = snap.panel == NotchPanel::Notifs;
    let bell_hov = snap.hovered_pt.map(|(x, y)| bell_r.contains(x, y)).unwrap_or(false);
    if bell_active {
        gfx.fill_rr(bell_r, 13.0, accent);
    } else if bell_hov {
        gfx.fill_rr(bell_r, 13.0, Rgba::white(26));
    }
    let bell_col = if bell_active { on_accent } else { fg.with_alpha(220) };
    draw_panel_icon(gfx, bell_r.cx(), bell_r.cy(), NotchPanel::Notifs, bell_col);
    if snap.unread_notifs > 0 && !bell_active {
        let badge_txt = if snap.unread_notifs > 9 {
            "9+".to_string()
        } else {
            snap.unread_notifs.to_string()
        };
        let br = FRect::new(bell_r.right() - 11.5, bell_r.y - 1.5, 13.0, 12.0);
        gfx.fill_rr(br, 6.0, Rgba::rgb(244, 63, 94));
        gfx.stroke_rr(br, 6.0, 0.8, Rgba::white(175));
        gfx.draw_text(&badge_txt, br, 8.0, DWRITE_FONT_WEIGHT_BOLD, Rgba::white(255), 1, false, false);
    }
    hits.push(HitTarget { rect: bell_r, action: HitAction::ToggleNotifs });
    if snap.menu_open || snap.hovered_pt.map(|(x, y)| menu_r.contains(x, y)).unwrap_or(false) {
        gfx.fill_rr(menu_r, 13.0, Rgba::white(26));
    }
    for dx in [-5.0_f32, 0.0, 5.0] {
        gfx.fill_ellipse(menu_r.cx() + dx, menu_r.cy(), 1.8, 1.8, if snap.menu_open { accent } else { fg.with_alpha(220) });
    }
    hits.push(HitTarget { rect: menu_r, action: HitAction::ToggleMenu });

    if snap.hovered_pt.map(|(x, y)| close_r.contains(x, y)).unwrap_or(false) {
        gfx.fill_rr(close_r, 13.0, Rgba::white(26));
    }
    let cx = close_r.cx();
    let cy = close_r.cy();
    gfx.line(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5, 1.6, muted.with_alpha(235));
    gfx.line(cx + 4.5, cy - 4.5, cx - 4.5, cy + 4.5, 1.6, muted.with_alpha(235));
    hits.push(HitTarget { rect: close_r, action: HitAction::Close });
}

#[allow(clippy::too_many_arguments)]
fn draw_call_panel(
    gfx: &mut Renderer,
    snap: &DrawSnapshot<'_>,
    body: FRect,
    card_fill: Rgba,
    card_stroke: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    fg: Rgba,
    muted: Rgba,
    hits: &mut Vec<HitTarget>,
) {
    gfx.fill_rr(body, 16.0, card_fill);
    gfx.stroke_rr(body, 16.0, 1.0, card_stroke);

    let v = snap.voice;
    let in_rpc_call = v.connected && v.channel_id.is_some();

    if in_rpc_call {
        // Channel pill header with live pulsing emerald dot + member count
        let live_pulse = 0.65 + 0.35 * (snap.elapsed_s * 3.2).sin().abs();
        let ch_text = if v.members.is_empty() {
            v.channel_name.clone()
        } else {
            format!("{} · {}", v.channel_name, v.members.len())
        };
        let badge_w = (ch_text.chars().count() as f32 * 6.0 + 30.0).clamp(92.0, body.w - 32.0);
        let badge_r = FRect::new(body.x + 14.0, body.y + 8.0, badge_w, 21.0);
        gfx.fill_rr(badge_r, 10.5, Rgba::new(16, 185, 129, 38));
        gfx.stroke_rr(badge_r, 10.5, 0.9, Rgba::new(52, 211, 153, 120));
        gfx.fill_ellipse(badge_r.x + 11.0, badge_r.cy(), 3.6, 3.6, Rgba::rgb(52, 211, 153).scale_alpha(live_pulse));
        gfx.draw_text(
            &ch_text,
            FRect::new(badge_r.x + 21.0, badge_r.y, badge_r.w - 28.0, badge_r.h),
            11.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            Rgba::rgb(110, 231, 183),
            0,
            false,
            false,
        );

        // Real Discord member avatar row with animated dual sonar speaking rings!
        let max_m = 6usize;
        let show = v.members.len().min(max_m);
        if show > 0 {
            let slot_w = ((body.w - 28.0) / show as f32).min(68.0);
            let start_x = body.x + (body.w - slot_w * show as f32) * 0.5;
            let cy = body.y + 62.0;
            for (i, m) in v.members.iter().take(max_m).enumerate() {
                let cx = start_x + i as f32 * slot_w + slot_w * 0.5;
                let ar = FRect::new(cx - 20.0, cy - 20.0, 40.0, 40.0);
                if m.speaking {
                    // Dual expanding emerald sonar waves!
                    let p1 = (snap.elapsed_s * 1.45 + i as f32 * 0.37).fract();
                    let p2 = (snap.elapsed_s * 1.45 + i as f32 * 0.37 + 0.5).fract();
                    for p in [p1, p2] {
                        let rr = 20.5 + p * 11.5;
                        let al = ((1.0 - p) * 165.0) as u8;
                        gfx.stroke_ellipse(cx, cy, rr, rr, 1.8, Rgba::new(52, 211, 153, al));
                    }
                    gfx.fill_ellipse(cx, cy, 23.0, 23.0, Rgba::new(16, 185, 129, 55));
                    gfx.stroke_ellipse(cx, cy, 22.0, 22.0, 2.3, Rgba::rgb(52, 211, 153));
                } else {
                    gfx.stroke_ellipse(cx, cy, 20.6, 20.6, 1.0, Rgba::white(38));
                }
                if m.avatar_id == 0 || !gfx.draw_clip_thumb_rounded(m.avatar_id, ar, 20.0) {
                    gfx.fill_ellipse(cx, cy, 20.0, 20.0, if m.speaking { Rgba::new(16, 185, 129, 95) } else { accent.with_alpha(64) });
                    let init: String = m.name.chars().take(1).collect();
                    gfx.draw_text(&init.to_uppercase(), ar, 15.0, DWRITE_FONT_WEIGHT_BOLD, fg, 1, false, false);
                }
                if m.local_muted || m.muted || m.deafened {
                    gfx.fill_ellipse(cx + 14.0, cy + 14.0, 7.2, 7.2, Rgba::new(14, 17, 26, 235));
                    gfx.fill_ellipse(cx + 14.0, cy + 14.0, 5.4, 5.4, if m.local_muted { Rgba::rgb(251, 146, 60) } else { Rgba::rgb(244, 63, 94) });
                } else if m.speaking {
                    // Mini live speaking indicator dot
                    gfx.fill_ellipse(cx + 14.0, cy + 14.0, 6.8, 6.8, Rgba::new(14, 17, 26, 235));
                    gfx.fill_ellipse(cx + 14.0, cy + 14.0, 4.8, 4.8, Rgba::rgb(52, 211, 153));
                }
                let m_hit = FRect::new(cx - 24.0, cy - 24.0, 48.0, 64.0);
                if snap.hovered_pt.map(|(x, y)| m_hit.contains(x, y)).unwrap_or(false) {
                    gfx.stroke_ellipse(cx, cy, 22.5, 22.5, 1.3, Rgba::white(165));
                }
                hits.push(HitTarget { rect: m_hit, action: HitAction::CallMember(i) });
                gfx.draw_text(
                    &m.name,
                    FRect::new(cx - slot_w * 0.48, cy + 25.0, slot_w * 0.96, 15.0),
                    10.2,
                    if m.speaking { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
                    if m.local_muted { Rgba::rgb(253, 186, 116) } else if m.speaking { Rgba::rgb(167, 243, 208) } else { muted },
                    1,
                    false,
                    false,
                );
            }
        }

        // Tactile upgraded Mute | Deafen | Leave buttons with hover glow!
        let by = body.bottom() - 42.0;
        let bh = 31.0;
        let gap = 8.0;
        let bw = (body.w - 32.0 - gap * 2.0) / 3.0;
        let mute_r = FRect::new(body.x + 16.0, by, bw, bh);
        let deaf_r = FRect::new(mute_r.right() + gap, by, bw, bh);
        let leave_r = FRect::new(deaf_r.right() + gap, by, bw, bh);
        let hov_m = snap.hovered_pt.map(|(x, y)| mute_r.contains(x, y)).unwrap_or(false);
        let hov_d = snap.hovered_pt.map(|(x, y)| deaf_r.contains(x, y)).unwrap_or(false);
        let hov_l = snap.hovered_pt.map(|(x, y)| leave_r.contains(x, y)).unwrap_or(false);

        let (m_fill, m_rim, m_txt) = if v.mute {
            (Rgba::new(244, 63, 94, if hov_m { 242 } else { 215 }), Rgba::new(253, 164, 175, 190), Rgba::white(255))
        } else {
            (Rgba::new(99, 102, 241, if hov_m { 78 } else { 42 }), Rgba::white(if hov_m { 92 } else { 52 }), fg)
        };
        gfx.fill_rr(mute_r, 15.5, m_fill);
        gfx.stroke_rr(mute_r, 15.5, 1.0, m_rim);
        gfx.draw_text(if v.mute { "Unmute" } else { "Mute" }, mute_r, 11.4, DWRITE_FONT_WEIGHT_SEMI_BOLD, m_txt, 1, false, false);

        let (d_fill, d_rim, d_txt) = if v.deaf {
            (Rgba::new(239, 68, 68, if hov_d { 242 } else { 215 }), Rgba::new(252, 165, 165, 190), Rgba::white(255))
        } else {
            (Rgba::new(99, 102, 241, if hov_d { 78 } else { 42 }), Rgba::white(if hov_d { 92 } else { 52 }), fg)
        };
        gfx.fill_rr(deaf_r, 15.5, d_fill);
        gfx.stroke_rr(deaf_r, 15.5, 1.0, d_rim);
        gfx.draw_text(if v.deaf { "Undeafen" } else { "Deafen" }, deaf_r, 11.4, DWRITE_FONT_WEIGHT_SEMI_BOLD, d_txt, 1, false, false);

        gfx.fill_rr(leave_r, 15.5, Rgba::new(220, 38, 38, if hov_l { 242 } else { 205 }));
        gfx.stroke_rr(leave_r, 15.5, 1.0, Rgba::new(252, 165, 165, if hov_l { 200 } else { 115 }));
        gfx.draw_text("Leave", leave_r, 11.4, DWRITE_FONT_WEIGHT_SEMI_BOLD, Rgba::white(255), 1, false, false);

        hits.push(HitTarget { rect: mute_r, action: HitAction::CallToggleMic });
        hits.push(HitTarget { rect: deaf_r, action: HitAction::CallToggleDeafen });
        hits.push(HitTarget { rect: leave_r, action: HitAction::CallLeaveChannel });
        return;
    }

    // Connected to RPC but NOT in a call -> show Last Joined Channel + 1-click Rejoin!
    if v.connected {
        let cx = body.x + 42.0;
        let cy = body.y + 44.0;
        gfx.fill_ellipse(cx, cy, 20.0, 20.0, accent.with_alpha(38));
        gfx.stroke_ellipse(cx, cy, 20.0, 20.0, 1.5, accent);
        draw_panel_icon(gfx, cx, cy, NotchPanel::Call, accent);

        gfx.draw_text("Discord Voice Ready", FRect::new(body.x + 74.0, body.y + 22.0, body.w - 92.0, 22.0), 13.8, DWRITE_FONT_WEIGHT_SEMI_BOLD, fg, 0, false, false);
        let sub = if !v.last_channel_name.is_empty() {
            format!("Last channel: {}", v.last_channel_name)
        } else {
            "Join any voice channel in Discord".to_string()
        };
        gfx.draw_text(&sub, FRect::new(body.x + 74.0, body.y + 44.0, body.w - 92.0, 18.0), 11.4, DWRITE_FONT_WEIGHT_NORMAL, muted, 0, false, false);

        let by = body.bottom() - 46.0;
        if !v.last_channel_id.is_empty() {
            let gap = 6.0;
            let usable = body.w - 32.0 - gap * 2.0;
            let join_r = FRect::new(body.x + 16.0, by, usable * 0.48, 32.0);
            let open_r = FRect::new(join_r.right() + gap, by, usable * 0.25, 32.0);
            let disc_r = FRect::new(open_r.right() + gap, by, usable * 0.27, 32.0);
            gfx.fill_rr(join_r, 16.0, accent);
            gfx.draw_text(&format!("Rejoin · {}", v.last_channel_name), join_r, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, on_accent, 1, false, false);
            gfx.fill_rr(open_r, 16.0, Rgba::white(28));
            gfx.stroke_rr(open_r, 16.0, 0.9, Rgba::white(44));
            gfx.draw_text("Discord", open_r, 11.0, DWRITE_FONT_WEIGHT_MEDIUM, fg, 1, false, false);
            gfx.fill_rr(disc_r, 16.0, Rgba::new(220, 38, 38, 175));
            gfx.stroke_rr(disc_r, 16.0, 0.9, Rgba::new(252, 165, 165, 120));
            gfx.draw_text("Disconnect", disc_r, 10.6, DWRITE_FONT_WEIGHT_SEMI_BOLD, Rgba::white(255), 1, false, false);
            hits.push(HitTarget { rect: join_r, action: HitAction::CallJoinLastChannel });
            hits.push(HitTarget { rect: open_r, action: HitAction::CallOpenDiscord });
            hits.push(HitTarget { rect: disc_r, action: HitAction::CallDisconnectRpc });
        } else {
            let gap = 8.0;
            let usable = body.w - 32.0 - gap;
            let open_r = FRect::new(body.x + 16.0, by, usable * 0.64, 32.0);
            let disc_r = FRect::new(open_r.right() + gap, by, usable * 0.36, 32.0);
            gfx.fill_rr(open_r, 16.0, Rgba::new(88, 101, 242, 195));
            gfx.draw_text("Open Discord", open_r, 11.4, DWRITE_FONT_WEIGHT_SEMI_BOLD, Rgba::white(255), 1, false, false);
            gfx.fill_rr(disc_r, 16.0, Rgba::new(220, 38, 38, 175));
            gfx.stroke_rr(disc_r, 16.0, 0.9, Rgba::new(252, 165, 165, 120));
            gfx.draw_text("Disconnect", disc_r, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, Rgba::white(255), 1, false, false);
            hits.push(HitTarget { rect: open_r, action: HitAction::CallOpenDiscord });
            hits.push(HitTarget { rect: disc_r, action: HitAction::CallDisconnectRpc });
        }
        return;
    }

    // RPC not linked yet -> crisp real status + 1-click Connect / Open Discord
    let active = snap.call.in_voice;
    let ring_col = if active { Rgba::rgb(52, 211, 153) } else { Rgba::white(72) };
    let cx = body.x + 42.0;
    let cy = body.y + 42.0;
    gfx.fill_ellipse(cx, cy, 20.0, 20.0, ring_col.with_alpha(44));
    gfx.stroke_ellipse(cx, cy, 20.0, 20.0, 1.6, ring_col);
    draw_panel_icon(gfx, cx, cy, NotchPanel::Call, if active { ring_col } else { fg });

    let title = match (&snap.call.active_app, snap.call.channel_label.is_empty()) {
        (Some(app), false) => format!("{app} · {}", snap.call.channel_label),
        (Some(app), true) => app.clone(),
        (None, _) => "Discord Voice".to_string(),
    };
    gfx.draw_text(&title, FRect::new(body.x + 74.0, body.y + 20.0, body.w - 90.0, 22.0), 13.6, DWRITE_FONT_WEIGHT_SEMI_BOLD, fg, 0, false, false);
    gfx.draw_text(&v.status_text, FRect::new(body.x + 74.0, body.y + 42.0, body.w - 90.0, 32.0), 10.8, DWRITE_FONT_WEIGHT_NORMAL, muted, 0, false, true);

    let by = body.bottom() - 46.0;
    let conn_r = FRect::new(body.x + 16.0, by, (body.w - 40.0) * 0.56, 32.0);
    let open_r = FRect::new(conn_r.right() + 8.0, by, (body.w - 40.0) * 0.44, 32.0);
    gfx.fill_rr(conn_r, 16.0, Rgba::new(88, 101, 242, 205));
    gfx.draw_text(if v.configured { "Connect Discord RPC" } else { "Link in Settings" }, conn_r, 11.4, DWRITE_FONT_WEIGHT_SEMI_BOLD, Rgba::white(255), 1, false, false);
    gfx.fill_rr(open_r, 16.0, Rgba::white(28));
    gfx.stroke_rr(open_r, 16.0, 0.9, Rgba::white(42));
    gfx.draw_text("Focus Discord", open_r, 11.4, DWRITE_FONT_WEIGHT_MEDIUM, fg, 1, false, false);
    hits.push(HitTarget { rect: conn_r, action: HitAction::CallConnectRpc });
    hits.push(HitTarget { rect: open_r, action: HitAction::CallOpenDiscord });
}

#[allow(clippy::too_many_arguments)]
fn draw_files_panel(
    gfx: &mut Renderer,
    snap: &DrawSnapshot<'_>,
    body: FRect,
    card_fill: Rgba,
    card_stroke: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    fg: Rgba,
    muted: Rgba,
    hits: &mut Vec<HitTarget>,
) {
    let add_r = FRect::new(body.right() - 122.0, body.y, 62.0, 26.0);
    let clr_r = FRect::new(body.right() - 54.0, body.y, 54.0, 26.0);
    gfx.draw_text("Drag files onto Notch to hold", FRect::new(body.x + 2.0, body.y, add_r.x - body.x - 10.0, 26.0), 11.6, DWRITE_FONT_WEIGHT_MEDIUM, muted, 0, false, false);
    gfx.fill_rr(add_r, 8.0, accent);
    gfx.draw_text("+ Add", add_r, 11.4, DWRITE_FONT_WEIGHT_SEMI_BOLD, on_accent, 1, false, false);
    gfx.fill_rr(clr_r, 8.0, Rgba::white(22));
    gfx.stroke_rr(clr_r, 8.0, 0.9, card_stroke);
    gfx.draw_text("Clear", clr_r, 11.2, DWRITE_FONT_WEIGHT_MEDIUM, muted, 1, false, false);
    hits.push(HitTarget { rect: add_r, action: HitAction::ShelfAddDialog });
    hits.push(HitTarget { rect: clr_r, action: HitAction::ShelfClear });

    let clip_h = 30.0;
    let list_r = FRect::new(body.x, body.y + 34.0, body.w, (body.h - 34.0 - clip_h - 8.0).max(50.0));
    gfx.fill_rr(list_r, 14.0, card_fill);
    gfx.stroke_rr(list_r, 14.0, 1.0, card_stroke);

    if snap.shelf.is_empty() {
        gfx.draw_text("Shelf is empty — drop files from Explorer or click + Add", list_r, 11.8, DWRITE_FONT_WEIGHT_NORMAL, muted, 1, false, true);
    } else {
        let row_h = 30.0;
        let max_rows = ((list_r.h - 10.0) / row_h).floor().max(1.0) as usize;
        for (i, item) in snap.shelf.iter().take(max_rows).enumerate() {
            let y = list_r.y + 6.0 + i as f32 * row_h;
            let badge = FRect::new(list_r.x + 10.0, y + 6.0, 18.0, 18.0);
            gfx.fill_rr(badge, 5.0, accent.with_alpha(48));
            gfx.draw_text(if item.is_image { "I" } else { "F" }, badge, 9.8, DWRITE_FONT_WEIGHT_BOLD, accent, 1, false, false);

            let open_r = FRect::new(badge.right() + 8.0, y + 1.0, list_r.w - 156.0, row_h - 2.0);
            gfx.draw_text(&item.name, open_r, 11.8, DWRITE_FONT_WEIGHT_NORMAL, fg, 0, false, false);
            hits.push(HitTarget { rect: open_r, action: HitAction::ShelfOpen(i) });

            gfx.draw_text(&item.size_label, FRect::new(list_r.right() - 120.0, y, 56.0, row_h), 10.0, DWRITE_FONT_WEIGHT_NORMAL, muted, 2, true, false);
            let rev_r = FRect::new(list_r.right() - 56.0, y + 5.0, 24.0, 20.0);
            let del_r = FRect::new(list_r.right() - 28.0, y + 5.0, 20.0, 20.0);
            gfx.draw_text("↗", rev_r, 12.0, DWRITE_FONT_WEIGHT_MEDIUM, accent, 1, false, false);
            gfx.draw_text("×", del_r, 13.5, DWRITE_FONT_WEIGHT_NORMAL, muted, 1, false, false);
            hits.push(HitTarget { rect: rev_r, action: HitAction::ShelfReveal(i) });
            hits.push(HitTarget { rect: del_r, action: HitAction::ShelfRemove(i) });
        }
    }

    // Bottom RAM-only clipboard preview strip
    let cr = FRect::new(body.x, body.bottom() - clip_h, body.w, clip_h);
    gfx.fill_rr(cr, 10.0, card_fill);
    gfx.stroke_rr(cr, 10.0, 0.9, card_stroke);
    let txt = snap.clip_preview.unwrap_or("Clipboard empty (RAM-only peek)");
    gfx.draw_text("CLIP", FRect::new(cr.x + 10.0, cr.y, 38.0, cr.h), 9.6, DWRITE_FONT_WEIGHT_BOLD, accent, 0, false, false);
    gfx.draw_text(txt, FRect::new(cr.x + 48.0, cr.y, cr.w - 60.0, cr.h), 11.0, DWRITE_FONT_WEIGHT_NORMAL, if snap.clip_preview.is_some() { fg } else { muted }, 0, false, false);
}

#[allow(clippy::too_many_arguments)]
fn draw_clips_panel(
    gfx: &mut Renderer,
    snap: &DrawSnapshot<'_>,
    body: FRect,
    card_fill: Rgba,
    card_stroke: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    fg: Rgba,
    muted: Rgba,
    hits: &mut Vec<HitTarget>,
) {
    let snip_r = FRect::new(body.x, body.y, 118.0, 26.0);
    let fold_r = FRect::new(snip_r.right() + 6.0, body.y, 92.0, 26.0);
    let ref_r = FRect::new(fold_r.right() + 6.0, body.y, 68.0, 26.0);
    gfx.fill_rr(snip_r, 8.0, accent);
    gfx.draw_text("Snip (Win+Shift+S)", snip_r, 10.6, DWRITE_FONT_WEIGHT_SEMI_BOLD, on_accent, 1, false, false);
    gfx.fill_rr(fold_r, 8.0, Rgba::white(22));
    gfx.stroke_rr(fold_r, 8.0, 0.9, card_stroke);
    gfx.draw_text("Open Folder", fold_r, 10.8, DWRITE_FONT_WEIGHT_MEDIUM, fg, 1, false, false);
    gfx.fill_rr(ref_r, 8.0, Rgba::white(22));
    gfx.stroke_rr(ref_r, 8.0, 0.9, card_stroke);
    gfx.draw_text("Refresh", ref_r, 10.8, DWRITE_FONT_WEIGHT_MEDIUM, muted, 1, false, false);
    gfx.draw_text("Local only", FRect::new(body.right() - 88.0, body.y, 84.0, 26.0), 10.2, DWRITE_FONT_WEIGHT_NORMAL, muted, 2, false, false);
    hits.push(HitTarget { rect: snip_r, action: HitAction::ClipSnip });
    hits.push(HitTarget { rect: fold_r, action: HitAction::ClipOpenFolder });
    hits.push(HitTarget { rect: ref_r, action: HitAction::ClipRefresh });

    let grid = FRect::new(body.x, body.y + 34.0, body.w, (body.h - 34.0).max(60.0));
    if snap.clips.is_empty() {
        gfx.fill_rr(grid, 14.0, card_fill);
        gfx.stroke_rr(grid, 14.0, 1.0, card_stroke);
        gfx.draw_text("No local captures yet — press Snip (Win+Shift+S)", grid, 12.0, DWRITE_FONT_WEIGHT_NORMAL, muted, 1, false, true);
        return;
    }

    let cols = 3usize;
    let rows = 2usize;
    let gap = 8.0;
    let cw = (grid.w - gap * (cols as f32 - 1.0)) / cols as f32;
    let ch = (grid.h - gap * (rows as f32 - 1.0)) / rows as f32;

    for (i, clip) in snap.clips.iter().take(6).enumerate() {
        let col = i % cols;
        let row = i / cols;
        let cr = FRect::new(grid.x + col as f32 * (cw + gap), grid.y + row as f32 * (ch + gap), cw, ch);
        gfx.fill_rr(cr, 12.0, card_fill);
        gfx.stroke_rr(cr, 12.0, 1.0, card_stroke);

        let thumb_r = FRect::new(cr.x + 6.0, cr.y + 6.0, cr.w - 12.0, (cr.h - 34.0).max(24.0));
        if clip.thumb_pbgra.is_none() || !gfx.draw_clip_thumb_rounded(clip.thumb_id, thumb_r, 8.0) {
            gfx.fill_rr(thumb_r, 8.0, accent.with_alpha(38));
            gfx.draw_text(if clip.is_video { "VIDEO" } else { "IMG" }, thumb_r, 10.6, DWRITE_FONT_WEIGHT_BOLD, accent, 1, false, false);
        }
        gfx.draw_text(&clip.name, FRect::new(cr.x + 8.0, thumb_r.bottom() + 2.0, cr.w - 30.0, 14.0), 9.8, DWRITE_FONT_WEIGHT_MEDIUM, fg, 0, false, false);
        gfx.draw_text(&clip.meta_label, FRect::new(cr.x + 8.0, thumb_r.bottom() + 14.0, cr.w - 30.0, 12.0), 8.6, DWRITE_FONT_WEIGHT_NORMAL, muted, 0, true, false);
        let rev_r = FRect::new(cr.right() - 22.0, thumb_r.bottom() + 4.0, 18.0, 18.0);
        gfx.draw_text("↗", rev_r, 11.0, DWRITE_FONT_WEIGHT_MEDIUM, accent, 1, false, false);
        hits.push(HitTarget { rect: FRect::new(cr.x, cr.y, cr.w - 22.0, cr.h), action: HitAction::ClipOpen(i) });
        hits.push(HitTarget { rect: rev_r, action: HitAction::ClipReveal(i) });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_music_panel(
    gfx: &mut Renderer,
    snap: &DrawSnapshot<'_>,
    body: FRect,
    card_fill: Rgba,
    card_stroke: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    fg: Rgba,
    muted: Rgba,
    hits: &mut Vec<HitTarget>,
) -> Option<FRect> {
    let has_lyrics = snap.lyrics_shown && snap.lyrics.map(|v| !v.is_empty()).unwrap_or(false);
    gfx.fill_rr(body, 16.0, card_fill);
    gfx.stroke_rr(body, 16.0, 1.0, card_stroke);

    // Compact wide split: left column = song + controls, right column = synced lyrics!
    let left_w = if has_lyrics { (body.w * 0.56).round() } else { body.w };
    let left = FRect::new(body.x, body.y, left_w, body.h);

    let art = FRect::new(left.x + 12.0, left.y + 12.0, 66.0, 66.0);
    if !gfx.draw_cover_rounded(art, 12.0, 1.0) {
        gfx.fill_rr(art, 12.0, accent.with_alpha(48));
        draw_panel_icon(gfx, art.cx(), art.cy(), NotchPanel::Music, accent);
    }
    gfx.stroke_rr(art, 12.0, 0.9, Rgba::white(28));

    let tx = art.right() + 12.0;
    let tw = (left.right() - 12.0 - tx).max(60.0);
    let title = if snap.media.active && !snap.media.title.is_empty() {
        snap.media.title.as_str()
    } else {
        "Nothing playing"
    };
    let sub = if snap.media.active {
        let app = snap.media.app_name.trim();
        match (snap.media.artist.trim().is_empty(), app.is_empty()) {
            (false, false) => format!("{} · {}", snap.media.artist.trim(), app),
            (false, true) => snap.media.artist.trim().to_string(),
            (true, false) => app.to_string(),
            (true, true) => String::new(),
        }
    } else {
        "Play music in any Windows app".to_string()
    };
    // Keep switcher pill cleanly separated from tall Arabic/English titles & artist line!
    let has_multi = snap.media.session_count > 1;
    let sw_w = 72.0_f32;
    let title_w = if has_multi { (tw - sw_w - 8.0).max(60.0) } else { tw };
    gfx.draw_text(title, FRect::new(tx, left.y + 10.0, title_w, 22.0), 13.8, DWRITE_FONT_WEIGHT_SEMI_BOLD, fg, 0, false, false);
    gfx.draw_text(&sub, FRect::new(tx, left.y + 33.0, title_w, 17.0), 11.2, DWRITE_FONT_WEIGHT_NORMAL, muted, 0, false, false);
    if has_multi {
        let sw_r = FRect::new(left.right() - 12.0 - sw_w, left.y + 14.0, sw_w, 24.0);
        gfx.fill_rr(sw_r, 12.0, Rgba::white(26));
        gfx.stroke_rr(sw_r, 12.0, 0.9, Rgba::white(54));
        let prev_s = FRect::new(sw_r.x, sw_r.y, 22.0, sw_r.h);
        let next_s = FRect::new(sw_r.right() - 22.0, sw_r.y, 22.0, sw_r.h);
        let hp = snap.hovered_pt.map(|(x, y)| prev_s.contains(x, y)).unwrap_or(false);
        let hn = snap.hovered_pt.map(|(x, y)| next_s.contains(x, y)).unwrap_or(false);
        if hp { gfx.fill_rr(prev_s.shrink(1.5), 10.5, accent.with_alpha(95)); }
        if hn { gfx.fill_rr(next_s.shrink(1.5), 10.5, accent.with_alpha(95)); }
        // Crisp drawn vector chevron arrows (`<` / `>`) — never squished font dots!
        let plx = prev_s.cx();
        let ply = prev_s.cy();
        gfx.line(plx + 2.2, ply - 4.0, plx - 2.0, ply, 1.8, if hp { on_accent } else { fg });
        gfx.line(plx - 2.0, ply, plx + 2.2, ply + 4.0, 1.8, if hp { on_accent } else { fg });
        let nrx = next_s.cx();
        let nry = next_s.cy();
        gfx.line(nrx - 2.2, nry - 4.0, nrx + 2.0, nry, 1.8, if hn { on_accent } else { fg });
        gfx.line(nrx + 2.0, nry, nrx - 2.2, nry + 4.0, 1.8, if hn { on_accent } else { fg });
        gfx.draw_text(
            &format!("{}/{}", snap.media.session_idx + 1, snap.media.session_count),
            FRect::new(sw_r.x + 20.0, sw_r.y, sw_r.w - 40.0, sw_r.h),
            10.2,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            fg,
            1,
            true,
            false,
        );
        hits.push(HitTarget { rect: prev_s.expand(2.0, 4.0), action: HitAction::MediaSessionPrev });
        hits.push(HitTarget { rect: next_s.expand(2.0, 4.0), action: HitAction::MediaSessionNext });
    }

    // Transport buttons + Equalizer
    let by = left.y + 53.0;
    let prev_r = FRect::new(tx, by, 25.0, 25.0);
    let play_r = FRect::new(tx + 32.0, by - 2.0, 29.0, 29.0);
    let next_r = FRect::new(tx + 68.0, by, 25.0, 25.0);
    gfx.fill_ellipse(prev_r.cx(), prev_r.cy(), 12.5, 12.5, Rgba::white(26));
    gfx.fill_ellipse(play_r.cx(), play_r.cy(), 14.5, 14.5, accent);
    gfx.fill_ellipse(next_r.cx(), next_r.cy(), 12.5, 12.5, Rgba::white(26));
    draw_transport_prev(gfx, prev_r.cx(), prev_r.cy(), fg);
    draw_transport_play_pause(gfx, play_r.cx(), play_r.cy(), snap.media.playing, on_accent);
    draw_transport_next(gfx, next_r.cx(), next_r.cy(), fg);
    hits.push(HitTarget { rect: prev_r, action: HitAction::MediaPrev });
    hits.push(HitTarget { rect: play_r, action: HitAction::MediaPlayPause });
    hits.push(HitTarget { rect: next_r, action: HitAction::MediaNext });

    if next_r.right() + 48.0 <= left.right() {
        draw_equalizer(gfx, next_r.right() + 14.0, play_r.cy(), 5, 16.0, accent, snap.elapsed_s, snap.media.playing);
    }

    // Interactive seekable progress bar + scrubber knob + timestamps
    let pos_s = snap.media.current_pos_secs();
    let dur_s = snap.media.dur_secs;
    let frac = if dur_s > 0.5 { (pos_s / dur_s).clamp(0.0, 1.0) } else { 0.0 };
    let bar = FRect::new(left.x + 12.0, left.bottom() - 29.0, left.w - 24.0, 5.0);
    let hit_bar = bar.expand(4.0, 10.0);
    let bar_hov = dur_s > 0.5 && snap.hovered_pt.map(|(x, y)| hit_bar.contains(x, y)).unwrap_or(false);
    gfx.fill_rr(bar, 2.5, Rgba::white(if bar_hov { 62 } else { 38 }));
    if frac > 0.004 {
        gfx.fill_rr(FRect::new(bar.x, bar.y, bar.w * frac, bar.h), 2.5, accent);
    }
    if dur_s > 0.5 {
        let kx = bar.x + bar.w * frac;
        let ky = bar.cy();
        if bar_hov {
            gfx.fill_ellipse(kx, ky, 9.0, 9.0, accent.with_alpha(72));
        }
        gfx.fill_ellipse(kx, ky, if bar_hov { 5.8 } else { 4.2 }, if bar_hov { 5.8 } else { 4.2 }, Rgba::white(255));
        gfx.stroke_ellipse(kx, ky, if bar_hov { 5.8 } else { 4.2 }, if bar_hov { 5.8 } else { 4.2 }, 1.5, accent);
        hits.push(HitTarget { rect: hit_bar, action: HitAction::MediaSeek });
    }
    gfx.draw_text(&format_mm_ss(pos_s), FRect::new(bar.x, bar.bottom() + 4.0, 56.0, 16.0), 10.4, DWRITE_FONT_WEIGHT_NORMAL, muted, 0, true, false);
    gfx.draw_text(&format_mm_ss(dur_s), FRect::new(bar.right() - 56.0, bar.bottom() + 4.0, 56.0, 16.0), 10.4, DWRITE_FONT_WEIGHT_NORMAL, muted, 2, true, false);

    // Side-by-side Synced Lyrics column (right next to the song — keeps Island sleek & compact!)
    if has_lyrics {
        let div_x = left.right();
        gfx.line(div_x, body.y + 12.0, div_x, body.bottom() - 12.0, 1.0, card_stroke);

        let right = FRect::new(div_x + 12.0, body.y + 10.0, (body.right() - div_x - 24.0).max(80.0), body.h - 20.0);
        let lines = snap.lyrics.unwrap_or(&[]);
        let active_idx = lines
            .iter()
            .enumerate()
            .rev()
            .find(|(_, l)| l.time_secs <= pos_s + 0.08)
            .map(|(i, _)| i)
            .unwrap_or(0);
        let start = active_idx.saturating_sub(2);
        let end = (start + 5).min(lines.len());
        let row_h = (right.h - 4.0) / 5.0;
        for (slot, i) in (start..end).enumerate() {
            let is_cur = i == active_idx;
            let row_r = FRect::new(right.x, right.y + 2.0 + slot as f32 * row_h, right.w, row_h);
            gfx.draw_text(
                &lines[i].text,
                row_r,
                if is_cur { 12.2 } else { 10.8 },
                if is_cur { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
                if is_cur { accent } else { muted.scale_alpha(0.68) },
                1,
                false,
                false,
            );
        }
    }
    if dur_s > 0.5 { Some(bar) } else { None }
}

#[allow(clippy::too_many_arguments)]
fn draw_todo_panel(
    gfx: &mut Renderer,
    snap: &DrawSnapshot<'_>,
    body: FRect,
    card_fill: Rgba,
    card_stroke: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    fg: Rgba,
    muted: Rgba,
    is_light: bool,
    hits: &mut Vec<HitTarget>,
) {
    let input_h = 34.0;
    let add_w = 56.0;
    let input_r = FRect::new(body.x, body.y, body.w - add_w - 8.0, input_h);
    let add_r = FRect::new(input_r.right() + 8.0, body.y, add_w, input_h);

    gfx.fill_rr(input_r, 10.0, card_fill);
    gfx.stroke_rr(input_r, 10.0, if snap.todo_focused { 1.4 } else { 1.0 }, if snap.todo_focused { accent } else { card_stroke });
    let disp = if snap.todo_input.is_empty() {
        "Add a task…"
    } else if snap.todo_focused && ((snap.elapsed_s * 2.0) as i32 % 2 == 0) {
        &format!("{}|", snap.todo_input)
    } else {
        snap.todo_input
    };
    gfx.draw_text(
        disp,
        FRect::new(input_r.x + 12.0, input_r.y, input_r.w - 20.0, input_r.h),
        12.4,
        DWRITE_FONT_WEIGHT_NORMAL,
        if snap.todo_input.is_empty() { muted } else { fg },
        0,
        false,
        false,
    );
    hits.push(HitTarget { rect: input_r, action: HitAction::TodoFocusInput });

    gfx.fill_rr(add_r, 10.0, accent);
    gfx.draw_text("Add", add_r, 12.2, DWRITE_FONT_WEIGHT_SEMI_BOLD, on_accent, 1, false, false);
    hits.push(HitTarget { rect: add_r, action: HitAction::TodoAdd });

    let list_r = FRect::new(body.x, input_r.bottom() + 10.0, body.w, (body.bottom() - input_r.bottom() - 10.0).max(40.0));
    gfx.fill_rr(list_r, 14.0, card_fill);
    gfx.stroke_rr(list_r, 14.0, 1.0, card_stroke);

    if snap.todos.is_empty() {
        gfx.draw_text("No tasks yet — click above & type", list_r, 12.0, DWRITE_FONT_WEIGHT_NORMAL, muted, 1, false, false);
        return;
    }

    let row_h = 32.0;
    let first_y = list_r.y + 8.0 - snap.todo_scroll;
    if gfx.push_pill_clip(list_r.shrink(2.0), 12.0, 12.0, 12.0, 12.0, 1.0).is_some() {
        for (idx, item) in snap.todos.iter().enumerate() {
            let y = first_y + idx as f32 * row_h;
            if y + row_h < list_r.y || y > list_r.bottom() {
                continue;
            }
            let chk = FRect::new(list_r.x + 12.0, y + 7.0, 18.0, 18.0);
            if item.done {
                gfx.fill_rr(chk, 5.0, accent);
                gfx.line(chk.x + 4.5, chk.cy(), chk.cx() - 1.0, chk.bottom() - 4.5, 1.7, on_accent);
                gfx.line(chk.cx() - 1.0, chk.bottom() - 4.5, chk.right() - 4.0, chk.y + 5.0, 1.7, on_accent);
            } else {
                gfx.stroke_rr(chk, 5.0, 1.2, if is_light { Rgba::new(15, 23, 42, 95) } else { Rgba::white(95) });
            }
            hits.push(HitTarget { rect: FRect::new(list_r.x + 6.0, y + 2.0, list_r.w - 44.0, row_h - 4.0), action: HitAction::TodoToggle(idx) });

            let txt_col = if item.done { muted.scale_alpha(0.6) } else { fg };
            gfx.draw_text(&item.text, FRect::new(chk.right() + 10.0, y, list_r.w - 80.0, row_h), 12.4, DWRITE_FONT_WEIGHT_NORMAL, txt_col, 0, false, false);
            if item.done {
                let est_w = (item.text.chars().count() as f32 * 6.5).min(list_r.w - 86.0).max(20.0);
                gfx.line(chk.right() + 10.0, y + row_h * 0.5, chk.right() + 10.0 + est_w, y + row_h * 0.5, 0.9, muted.scale_alpha(0.5));
            }
            let del = FRect::new(list_r.right() - 32.0, y + 6.0, 20.0, 20.0);
            gfx.draw_text("×", del, 14.0, DWRITE_FONT_WEIGHT_NORMAL, muted, 1, false, false);
            hits.push(HitTarget { rect: del, action: HitAction::TodoDelete(idx) });
        }
        gfx.pop_layer();
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_focus_panel(
    gfx: &mut Renderer,
    snap: &DrawSnapshot<'_>,
    body: FRect,
    card_fill: Rgba,
    card_stroke: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    fg: Rgba,
    muted: Rgba,
    hits: &mut Vec<HitTarget>,
) {
    gfx.fill_rr(body, 16.0, card_fill);
    gfx.stroke_rr(body, 16.0, 1.0, card_stroke);

    // Crisp dot-matrix LED Focus Ring + Countdown!
    let cx = body.x + 84.0;
    let cy = body.cy();
    let rad = 54.0;
    gfx.fill_ellipse(cx, cy, rad + 1.0, rad + 1.0, Rgba::new(8, 12, 22, 62));
    gfx.stroke_ellipse(cx, cy, rad, rad, 5.2, Rgba::white(28));
    if snap.focus_frac > 0.005 {
        gfx.stroke_arc(cx, cy, rad, -90.0, 360.0 * snap.focus_frac, 5.6, accent);
    }
    draw_dot_matrix_text(gfx, snap.focus_text, cx, cy, 2.72, fg, accent, snap.focus_running, snap.elapsed_s);

    let rx = body.x + 162.0;
    let rw = (body.right() - 18.0 - rx).max(80.0);
    let badge_col = if snap.focus_running { Rgba::rgb(52, 211, 153) } else { accent };
    gfx.fill_ellipse(rx + 4.5, body.y + 28.0, 3.4, 3.4, badge_col);
    gfx.draw_text(
        if snap.focus_running { "Focus session active" } else { "Ready for a sprint" },
        FRect::new(rx + 14.0, body.y + 17.0, rw - 14.0, 22.0),
        13.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        fg,
        0,
        false,
        false,
    );

    let py = body.y + 49.0;
    for (i, mins) in [25_u32, 15, 5].iter().enumerate() {
        let cr = FRect::new(rx + i as f32 * 56.0, py, 50.0, 27.0);
        let active = snap.focus_text.starts_with(&format!("{mins:02}:"));
        let hov = snap.hovered_pt.map(|(x, y)| cr.contains(x, y)).unwrap_or(false);
        gfx.fill_rr(cr, 8.5, if active { accent.with_alpha(58) } else if hov { Rgba::white(38) } else { Rgba::white(22) });
        gfx.stroke_rr(cr, 8.5, 0.9, if active { accent.with_alpha(190) } else { card_stroke });
        gfx.draw_text(&format!("{mins}m"), cr, 11.4, DWRITE_FONT_WEIGHT_SEMI_BOLD, if active { accent } else { fg }, 1, true, false);
        hits.push(HitTarget { rect: cr, action: HitAction::FocusPreset(*mins) });
    }

    let btn_y = body.y + 89.0;
    let start_r = FRect::new(rx, btn_y, 96.0, 34.0);
    let reset_r = FRect::new(start_r.right() + 8.0, btn_y, 68.0, 34.0);
    gfx.fill_rr(start_r, 17.0, accent);
    gfx.draw_text(if snap.focus_running { "Pause" } else { "Start" }, start_r, 12.6, DWRITE_FONT_WEIGHT_SEMI_BOLD, on_accent, 1, false, false);
    gfx.fill_rr(reset_r, 17.0, Rgba::white(24));
    gfx.stroke_rr(reset_r, 17.0, 0.9, card_stroke);
    gfx.draw_text("Reset", reset_r, 12.0, DWRITE_FONT_WEIGHT_MEDIUM, muted, 1, false, false);
    hits.push(HitTarget { rect: start_r, action: HitAction::FocusToggle });
    hits.push(HitTarget { rect: reset_r, action: HitAction::FocusReset });
}

fn dot_matrix_glyph(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        'A' | 'a' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'P' | 'p' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'M' | 'm' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        ' ' => [0; 7],
        _ => [0; 7],
    }
}

/// Renders crisp circular LED dot-matrix digits (`5×7` grid) centered at `(cx, cy)`.
#[allow(clippy::too_many_arguments)]
fn draw_dot_matrix_text(
    gfx: &Renderer,
    text: &str,
    cx: f32,
    cy: f32,
    pitch: f32,
    fg: Rgba,
    accent: Rgba,
    running: bool,
    elapsed_s: f32,
) {
    let chars: Vec<char> = text.chars().collect();
    let cols_per = |c: char| match c {
        ':' | ' ' => 2.6,
        _ => 5.0,
    };
    let gap = 1.4_f32;
    let total_cols: f32 = chars.iter().map(|c| cols_per(*c)).sum::<f32>()
        + gap * (chars.len().saturating_sub(1) as f32);
    let mut x0 = cx - total_cols * pitch * 0.5;
    let y0 = cy - 7.0 * pitch * 0.5;
    let dot_r = pitch * 0.39;
    let colon_on = !running || (elapsed_s * 2.0) as u32 % 2 == 0;
    let dim_col = fg.with_alpha(24);
    let lit_col = if running { fg } else { fg.with_alpha(244) };
    let glow_col = accent.with_alpha(54);

    for ch in chars {
        if ch == ' ' {
            x0 += (cols_per(ch) + gap) * pitch;
            continue;
        }
        let rows = dot_matrix_glyph(ch);
        let is_colon = ch == ':';
        let c_start = if is_colon { 1 } else { 0 };
        let c_end = if is_colon { 4 } else { 5 };
        for (ry, bits) in rows.iter().enumerate() {
            for (ci, col) in (c_start..c_end).enumerate() {
                let on = (bits & (1 << (4 - col))) != 0 && (!is_colon || colon_on);
                let px = x0 + (ci as f32 + 0.5) * pitch;
                let py = y0 + (ry as f32 + 0.5) * pitch;
                if on {
                    gfx.fill_ellipse(px, py, dot_r * 1.55, dot_r * 1.55, glow_col);
                    gfx.fill_ellipse(px, py, dot_r, dot_r, lit_col);
                } else if !is_colon && pitch >= 2.2 {
                    gfx.fill_ellipse(px, py, dot_r * 0.65, dot_r * 0.65, dim_col);
                }
            }
        }
        x0 += (cols_per(ch) + gap) * pitch;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_studio_menu(
    gfx: &mut Renderer,
    snap: &DrawSnapshot<'_>,
    vp_w: f32,
    vp_h: f32,
    tint: [u8; 3],
    accent: Rgba,
    on_accent: Rgba,
    fg: Rgba,
    muted: Rgba,
    rim: [u8; 3],
    is_light: bool,
    hits: &mut Vec<HitTarget>,
) -> (FRect, Option<FRect>) {
    let mw = 352.0;
    let mh = if snap.theme == NotchTheme::Custom { 332.0 } else { 282.0 };
    let mx = ((vp_w - mw) * 0.5).max(8.0);
    let my = (snap.notch_rect.bottom() + 8.0).min(vp_h - mh - 6.0);
    let mr = FRect::new(mx, my, mw, mh);

    gfx.fill_rr(mr, 18.0, Rgba::new(tint[0], tint[1], tint[2], if is_light { 242 } else { 236 }));
    gfx.stroke_rr(mr, 18.0, 1.0, Rgba::new(rim[0], rim[1], rim[2], if is_light { 165 } else { 122 }));

    let pad = 14.0;
    gfx.draw_text("Notch Studio", FRect::new(mx + pad, my + 10.0, 180.0, 20.0), 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, fg, 0, false, false);

    // 3 Shapes row
    let sy = my + 36.0;
    let sw = (mw - pad * 2.0 - 12.0) / 3.0;
    for (i, s) in NotchShape::ALL.iter().enumerate() {
        let sr = FRect::new(mx + pad + i as f32 * (sw + 6.0), sy, sw, 26.0);
        let sel = snap.shape == *s;
        gfx.fill_rr(sr, 8.0, if sel { accent } else { Rgba::white(24) });
        gfx.draw_text(s.label(false), sr, 11.4, DWRITE_FONT_WEIGHT_MEDIUM, if sel { on_accent } else { fg }, 1, false, false);
        hits.push(HitTarget { rect: sr, action: HitAction::SetShape(*s) });
    }

    // 12 Theme Swatches (4×3 clean grid, includes upgraded Carbon, Pearl + Ocean/Sakura/Cyber + Custom!)
    let gy = sy + 36.0;
    let cw = (mw - pad * 2.0 - 18.0) / 4.0;
    for (i, t) in NotchTheme::ALL.iter().enumerate() {
        let col = i % 4;
        let row = i / 4;
        let tr = FRect::new(mx + pad + col as f32 * (cw + 6.0), gy + row as f32 * 30.0, cw, 25.0);
        let sel = snap.theme == *t;
        let (tt, ta) = if *t == NotchTheme::Custom {
            let c = parse_hex_rgb(snap.custom_hex);
            (mix_rgb([12, 16, 26], c, 0.30), c)
        } else {
            let (p0, _p1, p2, _p3, _pa, _pl) = t.palette();
            (p0, p2)
        };
        gfx.fill_rr(tr, 8.0, Rgba::new(tt[0], tt[1], tt[2], 238));
        // Show rich dual-tone dot on flowing signature themes so moving colors stand out!
        if matches!(*t, NotchTheme::Aurora | NotchTheme::VioletNebula | NotchTheme::RoseSunset | NotchTheme::Ocean | NotchTheme::Sakura) {
            let (_st, sg1, sg2, _sa, _sr, _sl) = theme_colors(*t, snap.custom_hex, snap.elapsed_s, 1);
            gfx.fill_ellipse(tr.x + 12.6, tr.cy() + 1.4, 3.8, 3.8, Rgba::rgb(sg2[0], sg2[1], sg2[2]));
            gfx.fill_ellipse(tr.x + 9.8, tr.cy() - 1.2, 3.8, 3.8, Rgba::rgb(sg1[0], sg1[1], sg1[2]));
        } else {
            gfx.fill_ellipse(tr.x + 11.0, tr.cy(), 4.5, 4.5, Rgba::rgb(ta[0], ta[1], ta[2]));
        }
        gfx.stroke_rr(tr, 8.0, if sel { 1.7 } else { 0.8 }, if sel { accent } else { Rgba::white(48) });
        let tcol = if *t == NotchTheme::CrystalFrost { Rgba::rgb(15, 23, 42) } else { Rgba::white(242) };
        gfx.draw_text(t.label(false), FRect::new(tr.x + 19.0, tr.y, tr.w - 21.0, tr.h), 10.2, DWRITE_FONT_WEIGHT_MEDIUM, tcol, 0, false, false);
        hits.push(HitTarget { rect: tr, action: HitAction::SetTheme(*t) });
    }

    // Custom Color Rainbow Hue Bar + Quick Dots (only shown when Custom is selected!)
    let mut hue_bar = None;
    if snap.theme == NotchTheme::Custom {
        let hy = gy + 94.0;
        let bar_w = mw - pad * 2.0 - 66.0;
        let bar = FRect::new(mx + pad, hy + 2.0, bar_w, 16.0);
        hue_bar = Some(bar);
        if let Some(lb) = gfx.linear_brush(
            (bar.x, bar.y),
            (bar.right(), bar.y),
            &[
                (0.00, Rgba::rgb(255, 68, 68)),
                (0.17, Rgba::rgb(255, 224, 56)),
                (0.33, Rgba::rgb(74, 222, 128)),
                (0.50, Rgba::rgb(56, 189, 248)),
                (0.67, Rgba::rgb(129, 140, 248)),
                (0.83, Rgba::rgb(232, 121, 249)),
                (1.00, Rgba::rgb(255, 68, 68)),
            ],
        ) {
            unsafe {
                gfx.rt().FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: bar.to_d2d(), radiusX: 8.0, radiusY: 8.0 },
                    &lb,
                );
            }
        }
        gfx.stroke_rr(bar, 8.0, 0.9, Rgba::white(70));
        let cur_rgb = parse_hex_rgb(snap.custom_hex);
        let cur_h = rgb_to_hue(cur_rgb);
        let thumb_x = bar.x + (cur_h / 360.0).clamp(0.0, 1.0) * bar.w;
        gfx.fill_ellipse(thumb_x, bar.cy(), 8.5, 8.5, Rgba::rgb(cur_rgb[0], cur_rgb[1], cur_rgb[2]));
        gfx.stroke_ellipse(thumb_x, bar.cy(), 8.5, 8.5, 2.0, Rgba::white(255));
        hits.push(HitTarget { rect: bar.expand(2.0, 4.0), action: HitAction::SetCustomHueBar });

        gfx.draw_text(
            snap.custom_hex,
            FRect::new(bar.right() + 8.0, hy, 58.0, 20.0),
            10.2,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            fg,
            2,
            true,
            false,
        );

        let dy = hy + 30.0;
        let step = (mw - pad * 2.0) / CUSTOM_QUICK_HEX.len() as f32;
        for (i, hx) in CUSTOM_QUICK_HEX.iter().enumerate() {
            let dr = FRect::new(mx + pad + i as f32 * step + (step - 18.0) * 0.5, dy - 9.0, 18.0, 18.0);
            let c = parse_hex_rgb(hx);
            gfx.fill_ellipse(dr.cx(), dr.cy(), 7.0, 7.0, Rgba::rgb(c[0], c[1], c[2]));
            if snap.custom_hex.eq_ignore_ascii_case(hx) {
                gfx.stroke_ellipse(dr.cx(), dr.cy(), 8.8, 8.8, 1.6, fg);
            }
            hits.push(HitTarget { rect: dr, action: HitAction::SetCustomPreset(i) });
        }
    }

    // Clean 3-row customization block: Motion, Glass Density, Open Mode
    let row_lbl_w = 78.0;
    let seg_gap = 5.0;
    let seg3_w = ((mw - pad * 2.0 - row_lbl_w - seg_gap * 2.0) / 3.0).max(52.0);
    let seg3_x0 = mx + pad + row_lbl_w;

    // Motion row (Still / Drift / Vivid)
    let mot_y = mr.bottom() - 108.0;
    gfx.draw_text("Color Flow", FRect::new(mx + pad, mot_y, row_lbl_w - 4.0, 23.0), 10.2, DWRITE_FONT_WEIGHT_MEDIUM, muted, 0, false, false);
    for (i, (lbl, mode)) in [("Still", 0u8), ("Drift", 1u8), ("Vivid", 2u8)].iter().enumerate() {
        let rr = FRect::new(seg3_x0 + i as f32 * (seg3_w + seg_gap), mot_y, seg3_w, 23.0);
        let active = snap.flow_mode == *mode;
        let hov = snap.hovered_pt.map(|(px, py)| rr.contains(px, py)).unwrap_or(false);
        gfx.fill_rr(rr, 7.0, if active { accent } else { Rgba::white(if hov { 34 } else { 20 }) });
        gfx.stroke_rr(rr, 7.0, 0.8, if active { accent.with_alpha(220) } else { Rgba::white(if hov { 72 } else { 36 }) });
        gfx.draw_text(lbl, rr, 10.2, DWRITE_FONT_WEIGHT_MEDIUM, if active { on_accent } else { fg }, 1, false, false);
        hits.push(HitTarget { rect: rr, action: HitAction::SetFlowMode(*mode) });
    }

    // Glass density row (Sheer / Frosted / Solid)
    let den_y = mr.bottom() - 80.0;
    gfx.draw_text("Glass", FRect::new(mx + pad, den_y, row_lbl_w - 4.0, 23.0), 10.2, DWRITE_FONT_WEIGHT_MEDIUM, muted, 0, false, false);
    for (i, (lbl, den)) in [("Sheer", 0u8), ("Frosted", 1u8), ("Solid", 2u8)].iter().enumerate() {
        let rr = FRect::new(seg3_x0 + i as f32 * (seg3_w + seg_gap), den_y, seg3_w, 23.0);
        let active = snap.glass_density == *den;
        let hov = snap.hovered_pt.map(|(px, py)| rr.contains(px, py)).unwrap_or(false);
        gfx.fill_rr(rr, 7.0, if active { accent } else { Rgba::white(if hov { 34 } else { 20 }) });
        gfx.stroke_rr(rr, 7.0, 0.8, if active { accent.with_alpha(220) } else { Rgba::white(if hov { 72 } else { 36 }) });
        gfx.draw_text(lbl, rr, 10.2, DWRITE_FONT_WEIGHT_MEDIUM, if active { on_accent } else { fg }, 1, false, false);
        hits.push(HitTarget { rect: rr, action: HitAction::SetGlassDensity(*den) });
    }

    // Open mode segmented toggle (normal = Hover opens; Click = hover safely without opening)
    let open_y = mr.bottom() - 52.0;
    gfx.draw_text("Open mode", FRect::new(mx + pad, open_y, row_lbl_w - 4.0, 23.0), 10.2, DWRITE_FONT_WEIGHT_MEDIUM, muted, 0, false, false);
    let seg2_w = ((mw - pad * 2.0 - row_lbl_w - seg_gap) / 2.0).max(60.0);
    let hover_r = FRect::new(seg3_x0, open_y, seg2_w, 23.0);
    let click_r = FRect::new(seg3_x0 + seg2_w + seg_gap, open_y, seg2_w, 23.0);
    for (rr, lbl, active, target_click) in [
        (hover_r, "Hover", !snap.click_to_open, false),
        (click_r, "Click", snap.click_to_open, true),
    ] {
        let hov = snap.hovered_pt.map(|(px, py)| rr.contains(px, py)).unwrap_or(false);
        gfx.fill_rr(rr, 7.0, if active { accent } else { Rgba::white(if hov { 34 } else { 20 }) });
        gfx.stroke_rr(rr, 7.0, 0.8, if active { accent.with_alpha(220) } else { Rgba::white(if hov { 72 } else { 36 }) });
        gfx.draw_text(lbl, rr, 10.2, DWRITE_FONT_WEIGHT_MEDIUM, if active { on_accent } else { fg }, 1, false, false);
        hits.push(HitTarget { rect: rr, action: HitAction::SetClickToOpen(target_click) });
    }

    let hint_y = mr.bottom() - 22.0;
    gfx.draw_text("Right-click · toggle Strip", FRect::new(mx + 10.0, hint_y, mw - 20.0, 16.0), 9.5, DWRITE_FONT_WEIGHT_NORMAL, muted, 1, false, false);
    (mr, hue_bar)
}

#[allow(clippy::too_many_arguments)]
fn draw_member_context_menu(
    gfx: &mut Renderer,
    snap: &DrawSnapshot<'_>,
    member_idx: usize,
    vp_w: f32,
    vp_h: f32,
    tint: [u8; 3],
    accent: Rgba,
    fg: Rgba,
    muted: Rgba,
    rim: [u8; 3],
    is_light: bool,
    hits: &mut Vec<HitTarget>,
) -> Option<FRect> {
    let m = snap.voice.members.get(member_idx)?;
    let has_bot = snap.voice.has_bot_token;
    let cur_ch = snap.voice.channel_id.as_deref().unwrap_or("");
    let other_chs: Vec<(usize, &str)> = snap
        .voice
        .voice_channels
        .iter()
        .enumerate()
        .filter(|(_, (id, _))| id.as_str() != cur_ch)
        .take(4)
        .map(|(i, (_, name))| (i, name.as_str()))
        .collect();

    let mw = 238.0;
    let row_h = 26.0;
    let move_block = if has_bot && !other_chs.is_empty() { 20.0 + other_chs.len().div_ceil(2) as f32 * 24.0 } else { 0.0 };
    let mh = 32.0 + 5.0 * row_h + move_block + (if has_bot { 10.0 } else { 22.0 });
    let mx = ((vp_w - mw) * 0.5).max(8.0);
    let my = (snap.notch_rect.bottom() + 8.0).min(vp_h - mh - 6.0);
    let mr = FRect::new(mx, my, mw, mh);

    gfx.fill_rr(mr, 14.0, Rgba::new(tint[0], tint[1], tint[2], if is_light { 246 } else { 240 }));
    gfx.stroke_rr(mr, 14.0, 1.0, Rgba::new(rim[0], rim[1], rim[2], if is_light { 165 } else { 132 }));

    gfx.draw_text(&m.name, FRect::new(mx + 14.0, my + 8.0, mw - 28.0, 18.0), 12.2, DWRITE_FONT_WEIGHT_SEMI_BOLD, fg, 0, false, false);
    gfx.line(mx + 12.0, my + 28.0, mr.right() - 12.0, my + 28.0, 0.8, Rgba::white(28));

    let items: [(&str, HitAction, bool, bool); 5] = [
        (if m.local_muted { "Local Unmute" } else { "Local Mute" }, HitAction::CallMemberLocalMute(member_idx), true, false),
        (if m.muted { "Server Unmute" } else { "Server Mute" }, HitAction::CallMemberServerMute(member_idx), has_bot, false),
        (if m.deafened { "Server Undeafen" } else { "Server Deafen" }, HitAction::CallMemberServerDeafen(member_idx), has_bot, false),
        ("Disconnect from Voice", HitAction::CallMemberDisconnect(member_idx), has_bot, true),
        ("Kick from Server", HitAction::CallMemberKick(member_idx), has_bot, true),
    ];

    let mut y = my + 32.0;
    for (label, act, enabled, danger) in items {
        let rr = FRect::new(mx + 8.0, y, mw - 16.0, row_h - 2.0);
        let hov = snap.hovered_pt.map(|(px, py)| rr.contains(px, py)).unwrap_or(false);
        if hov {
            gfx.fill_rr(rr, 7.0, if danger { Rgba::new(220, 38, 38, 82) } else { accent.with_alpha(52) });
        }
        let col = if !enabled {
            muted.scale_alpha(0.55)
        } else if danger {
            Rgba::rgb(252, 165, 165)
        } else {
            fg
        };
        gfx.draw_text(label, FRect::new(rr.x + 8.0, rr.y, rr.w - 14.0, rr.h), 11.2, DWRITE_FONT_WEIGHT_MEDIUM, col, 0, false, false);
        hits.push(HitTarget { rect: rr, action: act });
        y += row_h;
    }

    if has_bot && !other_chs.is_empty() {
        gfx.draw_text("Move to channel:", FRect::new(mx + 14.0, y + 2.0, mw - 28.0, 14.0), 9.4, DWRITE_FONT_WEIGHT_MEDIUM, muted, 0, false, false);
        y += 18.0;
        let cw = (mw - 22.0) * 0.5;
        for (idx, (ch_i, ch_name)) in other_chs.iter().enumerate() {
            let cx = mx + 8.0 + (idx % 2) as f32 * (cw + 6.0);
            let cy = y + (idx / 2) as f32 * 24.0;
            let cr = FRect::new(cx, cy, cw, 20.0);
            let hov = snap.hovered_pt.map(|(px, py)| cr.contains(px, py)).unwrap_or(false);
            gfx.fill_rr(cr, 6.0, if hov { accent.with_alpha(80) } else { Rgba::white(20) });
            gfx.draw_text(ch_name, FRect::new(cr.x + 6.0, cr.y, cr.w - 12.0, cr.h), 9.8, DWRITE_FONT_WEIGHT_MEDIUM, fg, 1, false, false);
            hits.push(HitTarget { rect: cr, action: HitAction::CallMemberMove(member_idx, *ch_i) });
        }
    } else if !has_bot {
        gfx.draw_text("Add Bot Token in Settings → Discord", FRect::new(mx + 10.0, mr.bottom() - 18.0, mw - 20.0, 14.0), 9.0, DWRITE_FONT_WEIGHT_NORMAL, muted, 1, false, false);
    }

    Some(mr)
}

#[allow(clippy::too_many_arguments)]
fn draw_equalizer(gfx: &Renderer, x: f32, cy: f32, count: usize, max_h: f32, col: Rgba, t: f32, playing: bool) {
    for i in 0..count {
        let phase = t * 5.8 + i as f32 * 1.15;
        let h = if playing {
            (0.28 + 0.72 * phase.sin().abs()) * max_h
        } else {
            3.0
        };
        gfx.fill_rr(FRect::new(x + i as f32 * 5.0, cy - h * 0.5, 2.8, h), 1.4, col);
    }
}

fn draw_transport_prev(gfx: &Renderer, cx: f32, cy: f32, col: Rgba) {
    gfx.line(cx - 4.0, cy - 4.5, cx - 4.0, cy + 4.5, 1.8, col);
    gfx.line(cx + 3.5, cy - 4.5, cx - 2.0, cy, 1.8, col);
    gfx.line(cx - 2.0, cy, cx + 3.5, cy + 4.5, 1.8, col);
}

fn draw_transport_next(gfx: &Renderer, cx: f32, cy: f32, col: Rgba) {
    gfx.line(cx + 4.0, cy - 4.5, cx + 4.0, cy + 4.5, 1.8, col);
    gfx.line(cx - 3.5, cy - 4.5, cx + 2.0, cy, 1.8, col);
    gfx.line(cx + 2.0, cy, cx - 3.5, cy + 4.5, 1.8, col);
}

fn draw_transport_play_pause(gfx: &Renderer, cx: f32, cy: f32, playing: bool, col: Rgba) {
    if playing {
        gfx.fill_rr(FRect::new(cx - 4.5, cy - 5.5, 3.0, 11.0), 1.0, col);
        gfx.fill_rr(FRect::new(cx + 1.5, cy - 5.5, 3.0, 11.0), 1.0, col);
    } else {
        unsafe {
            if let Ok(geom) = gfx.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = geom.Open() {
                    sink.BeginFigure(D2D_POINT_2F { x: cx - 3.5, y: cy - 5.5 }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(D2D_POINT_2F { x: cx + 5.5, y: cy });
                    sink.AddLine(D2D_POINT_2F { x: cx - 3.5, y: cy + 5.5 });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    if sink.Close().is_ok() {
                        if let Some(b) = gfx.solid_brush(col) {
                            gfx.rt().FillGeometry(&geom, &b, None);
                        }
                    }
                }
            }
        }
    }
}

fn draw_panel_icon(gfx: &Renderer, cx: f32, cy: f32, panel: NotchPanel, col: Rgba) {
    match panel {
        NotchPanel::Call => {
            gfx.stroke_ellipse(cx, cy - 2.0, 3.8, 3.8, 1.4, col);
            gfx.line(cx - 5.5, cy + 5.0, cx + 5.5, cy + 5.0, 1.4, col);
        }
        NotchPanel::Music => {
            gfx.line(cx - 1.5, cy + 3.5, cx - 1.5, cy - 5.0, 1.5, col);
            gfx.line(cx - 1.5, cy - 5.0, cx + 4.5, cy - 3.5, 1.5, col);
            gfx.fill_ellipse(cx - 3.2, cy + 4.0, 2.2, 1.9, col);
        }
        NotchPanel::Files => {
            gfx.stroke_rr(FRect::new(cx - 5.5, cy - 3.5, 11.0, 8.0), 1.8, 1.4, col);
            gfx.line(cx - 5.0, cy - 3.5, cx - 1.0, cy - 5.5, 1.3, col);
        }
        NotchPanel::Todo => {
            for dy in [-3.8_f32, 0.2, 4.2] {
                gfx.fill_ellipse(cx - 4.5, cy + dy, 1.2, 1.2, col);
                gfx.line(cx - 1.2, cy + dy, cx + 5.2, cy + dy, 1.4, col);
            }
        }
        NotchPanel::Focus => {
            gfx.stroke_ellipse(cx, cy, 5.2, 5.2, 1.4, col);
            gfx.line(cx, cy, cx, cy - 3.0, 1.4, col);
            gfx.line(cx, cy, cx + 2.5, cy + 1.2, 1.4, col);
        }
        NotchPanel::Record => {
            gfx.stroke_ellipse(cx, cy, 5.4, 5.4, 1.4, col);
            gfx.fill_ellipse(cx, cy, 2.4, 2.4, col);
        }
        NotchPanel::Notifs => {
            // Clean vector bell silhouette
            gfx.fill_ellipse(cx, cy - 5.2, 1.2, 1.2, col);
            gfx.stroke_ellipse(cx, cy - 0.8, 3.6, 3.8, 1.35, col);
            gfx.line(cx - 5.2, cy + 3.2, cx + 5.2, cy + 3.2, 1.4, col);
            gfx.line(cx - 3.9, cy + 0.6, cx - 5.0, cy + 3.2, 1.3, col);
            gfx.line(cx + 3.9, cy + 0.6, cx + 5.0, cy + 3.2, 1.3, col);
            gfx.fill_ellipse(cx, cy + 5.0, 1.4, 1.1, col);
        }
    }
}

fn format_rel_age(elapsed: std::time::Duration) -> String {
    let s = elapsed.as_secs();
    if s < 10 {
        "now".into()
    } else if s < 60 {
        format!("{s}s ago")
    } else if s < 3600 {
        format!("{}m ago", s / 60)
    } else {
        format!("{}h ago", s / 3600)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_notifs_panel(
    gfx: &mut Renderer,
    snap: &DrawSnapshot<'_>,
    body: FRect,
    card_fill: Rgba,
    card_stroke: Rgba,
    accent: Rgba,
    _on_accent: Rgba,
    fg: Rgba,
    muted: Rgba,
    hits: &mut Vec<HitTarget>,
) {
    // Subheader bar: "Notifications" + count pill + "Clear all"
    let hdr_h = 26.0;
    gfx.draw_text(
        "Notifications",
        FRect::new(body.x + 2.0, body.y, 130.0, hdr_h),
        12.4,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        fg,
        0,
        false,
        false,
    );
    let cnt_txt = if snap.notifs.is_empty() {
        "RAM only".to_string()
    } else {
        format!("{} recent", snap.notifs.len())
    };
    let cnt_w = (cnt_txt.len() as f32 * 5.6 + 14.0).clamp(48.0, 82.0);
    let cnt_r = FRect::new(body.x + 92.0, body.y + 4.5, cnt_w, 17.0);
    gfx.fill_rr(cnt_r, 8.5, Rgba::white(20));
    gfx.stroke_rr(cnt_r, 8.5, 0.7, Rgba::white(38));
    gfx.draw_text(&cnt_txt, cnt_r, 9.2, DWRITE_FONT_WEIGHT_MEDIUM, muted, 1, false, false);

    if !snap.notifs.is_empty() {
        let clr_r = FRect::new(body.right() - 68.0, body.y + 2.0, 68.0, 22.0);
        let clr_hov = snap.hovered_pt.map(|(x, y)| clr_r.contains(x, y)).unwrap_or(false);
        gfx.fill_rr(
            clr_r,
            11.0,
            if clr_hov {
                Rgba::new(244, 63, 94, 58)
            } else {
                Rgba::white(18)
            },
        );
        gfx.stroke_rr(
            clr_r,
            11.0,
            0.8,
            if clr_hov {
                Rgba::new(251, 113, 133, 155)
            } else {
                Rgba::white(42)
            },
        );
        gfx.draw_text(
            "Clear all",
            clr_r,
            10.2,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            if clr_hov { Rgba::rgb(254, 205, 211) } else { fg.with_alpha(215) },
            1,
            false,
            false,
        );
        hits.push(HitTarget { rect: clr_r, action: HitAction::NotifClearAll });
    }

    let list_r = FRect::new(body.x, body.y + hdr_h + 6.0, body.w, (body.h - hdr_h - 6.0).max(40.0));
    if snap.notifs.is_empty() {
        gfx.fill_rr(list_r, 14.0, card_fill);
        gfx.stroke_rr(list_r, 14.0, 0.9, card_stroke);
        let ccx = list_r.cx();
        let ccy = list_r.cy() - 16.0;
        gfx.fill_ellipse(ccx, ccy, 22.0, 22.0, accent.with_alpha(26));
        gfx.stroke_ellipse(ccx, ccy, 22.0, 22.0, 0.9, accent.with_alpha(86));
        draw_panel_icon(gfx, ccx, ccy, NotchPanel::Notifs, accent);
        gfx.draw_text(
            "You're all caught up",
            FRect::new(list_r.x + 12.0, ccy + 28.0, list_r.w - 24.0, 20.0),
            12.2,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            fg,
            1,
            false,
            false,
        );
        gfx.draw_text(
            "Recent notifications appear here · RAM only, clears on exit",
            FRect::new(list_r.x + 12.0, ccy + 48.0, list_r.w - 24.0, 18.0),
            10.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            muted,
            1,
            false,
            false,
        );
        return;
    }

    let row_h = 48.0;
    let gap = 6.0;
    let step = row_h + gap;
    let total_h = snap.notifs.len() as f32 * step - gap;
    let has_scroll = total_h > list_r.h + 1.0;
    let row_w = if has_scroll { list_r.w - 8.0 } else { list_r.w };

    if gfx.push_pill_clip(list_r, 12.0, 12.0, 12.0, 12.0, 1.0).is_some() {
        for (i, item) in snap.notifs.iter().enumerate() {
            let ry = list_r.y + i as f32 * step - snap.notif_scroll;
            if ry + row_h < list_r.y || ry > list_r.bottom() {
                continue;
            }
            let rr = FRect::new(list_r.x, ry, row_w, row_h);
            let dismiss_r = FRect::new(rr.right() - 24.0, rr.cy() - 9.0, 18.0, 18.0);
            let row_hov = snap.hovered_pt.map(|(x, y)| rr.contains(x, y) && list_r.contains(x, y)).unwrap_or(false);
            let x_hov = snap.hovered_pt.map(|(x, y)| dismiss_r.contains(x, y) && list_r.contains(x, y)).unwrap_or(false);
            let ta = Rgba::rgb(item.toast.accent[0], item.toast.accent[1], item.toast.accent[2]);

            gfx.fill_rr(
                rr,
                12.0,
                if row_hov {
                    Rgba::white(28)
                } else {
                    card_fill
                },
            );
            gfx.stroke_rr(
                rr,
                12.0,
                if row_hov { 1.0 } else { 0.8 },
                if row_hov { ta.with_alpha(135) } else { card_stroke },
            );

            // Real rounded app icon (falls back to tinted monogram only if Windows provides no icon)
            let ic_r = FRect::new(rr.x + 10.0, rr.cy() - 14.0, 28.0, 28.0);
            if gfx.draw_notif_icon_rounded(item.toast.icon_key, ic_r, 7.0) {
                gfx.stroke_rr(ic_r, 7.0, 0.8, Rgba::white(72));
            } else {
                gfx.fill_rr(ic_r, 7.0, ta.with_alpha(198));
                gfx.stroke_rr(ic_r, 7.0, 0.8, Rgba::white(96));
                gfx.draw_text(&item.toast.badge, ic_r, 11.4, DWRITE_FONT_WEIGHT_BOLD, Rgba::white(255), 1, false, false);
            }

            let age_lbl = if row_hov && !x_hov {
                "Open →".to_string()
            } else {
                format!("{} · {}", item.toast.app, format_rel_age(item.received_at.elapsed()))
            };
            gfx.draw_text(
                &age_lbl,
                FRect::new(rr.right() - 142.0, rr.y + 7.0, 114.0, 14.0),
                9.2,
                if row_hov && !x_hov { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_MEDIUM },
                if row_hov && !x_hov { ta } else { muted },
                2,
                false,
                false,
            );
            gfx.draw_text(
                &item.toast.title,
                FRect::new(rr.x + 47.0, rr.y + 6.0, (rr.w - 190.0).max(60.0), 17.0),
                11.6,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                fg,
                0,
                false,
                false,
            );
            gfx.draw_text(
                &item.toast.body,
                FRect::new(rr.x + 47.0, rr.y + 24.0, (rr.w - 82.0).max(60.0), 16.0),
                10.2,
                DWRITE_FONT_WEIGHT_NORMAL,
                muted,
                0,
                false,
                false,
            );

            // Subtle per-row dismiss `×` button
            if row_hov {
                if x_hov {
                    gfx.fill_rr(dismiss_r, 9.0, Rgba::white(38));
                }
                let cx = dismiss_r.cx();
                let cy = dismiss_r.cy();
                let xc = if x_hov { fg } else { muted };
                gfx.line(cx - 3.0, cy - 3.0, cx + 3.0, cy + 3.0, 1.3, xc);
                gfx.line(cx + 3.0, cy - 3.0, cx - 3.0, cy + 3.0, 1.3, xc);
            }

            // Clamp hit rect strictly inside visible scroll region
            let vis_top = ry.max(list_r.y);
            let vis_bot = (ry + row_h).min(list_r.bottom());
            if vis_bot > vis_top + 4.0 {
                let open_r = FRect::new(rr.x, vis_top, rr.w - 28.0, vis_bot - vis_top);
                hits.push(HitTarget { rect: open_r, action: HitAction::NotifOpen(i) });
                if dismiss_r.y >= list_r.y && dismiss_r.bottom() <= list_r.bottom() {
                    hits.push(HitTarget { rect: dismiss_r, action: HitAction::NotifDismiss(i) });
                }
            }
        }
        gfx.pop_layer();
    }

    if has_scroll {
        let track_x = list_r.right() - 3.5;
        let max_scroll = (total_h - list_r.h).max(1.0);
        let thumb_h = (list_r.h * (list_r.h / total_h)).clamp(24.0, list_r.h);
        let frac = (snap.notif_scroll / max_scroll).clamp(0.0, 1.0);
        let thumb_y = list_r.y + frac * (list_r.h - thumb_h);
        gfx.fill_rr(FRect::new(track_x, list_r.y + 4.0, 3.0, list_r.h - 8.0), 1.5, Rgba::white(20));
        gfx.fill_rr(FRect::new(track_x, thumb_y, 3.0, thumb_h), 1.5, Rgba::white(96));
    }
}
