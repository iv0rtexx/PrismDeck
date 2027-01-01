use crate::storage::{DockEdge, ScrollAnimStyle};

pub(crate) const VP_HORIZ_W: f32 = 1160.0;
pub(crate) const VP_HORIZ_H: f32 = 632.0;
pub(crate) const VP_VERT_W: f32 = 460.0;
pub(crate) const VP_VERT_H: f32 = 980.0;

pub(crate) const PILL_EDGE_PAD: f32 = 24.0;
pub(crate) const SCREEN_GAP_LOGICAL: f32 = 14.0;
pub(crate) const PILL_THICKNESS: f32 = 80.0;
pub(crate) const MAX_PILL_HORIZ_LEN: f32 = 580.0;
pub(crate) const MAX_PILL_VERT_LEN: f32 = 520.0;
pub(crate) const PILL_COLLAPSED_LEN: f32 = 170.0;
pub(crate) const PILL_COLLAPSED_THICK: f32 = 30.0;
pub(crate) const ICON_STEP: f32 = 60.0;
pub(crate) const DIVIDER_SPAN: f32 = 22.0;
pub(crate) const ACTION_BTN_SPAN: f32 = 42.0;
pub(crate) const LAUNCH_PULSE_SECS: f32 = 3.0;
pub(crate) const RIPPLE_SECS: f32 = 0.72;
pub(crate) const CENTER_SNAP_PX: i32 = 28;
pub(crate) const EDGE_MORPH_ZONE_PX: i32 = 155;
pub(crate) const AUTOSAVE_SECS: u64 = 60;

pub(crate) const ROULETTE_SPIN_SECS: f32 = 1.25;
pub(crate) const ROULETTE_HOLD_SECS: f32 = 4.5;

pub(crate) fn viewport_logical_for(edge: DockEdge) -> (f32, f32) {
    match edge {
        DockEdge::Bottom => (VP_HORIZ_W, VP_HORIZ_H),
        DockEdge::Left | DockEdge::Right => (VP_VERT_W, VP_VERT_H),
    }
}

/// Clamps the nominal viewport size to a monitor's logical work area so
/// docks and menus stay fully on-screen at high DPI (e.g. 1080p @ 150% = 720px tall)
/// and on narrow portrait secondary monitors.
pub(crate) fn viewport_logical_for_work_area(
    edge: DockEdge,
    work_w_log: f32,
    work_h_log: f32,
) -> (f32, f32) {
    let (base_w, base_h) = viewport_logical_for(edge);
    let max_w = (work_w_log - 8.0).max(320.0);
    let max_h = (work_h_log - 8.0).max(320.0);
    (base_w.min(max_w), base_h.min(max_h))
}

pub(crate) fn is_vertical_edge(edge: DockEdge) -> bool {
    matches!(edge, DockEdge::Left | DockEdge::Right)
}


pub(crate) fn window_top_left_for(
    edge: DockEdge,
    anchor_x: i32,
    anchor_y: i32,
    win_w: i32,
    win_h: i32,
) -> (i32, i32) {
    match edge {
        DockEdge::Bottom => (anchor_x - win_w / 2, anchor_y - win_h),
        DockEdge::Left => (anchor_x, anchor_y - win_h / 2),
        DockEdge::Right => (anchor_x - win_w, anchor_y - win_h / 2),
    }
}

pub(crate) fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}


pub(crate) fn truncate_str(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}

pub(crate) fn egui_key_to_vk(key: egui::Key) -> Option<u32> {
    use egui::Key;
    let vk = match key {
        Key::A => 0x41, Key::B => 0x42, Key::C => 0x43, Key::D => 0x44,
        Key::E => 0x45, Key::F => 0x46, Key::G => 0x47, Key::H => 0x48,
        Key::I => 0x49, Key::J => 0x4A, Key::K => 0x4B, Key::L => 0x4C,
        Key::M => 0x4D, Key::N => 0x4E, Key::O => 0x4F, Key::P => 0x50,
        Key::Q => 0x51, Key::R => 0x52, Key::S => 0x53, Key::T => 0x54,
        Key::U => 0x55, Key::V => 0x56, Key::W => 0x57, Key::X => 0x58,
        Key::Y => 0x59, Key::Z => 0x5A,
        Key::Num0 => 0x30, Key::Num1 => 0x31, Key::Num2 => 0x32, Key::Num3 => 0x33,
        Key::Num4 => 0x34, Key::Num5 => 0x35, Key::Num6 => 0x36, Key::Num7 => 0x37,
        Key::Num8 => 0x38, Key::Num9 => 0x39,
        Key::F1 => 0x70, Key::F2 => 0x71, Key::F3 => 0x72, Key::F4 => 0x73,
        Key::F5 => 0x74, Key::F6 => 0x75, Key::F7 => 0x76, Key::F8 => 0x77,
        Key::F9 => 0x78, Key::F10 => 0x79, Key::F11 => 0x7A, Key::F12 => 0x7B,
        Key::Space => 0x20,
        Key::Tab => 0x09,
        Key::Backtick => 0xC0,
        Key::Semicolon => 0xBA,
        Key::Comma => 0xBC,
        Key::Period => 0xBE,
        Key::Slash => 0xBF,
        Key::OpenBracket => 0xDB,
        Key::CloseBracket => 0xDD,
        _ => return None,
    };
    Some(vk)
}

pub(crate) fn ease_out_back(t: f32) -> f32 {
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

pub(crate) fn spring_step(
    value: &mut f32,
    vel: &mut f32,
    target: f32,
    stiffness: f32,
    damping: f32,
    dt: f32,
) -> bool {
    let force = (target - *value) * stiffness;
    let damp = *vel * damping;
    *vel += (force - damp) * dt;
    *value += *vel * dt;
    let settled = (target - *value).abs() < 0.15 && vel.abs() < 0.4;
    if settled {
        *value = target;
        *vel = 0.0;
        false
    } else {
        true
    }
}

/// High-precision spring for normalized `[0.0..1.0]` opacity values (never snaps early at 0.15!).
pub(crate) fn spring_step_norm(
    value: &mut f32,
    vel: &mut f32,
    target: f32,
    stiffness: f32,
    damping: f32,
    dt: f32,
) -> bool {
    let force = (target - *value) * stiffness;
    let damp = *vel * damping;
    *vel += (force - damp) * dt;
    *value += *vel * dt;
    let settled = (target - *value).abs() < 0.004 && vel.abs() < 0.02;
    if settled {
        *value = target;
        *vel = 0.0;
        false
    } else {
        true
    }
}
/// Frame-rate independent scroll/switch animation stepper.
/// Returns `true` while motion is active and `false` once settled (preserving ~0% idle).
pub(crate) fn step_scroll_anim(
    offset: &mut f32,
    vel: &mut f32,
    target: f32,
    style: ScrollAnimStyle,
    dt: f32,
) -> bool {
    let dt = dt.clamp(0.001, 0.05);
    match style {
        ScrollAnimStyle::InstantSnap => {
            *offset = target;
            *vel = 0.0;
            false
        }
        ScrollAnimStyle::SpringBounce => {
            // Lively under-damped spring with unmistakable elastic bounce that still settles cleanly.
            let moving = spring_step(offset, vel, target, 320.0, 12.5, dt);
            if !moving {
                *offset = target;
                *vel = 0.0;
            }
            moving
        }
        ScrollAnimStyle::SmoothGlide
        | ScrollAnimStyle::WaveMagnify
        | ScrollAnimStyle::CarouselFocus => {
            let diff = target - *offset;
            if diff.abs() <= 0.25 {
                *offset = target;
                *vel = 0.0;
                false
            } else {
                let k = 1.0 - (-13.5 * dt).exp();
                let step = diff * k;
                *offset += step;
                *vel = step / dt;
                true
            }
        }
    }
}

/// Returns `true` when physical cursor `(pt_x, pt_y)` is within `trigger_px` of the
/// anchored monitor edge `(mon_x, mon_y, mon_w, mon_h)` for Ambient Edge Auto-Hide,
/// excluding a small corner dead-zone so Start / Show Desktop / Close corner hits do not misfire.
pub(crate) fn is_cursor_at_dock_edge(
    pt_x: i32,
    pt_y: i32,
    mon: (i32, i32, i32, i32),
    edge: DockEdge,
    trigger_px: i32,
) -> bool {
    let (mx, my, mw, mh) = mon;
    if mw <= 0 || mh <= 0 {
        return false;
    }
    let t = trigger_px.max(2);
    let corner_x = (mw / 16).clamp(24, 64);
    let corner_y = (mh / 16).clamp(24, 64);
    let inside_x = pt_x >= mx && pt_x < mx + mw;
    let inside_y = pt_y >= my && pt_y < my + mh;
    if !inside_x || !inside_y {
        return false;
    }
    match edge {
        DockEdge::Bottom => {
            pt_y >= (my + mh - t) && pt_x >= (mx + corner_x) && pt_x < (mx + mw - corner_x)
        }
        DockEdge::Left => {
            pt_x < (mx + t) && pt_y >= (my + corner_y) && pt_y < (my + mh - corner_y)
        }
        DockEdge::Right => {
            pt_x >= (mx + mw - t) && pt_y >= (my + corner_y) && pt_y < (my + mh - corner_y)
        }
    }
}

/// Strict center-only trigger matching the dock/ambient pill's anchor span (`±half_span_px`),
/// so hovering elsewhere along the bottom/left/right edge NEVER accidentally reveals the dock.
pub(crate) fn is_cursor_at_dock_center_spot(
    pt_x: i32,
    pt_y: i32,
    mon: (i32, i32, i32, i32),
    anchor: (i32, i32),
    edge: DockEdge,
    half_span_px: i32,
    trigger_px: i32,
) -> bool {
    let (mx, my, mw, mh) = mon;
    if mw <= 0 || mh <= 0 {
        return false;
    }
    let inside_x = pt_x >= mx && pt_x < mx + mw;
    let inside_y = pt_y >= my && pt_y < my + mh;
    if !inside_x || !inside_y {
        return false;
    }
    let t = trigger_px.max(2);
    let hs = half_span_px.max(16);
    match edge {
        DockEdge::Bottom => pt_y >= (my + mh - t) && (pt_x - anchor.0).abs() <= hs,
        DockEdge::Left => pt_x < (mx + t) && (pt_y - anchor.1).abs() <= hs,
        DockEdge::Right => pt_x >= (mx + mw - t) && (pt_y - anchor.1).abs() <= hs,
    }
}

/// Returns `true` when physical cursor `(pt_x, pt_y)` is inside the dock pill (expanded by
/// `margin_px`) OR inside the bridge corridor between the anchored monitor edge and the pill.
/// Prevents Ambient Edge Auto-Hide from closing the dock while the user moves from the bottom
/// taskbar edge up onto the pill (or from Left/Right monitor edges onto the vertical dock).
pub(crate) fn is_cursor_in_auto_hide_keep_zone(
    pt_x: i32,
    pt_y: i32,
    mon: (i32, i32, i32, i32),
    pill_phys: (i32, i32, i32, i32),
    edge: DockEdge,
    margin_px: i32,
) -> bool {
    let (mx, my, mw, mh) = mon;
    let (pl, pt, pr, pb) = pill_phys;
    let m = margin_px.max(8);
    if pt_x >= pl - m && pt_x <= pr + m && pt_y >= pt - m && pt_y <= pb + m {
        return true;
    }
    match edge {
        DockEdge::Bottom => pt_x >= pl - m && pt_x <= pr + m && pt_y >= pt - m && pt_y <= my + mh,
        DockEdge::Left => pt_y >= pt - m && pt_y <= pb + m && pt_x >= mx && pt_x <= pr + m,
        DockEdge::Right => pt_y >= pt - m && pt_y <= pb + m && pt_x >= pl - m && pt_x <= mx + mw,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_clamps_to_common_dpi_and_monitor_profiles() {
        let profiles = [
            ("1080p@100%", 1920.0_f32, 1040.0_f32),
            ("1080p@125%", 1536.0, 824.0),
            ("1080p@150%", 1280.0, 680.0),
            ("1440p@100%", 2560.0, 1400.0),
            ("1440p@125%", 2048.0, 1112.0),
            ("1440p@150%", 1707.0, 920.0),
            ("3440x1440@100%", 3440.0, 1400.0),
            ("3440x1440@125%", 2752.0, 1112.0),
            ("portrait_1080x1920@100%", 1080.0, 1880.0),
        ];
        for (name, ww, wh) in profiles {
            for edge in [DockEdge::Bottom, DockEdge::Left, DockEdge::Right] {
                let (vw, vh) = viewport_logical_for_work_area(edge, ww, wh);
                assert!(
                    vw <= ww && vh <= wh,
                    "{name} {edge:?}: viewport ({vw}, {vh}) exceeded work area ({ww}, {wh})"
                );
                assert!(vw >= 320.0 && vh >= 320.0, "{name} {edge:?}: viewport too small");
            }
        }
        let (_, vh) = viewport_logical_for_work_area(DockEdge::Left, 1280.0, 680.0);
        assert_eq!(vh, 672.0);
        let (vw, _) = viewport_logical_for_work_area(DockEdge::Bottom, 1080.0, 1880.0);
        assert_eq!(vw, 1072.0);
    }

    #[test]
    fn auto_hide_edge_trigger_works_across_dpi_and_anchors() {
        let monitors = [
            // 1080p @ 100%, 125%, 150% physical bounds + trigger_px scaled by DPI
            ((0, 0, 1920, 1080), 4),
            ((0, 0, 1920, 1080), 5),
            ((0, 0, 1920, 1080), 6),
            // Secondary monitor to the right (1440p)
            ((1920, 0, 2560, 1440), 5),
        ];
        for (mon, trig) in monitors {
            let (mx, my, mw, mh) = mon;
            assert!(is_cursor_at_dock_edge(mx + mw / 2, my + mh - 1, mon, DockEdge::Bottom, trig));
            assert!(!is_cursor_at_dock_edge(mx + mw / 2, my + mh - trig - 4, mon, DockEdge::Bottom, trig));

            assert!(is_cursor_at_dock_edge(mx, my + mh / 2, mon, DockEdge::Left, trig));
            assert!(!is_cursor_at_dock_edge(mx + trig + 4, my + mh / 2, mon, DockEdge::Left, trig));

            assert!(is_cursor_at_dock_edge(mx + mw - 1, my + mh / 2, mon, DockEdge::Right, trig));
            assert!(!is_cursor_at_dock_edge(mx + mw - trig - 4, my + mh / 2, mon, DockEdge::Right, trig));

            // Points outside this monitor never trigger
            assert!(!is_cursor_at_dock_edge(mx - 1, my + mh / 2, mon, DockEdge::Left, trig));
            // Monitor corners should not misfire edge reveal (Start menu / Show Desktop / Close button)
            assert!(!is_cursor_at_dock_edge(mx + 2, my + mh - 1, mon, DockEdge::Bottom, trig));
            assert!(!is_cursor_at_dock_edge(mx + mw - 2, my + mh - 1, mon, DockEdge::Bottom, trig));
            assert!(!is_cursor_at_dock_edge(mx, my + 2, mon, DockEdge::Left, trig));
            assert!(!is_cursor_at_dock_edge(mx + mw - 1, my + 2, mon, DockEdge::Right, trig));

            // Center-only spot MUST reject far left/right bottom edge and accept only the pill center!
            let anchor = (mx + mw / 2, my + mh);
            assert!(is_cursor_at_dock_center_spot(mx + mw / 2, my + mh - 1, mon, anchor, DockEdge::Bottom, 92, trig));
            assert!(!is_cursor_at_dock_center_spot(mx + 200, my + mh - 1, mon, anchor, DockEdge::Bottom, 92, trig));
            assert!(!is_cursor_at_dock_center_spot(mx + mw - 200, my + mh - 1, mon, anchor, DockEdge::Bottom, 92, trig));
            assert!(!is_cursor_at_dock_center_spot(mx + mw / 2, my + mh - trig - 4, mon, anchor, DockEdge::Bottom, 92, trig));
        }
    }

    #[test]
    fn auto_hide_keep_zone_covers_corridor_between_edge_and_pill() {
        let mon = (0, 0, 1920, 1080);
        // Bottom pill hovering above 48px taskbar at 125% DPI
        let bot_pill = (700, 910, 1220, 1010);
        assert!(is_cursor_in_auto_hide_keep_zone(960, 1079, mon, bot_pill, DockEdge::Bottom, 24));
        assert!(is_cursor_in_auto_hide_keep_zone(960, 960, mon, bot_pill, DockEdge::Bottom, 24));
        assert!(!is_cursor_in_auto_hide_keep_zone(960, 700, mon, bot_pill, DockEdge::Bottom, 24));
        assert!(!is_cursor_in_auto_hide_keep_zone(200, 1079, mon, bot_pill, DockEdge::Bottom, 24));

        // Left pill anchored 18px off left monitor edge
        let left_pill = (18, 300, 118, 780);
        assert!(is_cursor_in_auto_hide_keep_zone(0, 540, mon, left_pill, DockEdge::Left, 24));
        assert!(is_cursor_in_auto_hide_keep_zone(60, 540, mon, left_pill, DockEdge::Left, 24));
        assert!(!is_cursor_in_auto_hide_keep_zone(300, 540, mon, left_pill, DockEdge::Left, 24));

        // Right pill anchored 18px off right monitor edge
        let right_pill = (1802, 300, 1902, 780);
        assert!(is_cursor_in_auto_hide_keep_zone(1919, 540, mon, right_pill, DockEdge::Right, 24));
        assert!(is_cursor_in_auto_hide_keep_zone(1850, 540, mon, right_pill, DockEdge::Right, 24));
        assert!(!is_cursor_in_auto_hide_keep_zone(1500, 540, mon, right_pill, DockEdge::Right, 24));
    }

    #[test]
    fn all_scroll_animations_settle_cleanly_to_zero_idle() {
        for style in ScrollAnimStyle::ALL {
            let mut offset = 0.0_f32;
            let mut vel = 0.0_f32;
            let target = 240.0_f32;
            let mut settled = false;
            for _ in 0..240 {
                if !step_scroll_anim(&mut offset, &mut vel, target, style, 1.0 / 60.0) {
                    settled = true;
                    break;
                }
            }
            assert!(settled, "{style:?} failed to settle within 4s");
            assert!((offset - target).abs() < 0.01, "{style:?} offset mismatch");
            assert_eq!(vel, 0.0, "{style:?} velocity should zero on settle");
        }

        // Verify SpringBounce actually exhibits visible elastic overshoot before settling
        let mut off = 0.0_f32;
        let mut vel = 0.0_f32;
        let mut peak = 0.0_f32;
        for _ in 0..180 {
            let moving = step_scroll_anim(&mut off, &mut vel, 200.0, ScrollAnimStyle::SpringBounce, 1.0 / 60.0);
            peak = peak.max(off);
            if !moving {
                break;
            }
        }
        assert!(peak > 205.0, "SpringBounce should visibly overshoot target (peak={peak})");
    }
}