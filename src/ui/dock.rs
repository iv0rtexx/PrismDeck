use crate::app::{MenuMode, EntryMenuState, PrismDeckApp};
use crate::i18n::tr;
use crate::liquid_glass::GlassUniforms;
use crate::storage::{
    format_last_played_lang, format_playtime, format_session_timer, now_unix, save_config,
    DockEdge, EntryCategory, GameEntry, GlassTheme, ScrollAnimStyle, SortOrder,
};
use crate::ui::helpers::{
    ease_out_back, is_vertical_edge, spring_step, step_scroll_anim, ACTION_BTN_SPAN, DIVIDER_SPAN,
    ICON_STEP, LAUNCH_PULSE_SECS, MAX_PILL_HORIZ_LEN, MAX_PILL_VERT_LEN, PILL_THICKNESS,
    RIPPLE_SECS,
};
use crate::win_utils::window_rect_physical;
use eframe::egui_glow;
use egui::{
    Align2, Color32, Context, CornerRadius, FontId, PaintCallback, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

impl PrismDeckApp {
    pub(crate) fn paint_liquid_glass_shader(&self, ui: &mut egui::Ui, pill: Rect, local_ptr: Option<Pos2>) {
        let (vp_w, vp_h) = self.vp_size();
        let (accent_rgb, accent_strength) = if let Some(ref info) = self.launching {
            let t = info.started.elapsed().as_secs_f32();
            let pulse = (t * 4.5).sin() * 0.25 + 0.75;
            (
                [
                    f32::from(info.accent.r()) / 255.0,
                    f32::from(info.accent.g()) / 255.0,
                    f32::from(info.accent.b()) / 255.0,
                ],
                pulse,
            )
        } else if let Some(ref rip) = self.ripple {
            let p = (rip.started.elapsed().as_secs_f32() / RIPPLE_SECS).clamp(0.0, 1.0);
            let rip_str = (1.0 - p) * 0.92;
            if rip_str >= self.aura_strength {
                (rip.accent, rip_str)
            } else {
                (self.aura_rgb, self.aura_strength)
            }
        } else {
            (self.aura_rgb, self.aura_strength)
        };

        let (ripple_origin, ripple_progress) = match self.ripple {
            Some(ref r) => {
                let p = (r.started.elapsed().as_secs_f32() / RIPPLE_SECS).clamp(0.0, 1.0);
                (r.origin, p)
            }
            None => ([pill.center().x, pill.center().y], 0.0),
        };

        let (cursor_local, cursor_active) = match local_ptr {
            Some(p) if pill.expand(36.0).contains(p) => ([p.x, p.y], 1.0),
            Some(p) => ([p.x, p.y], 0.0),
            None => ([pill.center().x, pill.center().y], 0.0),
        };

        let backdrop_subrect = {
            let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
            match (
                window_rect_physical(hwnd),
                self.backdrop_slot.lock().ok().and_then(|g| {
                    g.as_ref()
                        .map(|f| (f.screen_x, f.screen_y, f.screen_w, f.screen_h))
                }),
            ) {
                (Some(wrc), Some((bx, by, bw, bh))) if bw > 0 && bh > 0 => {
                    let win_w = (wrc.2 - wrc.0).max(1) as f32;
                    let win_h = (wrc.3 - wrc.1).max(1) as f32;
                    let sx = win_w / vp_w.max(1.0);
                    let sy = win_h / vp_h.max(1.0);
                    let p_l = wrc.0 + (pill.min.x * sx).floor() as i32;
                    let p_t = wrc.1 + (pill.min.y * sy).floor() as i32;
                    let p_r = wrc.0 + (pill.max.x * sx).ceil() as i32;
                    let p_b = wrc.1 + (pill.max.y * sy).ceil() as i32;
                    let covers_panel = p_l >= bx
                        && p_t >= by
                        && p_r <= bx + bw
                        && p_b <= by + bh;
                    if covers_panel {
                        [
                            (wrc.0 - bx) as f32 / bw as f32,
                            (wrc.1 - by) as f32 / bh as f32,
                            win_w / bw as f32,
                            win_h / bh as f32,
                        ]
                    } else {
                        // Backdrop does not cover this panel (e.g. cropped Dock pill or modal dialog):
                        // fall back cleanly to smooth obsidian frosted glass instead of streaking!
                        [-1.0, -1.0, 0.0, 0.0]
                    }
                }
                _ => [-1.0, -1.0, 0.0, 0.0],
            }
        };

        let theme = self.config.glass_theme;
        let ap = &self.config.appearance;
        let tint_rgb = crate::storage::parse_hex_rgb(&ap.glass_tint_hex)
            .map(|[r, g, b]| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
            .unwrap_or_else(|| theme.rgb(self.config.glass_custom_hue));
        let eff_accent = crate::storage::parse_hex_rgb(&ap.accent_hex)
            .map(|[r, g, b]| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
            .unwrap_or(accent_rgb);
        let tint_amount = match theme {
            GlassTheme::Adaptive if ap.glass_tint_hex.trim().is_empty() => self.config.glass_tint * 0.25,
            t if t.is_flowing() => self.config.glass_tint.max(0.48),
            _ => self.config.glass_tint,
        };
        let eff_radius = ap
            .dock_corner_radius
            .clamp(10.0, 38.0)
            .min(pill.width().min(pill.height()) * 0.50);
        let eff_opacity = (self.opacity * ap.glass_opacity.clamp(0.35, 1.0)).clamp(0.0, 1.0);
        let (audio_level, audio_beat, audio_balance) = if self.config.audio_reactive {
            let s = self.audio_monitor.snapshot;
            let mult = self.config.audio_reactive_intensity.clamp(0.2, 2.5);
            (
                (s.level * mult).clamp(0.0, 2.0),
                (s.beat * mult).clamp(0.0, 2.0),
                s.balance,
            )
        } else {
            (0.0, 0.0, 0.0)
        };
        let (audio_col_a, audio_col_b, audio_custom_pal) =
            self.config.audio_color_mode.palette_rgb(&self.config.audio_color_custom_hex);
        let uniforms = GlassUniforms {
            rect: pill,
            radius: eff_radius,
            opacity: eff_opacity,
            time: self.app_start.elapsed().as_secs_f32(),
            cursor_local,
            cursor_active,
            accent_rgb: eff_accent,
            accent_strength: (accent_strength * ap.rim_glow_intensity.clamp(0.0, 2.0)).clamp(0.0, 1.5),
            ripple_origin,
            ripple_progress,
            snapped_center: if self.drag_snapped_center { 1.0 } else { 0.0 },
            backdrop_subrect,
            tint_rgb,
            tint_amount,
            frost: self.config.glass_frost,
            is_light: if theme == GlassTheme::Frost { 1.0 } else { 0.0 },
            aurora: theme.flow_mode(),
            acrylic: if self.config.native_dwm_backdrop { 1.0 } else { 0.0 },
            eco_mode: if self.game_mode_active { 1.0 } else { 0.0 },
            audio_level,
            audio_beat,
            audio_balance,
            audio_color_a: audio_col_a,
            audio_color_b: audio_col_b,
            audio_custom_palette: if audio_custom_pal { 1.0 } else { 0.0 },
        };

        // Grounded drop shadow is rendered smoothly by the GLSL SDF shader (`dShadow`).
        // Avoid painting an extra hard-edged egui rect_filled behind rounded caps.
        let _ = ap.shadow_strength;

        let renderer = Arc::clone(&self.glass_renderer);
        let backdrop = Arc::clone(&self.backdrop_slot);
        let cb = PaintCallback {
            rect: Rect::from_min_max(Pos2::ZERO, Pos2::new(vp_w, vp_h)),
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                if let Ok(mut guard) = renderer.lock() {
                    if let Some(ref mut r) = *guard {
                        r.paint(painter.gl(), &info, &uniforms, &backdrop);
                    }
                }
            })),
        };
        ui.painter().add(cb);

        // Do NOT draw a second integer-rounded `egui::rect_stroke` on top of the GLSL SDF shader's
        // subpixel anti-aliased bevel — that creates double/stepped pixels on the rounded end caps!
    }

    /// Builds a GLSL 330 Liquid Glass SDF callback for floating glass panels (e.g. Settings).
    pub(crate) fn build_glass_pill_callback(
        &self,
        pill: Rect,
        radius: f32,
        opacity: f32,
        local_ptr: Option<Pos2>,
    ) -> PaintCallback {
        let theme = self.config.glass_theme;
        let tint_rgb = theme.rgb(self.config.glass_custom_hue);
        let tint_amount = match theme {
            GlassTheme::Adaptive => self.config.glass_tint * 0.25,
            t if t.is_flowing() => self.config.glass_tint.max(0.48),
            _ => self.config.glass_tint,
        };
        let (vp_w, vp_h) = self.vp_size();
        let (cursor_local, cursor_active) = match local_ptr {
            Some(p) if pill.expand(24.0).contains(p) => ([p.x, p.y], 1.0),
            Some(p) => ([p.x, p.y], 0.0),
            None => ([pill.center().x, pill.center().y], 0.0),
        };
        let backdrop_subrect = {
            let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
            match (
                window_rect_physical(hwnd),
                self.backdrop_slot.lock().ok().and_then(|g| {
                    g.as_ref()
                        .map(|f| (f.screen_x, f.screen_y, f.screen_w, f.screen_h))
                }),
            ) {
                (Some(wrc), Some((bx, by, bw, bh))) if bw > 0 && bh > 0 => {
                    let win_w = (wrc.2 - wrc.0).max(1) as f32;
                    let win_h = (wrc.3 - wrc.1).max(1) as f32;
                    let sx = win_w / vp_w.max(1.0);
                    let sy = win_h / vp_h.max(1.0);
                    let p_l = wrc.0 + (pill.min.x * sx).floor() as i32;
                    let p_t = wrc.1 + (pill.min.y * sy).floor() as i32;
                    let p_r = wrc.0 + (pill.max.x * sx).ceil() as i32;
                    let p_b = wrc.1 + (pill.max.y * sy).ceil() as i32;
                    let covers_panel = p_l >= bx
                        && p_t >= by
                        && p_r <= bx + bw
                        && p_b <= by + bh;
                    if covers_panel {
                        [
                            (wrc.0 - bx) as f32 / bw as f32,
                            (wrc.1 - by) as f32 / bh as f32,
                            win_w / bw as f32,
                            win_h / bh as f32,
                        ]
                    } else {
                        // Backdrop does not cover this panel (e.g. cropped Dock pill or modal dialog):
                        // fall back cleanly to smooth obsidian frosted glass instead of streaking!
                        [-1.0, -1.0, 0.0, 0.0]
                    }
                }
                _ => [-1.0, -1.0, 0.0, 0.0],
            }
        };
        let uniforms = GlassUniforms {
            rect: pill,
            radius: radius.min(pill.width().min(pill.height()) * 0.49),
            opacity,
            time: self.app_start.elapsed().as_secs_f32(),
            cursor_local,
            cursor_active,
            accent_rgb: self.aura_rgb,
            accent_strength: self.aura_strength * 0.4,
            ripple_origin: [pill.center().x, pill.center().y],
            ripple_progress: 0.0,
            snapped_center: 0.0,
            backdrop_subrect,
            tint_rgb,
            tint_amount,
            frost: self.config.glass_frost,
            is_light: if theme == GlassTheme::Frost { 1.0 } else { 0.0 },
            aurora: theme.flow_mode(),
            acrylic: if self.config.native_dwm_backdrop { 1.0 } else { 0.0 },
            eco_mode: if self.game_mode_active { 1.0 } else { 0.0 },
            audio_level: 0.0,
            audio_beat: 0.0,
            audio_balance: 0.0,
            audio_color_a: [0.0; 3],
            audio_color_b: [0.0; 3],
            audio_custom_palette: 0.0,
        };
        let renderer = Arc::clone(&self.glass_renderer);
        let backdrop = Arc::clone(&self.backdrop_slot);
        PaintCallback {
            rect: Rect::from_min_max(Pos2::ZERO, Pos2::new(vp_w, vp_h)),
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                if let Ok(mut guard) = renderer.lock() {
                    if let Some(ref mut r) = *guard {
                        r.paint(painter.gl(), &info, &uniforms, &backdrop);
                    }
                }
            })),
        }
    }

    /// Draws the sleek, **theme-matched Liquid Glass Ambient Edge Pill** rendered through the
    /// real GLSL 330 SDF shader (same blur, refraction, flowing multi-color palettes, Frost
    /// smoked-glass handling, and tint/frost sliders as the main dock!).
    /// Sticks flush onto the anchored desktop edge in `Flush` mode (`0px` gap).
    pub(crate) fn draw_ambient_edge_pill(&mut self, ui: &mut egui::Ui) -> (Rect, bool, bool) {
        let (vp_w, vp_h) = self.vp_size();
        let snap = self.audio_monitor.snapshot;
        let mult = if self.config.audio_reactive {
            self.config.audio_reactive_intensity.clamp(0.2, 2.5)
        } else {
            0.0
        };
        let level = (snap.level * mult).clamp(0.0, 1.5);
        let beat = (snap.beat * mult).clamp(0.0, 1.5);
        let left_e = (snap.left * mult).clamp(0.0, 1.5);
        let right_e = (snap.right * mult).clamp(0.0, 1.5);
        let energy = (level * 0.60 + beat * 0.88).clamp(0.0, 1.0);
        let vertical = is_vertical_edge(self.dock_edge);

        // Smooth cubic fade-in & fade-out reveal driven by `ambient_pill_alpha`!
        let a_lin = self.ambient_pill_alpha.clamp(0.0, 1.0);
        let reveal = 1.0 - (1.0 - a_lin).powi(3);
        let animating_reveal = a_lin > 0.01 && a_lin < 0.99;

        let is_flush = self.config.ambient_pill_placement
            == crate::storage::AmbientPillPlacement::Flush;
        let edge_gap = if is_flush { 0.0_f32 } else { 10.0_f32 };
        let base_len_rest = if is_flush { 164.0_f32 } else { 154.0_f32 };
        let base_thick_rest = if is_flush { 11.0_f32 } else { 12.0_f32 };

        // Tight hover test matching the pill itself so hover smoothly widens/lifts the glass capsule!
        let probe_rect = match self.dock_edge {
            DockEdge::Bottom => Rect::from_center_size(
                Pos2::new(vp_w * 0.5, vp_h - edge_gap - base_thick_rest * 0.5),
                Vec2::new(base_len_rest + 16.0, base_thick_rest + 14.0),
            ),
            DockEdge::Left => Rect::from_center_size(
                Pos2::new(edge_gap + base_thick_rest * 0.5, vp_h * 0.5),
                Vec2::new(base_thick_rest + 14.0, base_len_rest + 16.0),
            ),
            DockEdge::Right => Rect::from_center_size(
                Pos2::new(vp_w - edge_gap - base_thick_rest * 0.5, vp_h * 0.5),
                Vec2::new(base_thick_rest + 14.0, base_len_rest + 16.0),
            ),
        };
        let local_ptr = ui.input(|i| i.pointer.hover_pos()).or_else(|| {
            self.cursor_local
                .lock()
                .ok()
                .and_then(|c| *c)
                .map(|p| Pos2::new(p[0], p[1]))
        });
        let ptr_hov = local_ptr.map(|p| probe_rect.contains(p)).unwrap_or(false);
        let target_h = if ptr_hov { 1.0_f32 } else { 0.0_f32 };
        let h_diff = target_h - self.ambient_hover_t;
        let animating_hover = h_diff.abs() > 0.008;
        if animating_hover {
            self.ambient_hover_t = (self.ambient_hover_t + h_diff * 0.24).clamp(0.0, 1.0);
        } else {
            self.ambient_hover_t = target_h;
        }
        let ht_ease = self.ambient_hover_t;

        let base_len = (base_len_rest + 26.0 * ht_ease) * (0.76 + 0.24 * reveal);
        let base_thick = (base_thick_rest + 2.5 * ht_ease) * (0.82 + 0.18 * reveal);
        let slide_off = (1.0 - reveal) * 6.0;
        let pill = match self.dock_edge {
            DockEdge::Bottom => Rect::from_center_size(
                Pos2::new(vp_w * 0.5, vp_h - edge_gap - base_thick * 0.5 + slide_off),
                Vec2::new(base_len, base_thick),
            ),
            DockEdge::Left => Rect::from_center_size(
                Pos2::new(edge_gap + base_thick * 0.5 - slide_off, vp_h * 0.5),
                Vec2::new(base_thick, base_len),
            ),
            DockEdge::Right => Rect::from_center_size(
                Pos2::new(vp_w - edge_gap - base_thick * 0.5 + slide_off, vp_h * 0.5),
                Vec2::new(base_thick, base_len),
            ),
        };

        let theme = self.config.glass_theme;
        let ap = &self.config.appearance;
        let is_light = theme == GlassTheme::Frost;
        let tint_rgb = crate::storage::parse_hex_rgb(&ap.glass_tint_hex)
            .map(|[r, g, b]| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
            .unwrap_or_else(|| theme.rgb(self.config.glass_custom_hue));
        let accent_rgb_base = crate::storage::parse_hex_rgb(&ap.accent_hex)
            .map(|[r, g, b]| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
            .unwrap_or_else(|| {
                if theme == GlassTheme::Frost {
                    [0.145, 0.388, 0.922]
                } else if theme == GlassTheme::Adaptive {
                    [0.48, 0.72, 0.98]
                } else {
                    theme.rgb(self.config.glass_custom_hue)
                }
            });
        let tint_amount = match theme {
            GlassTheme::Adaptive if ap.glass_tint_hex.trim().is_empty() => self.config.glass_tint * 0.25,
            t if t.is_flowing() => self.config.glass_tint.max(0.48),
            _ => self.config.glass_tint,
        };
        let t = self.app_start.elapsed().as_secs_f32();
        let (audio_col_a, audio_col_b, audio_custom_pal) =
            self.config.audio_color_mode.palette_rgb(&self.config.audio_color_custom_hex);

        // Theme-matched accent helper (follows active deck theme & flowing palettes!)
        let theme_col = |u: f32, a: f32| -> Color32 {
            let af = (a * reveal).clamp(0.0, 255.0) as u8;
            if audio_custom_pal && energy > 0.015 {
                let mix_t = (u * 0.80 + 0.20 * (t * 0.95 - snap.balance * 1.1).sin() * 0.5 + 0.10).clamp(0.0, 1.0);
                let r = ((audio_col_a[0] + (audio_col_b[0] - audio_col_a[0]) * mix_t) * 255.0).clamp(0.0, 255.0) as u8;
                let g = ((audio_col_a[1] + (audio_col_b[1] - audio_col_a[1]) * mix_t) * 255.0).clamp(0.0, 255.0) as u8;
                let b = ((audio_col_a[2] + (audio_col_b[2] - audio_col_a[2]) * mix_t) * 255.0).clamp(0.0, 255.0) as u8;
                Color32::from_rgba_unmultiplied(r, g, b, af)
            } else if theme.is_flowing() {
                let (c1, c2, c3) = match theme {
                    GlassTheme::Aurora => ([0.14_f32, 0.88, 0.78], [0.36, 0.56, 1.00], [0.82, 0.38, 0.98]),
                    GlassTheme::Nebula => ([0.58, 0.24, 0.98], [0.94, 0.30, 0.70], [0.24, 0.62, 1.00]),
                    GlassTheme::Sunset => ([1.00, 0.48, 0.26], [0.96, 0.28, 0.52], [0.58, 0.26, 0.86]),
                    GlassTheme::Oceanic => ([0.06, 0.66, 0.92], [0.14, 0.86, 0.74], [0.20, 0.38, 0.90]),
                    _ => ([0.98, 0.54, 0.74], [0.74, 0.56, 0.98], [1.00, 0.70, 0.62]),
                };
                let ph = u * 3.4 + t * 0.85;
                let w1 = 0.5 + 0.5 * ph.sin();
                let w2 = 0.5 + 0.5 * (ph + 2.094).sin();
                let w3 = 0.5 + 0.5 * (ph + 4.188).sin();
                let s = (w1 + w2 + w3).max(0.001);
                let r = (((c1[0] * w1 + c2[0] * w2 + c3[0] * w3) / s) * 255.0).clamp(0.0, 255.0) as u8;
                let g = (((c1[1] * w1 + c2[1] * w2 + c3[1] * w3) / s) * 255.0).clamp(0.0, 255.0) as u8;
                let b = (((c1[2] * w1 + c2[2] * w2 + c3[2] * w3) / s) * 255.0).clamp(0.0, 255.0) as u8;
                Color32::from_rgba_unmultiplied(r, g, b, af)
            } else {
                Color32::from_rgba_unmultiplied(
                    (accent_rgb_base[0] * 255.0).clamp(0.0, 255.0) as u8,
                    (accent_rgb_base[1] * 255.0).clamp(0.0, 255.0) as u8,
                    (accent_rgb_base[2] * 255.0).clamp(0.0, 255.0) as u8,
                    af,
                )
            }
        };

        // 1. REAL GLSL 330 Liquid Glass SDF shader (matches the dock's exact glass & theme!)
        let has_shader = self
            .glass_renderer
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false);
        let radius_f = (base_thick * 0.5).min(pill.width().min(pill.height()) * 0.50);
        let radius = radius_f.ceil() as u8;
        if has_shader {
            let (cursor_local, cursor_active) = match local_ptr {
                Some(p) if pill.expand(22.0).contains(p) => ([p.x, p.y], 1.0),
                Some(p) => ([p.x, p.y], 0.0),
                None => ([pill.center().x, pill.center().y], 0.0),
            };
            let backdrop_subrect = {
                let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
                match (
                    window_rect_physical(hwnd),
                    self.backdrop_slot.lock().ok().and_then(|g| {
                        g.as_ref().map(|f| (f.screen_x, f.screen_y, f.screen_w, f.screen_h))
                    }),
                ) {
                    (Some(wrc), Some((bx, by, bw, bh))) if bw > 0 && bh > 0 => {
                        let win_w = (wrc.2 - wrc.0).max(1) as f32;
                        let win_h = (wrc.3 - wrc.1).max(1) as f32;
                        let sx = win_w / vp_w.max(1.0);
                        let sy = win_h / vp_h.max(1.0);
                        let p_l = wrc.0 + (pill.min.x * sx).floor() as i32;
                        let p_t = wrc.1 + (pill.min.y * sy).floor() as i32;
                        let p_r = wrc.0 + (pill.max.x * sx).ceil() as i32;
                        let p_b = wrc.1 + (pill.max.y * sy).ceil() as i32;
                        if p_l >= bx && p_t >= by && p_r <= bx + bw && p_b <= by + bh {
                            [
                                (wrc.0 - bx) as f32 / bw as f32,
                                (wrc.1 - by) as f32 / bh as f32,
                                win_w / bw as f32,
                                win_h / bh as f32,
                            ]
                        } else {
                            [-1.0, -1.0, 0.0, 0.0]
                        }
                    }
                    _ => [-1.0, -1.0, 0.0, 0.0],
                }
            };
            let uniforms = GlassUniforms {
                rect: pill,
                radius: radius_f,
                opacity: (reveal * ap.glass_opacity.clamp(0.45, 1.0)).clamp(0.0, 1.0),
                time: t,
                cursor_local,
                cursor_active,
                accent_rgb: accent_rgb_base,
                accent_strength: (0.12 + 0.35 * ht_ease + 0.55 * energy)
                    * ap.rim_glow_intensity.clamp(0.2, 2.0),
                ripple_origin: [pill.center().x, pill.center().y],
                ripple_progress: 0.0,
                snapped_center: 0.0,
                backdrop_subrect,
                tint_rgb,
                tint_amount,
                frost: self.config.glass_frost,
                is_light: if is_light { 1.0 } else { 0.0 },
                aurora: theme.flow_mode(),
                acrylic: if self.config.native_dwm_backdrop { 1.0 } else { 0.0 },
                eco_mode: if self.game_mode_active { 1.0 } else { 0.0 },
                audio_level: level,
                audio_beat: beat,
                audio_balance: snap.balance,
                audio_color_a: audio_col_a,
                audio_color_b: audio_col_b,
                audio_custom_palette: if audio_custom_pal { 1.0 } else { 0.0 },
            };
            let renderer = Arc::clone(&self.glass_renderer);
            let backdrop = Arc::clone(&self.backdrop_slot);
            ui.painter().add(PaintCallback {
                rect: Rect::from_min_max(Pos2::ZERO, Pos2::new(vp_w, vp_h)),
                callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                    if let Ok(mut guard) = renderer.lock() {
                        if let Some(ref mut r) = *guard {
                            r.paint(painter.gl(), &info, &uniforms, &backdrop);
                        }
                    }
                })),
            });
        } else {
            let fill = if is_light {
                Color32::from_rgba_unmultiplied(156, 170, 190, (214.0 * reveal) as u8)
            } else {
                Color32::from_rgba_unmultiplied(
                    (tint_rgb[0] * 140.0 + 10.0).clamp(0.0, 255.0) as u8,
                    (tint_rgb[1] * 140.0 + 12.0).clamp(0.0, 255.0) as u8,
                    (tint_rgb[2] * 140.0 + 20.0).clamp(0.0, 255.0) as u8,
                    (224.0 * reveal) as u8,
                )
            };
            ui.painter().rect_filled(pill, CornerRadius::same(radius), fill);
        }

        // 2. Calm interior indicator: subtle theme-tinted filament at rest, smooth comet shimmer on beat
        let painter = ui.painter();
        let max_span = (if vertical { pill.height() } else { pill.width() } - 22.0).max(16.0);
        if energy > 0.015 {
            let segs = 28usize;
            let beat_c = beat.clamp(0.0, 1.2);
            let travel_u = (1.0 - beat_c.min(1.0) * 0.85).clamp(0.10, 1.0);
            for i in 0..segs {
                let u = (i as f32 + 0.5) / segs as f32;
                let dc = (u * 2.0 - 1.0).abs();
                let stereo = (left_e * (1.0 - u) + right_e * u).min(1.0);
                let bed = (0.18 + 0.36 * stereo) * (1.0 - dc * 0.68);
                let cd = (dc - travel_u) * 3.8;
                let comet = (-cd * cd).exp() * beat_c * 0.95;
                let lum = (bed + comet).clamp(0.0, 1.3);
                let thick = (1.5 + lum * 1.9).clamp(1.5, base_thick - 4.0);
                let col = theme_col(u, lum * if is_light { 165.0 } else { 190.0 });
                let sr = if vertical {
                    let y0 = pill.min.y + 11.0 + (i as f32 / segs as f32) * max_span;
                    let y1 = pill.min.y + 11.0 + ((i + 1) as f32 / segs as f32) * max_span;
                    Rect::from_min_max(Pos2::new(pill.center().x - thick * 0.5, y0), Pos2::new(pill.center().x + thick * 0.5, y1 + 0.5))
                } else {
                    let x0 = pill.min.x + 11.0 + (i as f32 / segs as f32) * max_span;
                    let x1 = pill.min.x + 11.0 + ((i + 1) as f32 / segs as f32) * max_span;
                    Rect::from_min_max(Pos2::new(x0, pill.center().y - thick * 0.5), Pos2::new(x1 + 0.5, pill.center().y + thick * 0.5))
                };
                painter.rect_filled(sr, CornerRadius::same(1), col);
            }
        } else {
            // Ultra-calm slim glass handle line inside the pill (softens & widens on hover)
            let idle_span = max_span * (0.28 + 0.24 * ht_ease);
            let idle_a = if is_light {
                56.0 + 78.0 * ht_ease
            } else {
                52.0 + 92.0 * ht_ease
            };
            let idle_segs = 12usize;
            for i in 0..idle_segs {
                let u = (i as f32 + 0.5) / idle_segs as f32;
                let dc = (u * 2.0 - 1.0).abs();
                let fade = (1.0 - dc * dc).clamp(0.0, 1.0);
                let col = if is_light && !theme.is_flowing() {
                    Color32::from_rgba_unmultiplied(15, 23, 42, (idle_a * fade * reveal) as u8)
                } else {
                    theme_col(u, idle_a * fade)
                };
                let sr = if vertical {
                    let y0 = pill.center().y - idle_span * 0.5 + (i as f32 / idle_segs as f32) * idle_span;
                    let y1 = pill.center().y - idle_span * 0.5 + ((i + 1) as f32 / idle_segs as f32) * idle_span;
                    Rect::from_min_max(Pos2::new(pill.center().x - 0.9, y0), Pos2::new(pill.center().x + 0.9, y1 + 0.5))
                } else {
                    let x0 = pill.center().x - idle_span * 0.5 + (i as f32 / idle_segs as f32) * idle_span;
                    let x1 = pill.center().x - idle_span * 0.5 + ((i + 1) as f32 / idle_segs as f32) * idle_span;
                    Rect::from_min_max(Pos2::new(x0, pill.center().y - 0.9), Pos2::new(x1 + 0.5, pill.center().y + 0.9))
                };
                painter.rect_filled(sr, CornerRadius::same(1), col);
            }
        }

        let hit_rect = pill.expand(6.0);
        let resp = ui.interact(hit_rect, ui.id().with("ambient_edge_pill"), Sense::click());
        (pill, resp.clicked(), animating_reveal || animating_hover || energy > 0.015)
    }

    pub(crate) fn paint_glass_pill_shader(
        &self,
        ui: &mut egui::Ui,
        pill: Rect,
        radius: f32,
        opacity: f32,
        local_ptr: Option<Pos2>,
    ) {
        let cb = self.build_glass_pill_callback(pill, radius, opacity, local_ptr);
        ui.painter().add(cb);
    }

    pub(crate) fn draw_pill(&mut self, ctx: &Context, ui: &mut egui::Ui, dt: f32) -> bool {
        let mut needs_anim = false;
        if self.opacity <= 0.005 {
            return false;
        }
        let pill = self.current_pill_rect();
        let alpha = (self.opacity * 255.0).round() as u8;
        let vertical = is_vertical_edge(self.dock_edge);
        // Keep dock geometry 100% stationary while music plays — pure optical light reactivity only!
        let visual_pill = pill;

        let local_ptr = ui.input(|i| i.pointer.hover_pos()).or_else(|| {
            self.cursor_local
                .lock()
                .ok()
                .and_then(|c| *c)
                .map(|p| Pos2::new(p[0], p[1]))
        });

        let has_shader = self
            .glass_renderer
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false);
        if has_shader {
            self.paint_liquid_glass_shader(ui, visual_pill, local_ptr);
        } else {
            ui.painter().rect_filled(
                visual_pill,
                CornerRadius::same(28),
                Color32::from_rgba_unmultiplied(16, 20, 34, (195.0 * self.opacity) as u8),
            );
        }

        let menu_open = self.entry_menu.is_some() || self.dock_menu_pos.is_some();
        if self.is_open && !self.dragging_anchor {
            let bg_resp = ui.interact(pill, ui.id().with("pill_bg"), Sense::click_and_drag());
            if bg_resp.secondary_clicked() {
                // Right-click again on dock background smoothly toggles the menu closed!
                if self.dock_menu_pos.is_some() && !self.dock_menu_closing {
                    self.dock_menu_closing = true;
                } else {
                    self.entry_menu = None;
                    self.entry_menu_closing = false;
                    self.dock_menu_pos = local_ptr.or(Some(pill.center()));
                    self.dock_menu_just_opened = true;
                    self.dock_menu_glass_mode = false;
                    self.dock_menu_closing = false;
                    self.dock_menu_anim = 0.0;
                }
                ctx.request_repaint();
            }
            if !menu_open {
                self.handle_drag_reposition(ctx, &bg_resp);
            }
        } else if self.dragging_anchor {
            let bg_resp = ui.interact(pill, ui.id().with("pill_bg"), Sense::click_and_drag());
            self.handle_drag_reposition(ctx, &bg_resp);
        }

        // Launching neon pulse view
        if let Some(ref info) = self.launching {
            if self.width > 120.0 && self.height > 56.0 {
                let painter = ui.painter();
                let elapsed = info.started.elapsed().as_secs_f32();
                let progress = (elapsed / LAUNCH_PULSE_SECS).clamp(0.0, 1.0);
                let text = format!("Launching\n{}", info.title);
                let flat_text = format!("Launching {}...", info.title);
                let pulse = (elapsed * 6.0).sin() * 0.5 + 0.5;
                if vertical {
                    painter.circle_filled(
                        Pos2::new(pill.center().x, pill.min.y + 20.0),
                        4.5 + pulse * 1.5,
                        Color32::from_rgba_unmultiplied(info.accent.r(), info.accent.g(), info.accent.b(), alpha),
                    );
                    painter.text(
                        Pos2::new(pill.center().x, pill.center().y + 6.0),
                        Align2::CENTER_CENTER,
                        text,
                        FontId::proportional(13.0),
                        Color32::from_rgba_unmultiplied(245, 248, 255, alpha),
                    );
                } else {
                    painter.circle_filled(
                        Pos2::new(pill.min.x + 28.0, pill.center().y - 3.0),
                        4.5 + pulse * 1.5,
                        Color32::from_rgba_unmultiplied(info.accent.r(), info.accent.g(), info.accent.b(), alpha),
                    );
                    painter.text(
                        Pos2::new(pill.center().x + 8.0, pill.center().y - 3.0),
                        Align2::CENTER_CENTER,
                        flat_text,
                        FontId::proportional(14.0),
                        Color32::from_rgba_unmultiplied(245, 248, 255, alpha),
                    );
                }
                let bar_w = (pill.width() - 48.0).max(20.0);
                let track = Rect::from_min_size(Pos2::new(pill.min.x + 24.0, pill.max.y - 12.0), Vec2::new(bar_w, 2.5));
                let bar = Rect::from_min_size(Pos2::new(pill.min.x + 24.0, pill.max.y - 12.0), Vec2::new(bar_w * progress, 2.5));
                painter.rect_filled(track, CornerRadius::same(2), Color32::from_rgba_unmultiplied(255, 255, 255, (38.0 * self.opacity) as u8));
                painter.rect_filled(bar, CornerRadius::same(2), Color32::from_rgba_unmultiplied(info.accent.r(), info.accent.g(), info.accent.b(), alpha));
                return true;
            }
        }

        if !self.is_open || (vertical && self.height < 130.0) || (!vertical && self.width < 180.0) {
            return needs_anim;
        }

        if self.open_anim_start.elapsed().as_secs_f32() < 0.85 {
            needs_anim = true;
        }
        // Smooth ~16 fps shimmer for all flowing multi-color liquid themes (Aurora/Nebula/Sunset/Oceanic/Sakura)
        if self.config.glass_theme.is_flowing() && self.is_open && self.opacity > 0.02 {
            ctx.request_repaint_after(Duration::from_millis(62));
        }

        let games = self.visible_games();
        let launchers: Vec<GameEntry> = self
            .config
            .entries
            .iter()
            .filter(|e| self.config.active_profile_contains(&e.id) && e.category.is_utility())
            .cloned()
            .collect();

        if games.is_empty() && launchers.is_empty() {
            let lang = self.config.language;
            let hk_str = self.config.hotkey.display();
            let msg = if vertical {
                "+"
            } else if self.hotkey_warning {
                return {
                    let msg_w = tr(lang, &format!("{hk_str} busy  |  Click or right-click to add a game"), &format!("{hk_str} مشغول  |  انقر أو انقر يميناً لإضافة لعبة"));
                    let empty_resp = ui.interact(pill, ui.id().with("empty_add"), Sense::click());
                    ui.painter().text(
                        pill.center(),
                        Align2::CENTER_CENTER,
                        msg_w,
                        FontId::proportional(13.0),
                        Color32::from_rgba_unmultiplied(235, 242, 255, alpha),
                    );
                    if empty_resp.clicked() && !menu_open {
                        self.pending_browse = true;
                    } else if empty_resp.secondary_clicked() {
                        self.dock_menu_pos = local_ptr.or(Some(pill.center()));
                        self.dock_menu_just_opened = true;
                        ctx.request_repaint();
                    }
                    needs_anim
                };
            } else {
                return {
                    let msg_w = tr(lang, &format!("+  Click to browse or drop .exe / .lnk / .url   |   {hk_str} toggle"), &format!("+  انقر للتصفّح أو أسقط .exe / .lnk / .url   |   {hk_str} للتبديل"));
                    let empty_resp = ui.interact(pill, ui.id().with("empty_add"), Sense::click());
                    ui.painter().text(
                        pill.center(),
                        Align2::CENTER_CENTER,
                        msg_w,
                        FontId::proportional(13.0),
                        Color32::from_rgba_unmultiplied(235, 242, 255, alpha),
                    );
                    if empty_resp.clicked() && !menu_open {
                        self.pending_browse = true;
                    } else if empty_resp.secondary_clicked() {
                        self.dock_menu_pos = local_ptr.or(Some(pill.center()));
                        self.dock_menu_just_opened = true;
                        ctx.request_repaint();
                    }
                    needs_anim
                };
            };
            let empty_resp = ui.interact(pill, ui.id().with("empty_add"), Sense::click());
            ui.painter().text(
                pill.center(),
                Align2::CENTER_CENTER,
                msg,
                FontId::proportional(if vertical { 24.0 } else { 13.0 }),
                Color32::from_rgba_unmultiplied(235, 242, 255, alpha),
            );
            if empty_resp.clicked() && !menu_open {
                self.pending_browse = true;
            } else if empty_resp.secondary_clicked() {
                self.dock_menu_pos = local_ptr.or(Some(pill.center()));
                self.dock_menu_just_opened = true;
                ctx.request_repaint();
            }
            return needs_anim;
        }

        let icon_step = (self.config.appearance.icon_size + self.config.appearance.icon_gap)
            .clamp(40.0, 84.0);
        let dock_pad = self.config.appearance.dock_padding.clamp(8.0, 32.0);
        let g_len = if games.is_empty() {
            34.0
        } else {
            games.len() as f32 * icon_step
        };
        let l_len = launchers.len() as f32 * icon_step;
        let div_len = if launchers.is_empty() { 0.0 } else { DIVIDER_SPAN };
        let show_roulette = games.iter().filter(|e| e.category.is_game()).count() >= 2;
        let roulette_len = if show_roulette { ACTION_BTN_SPAN } else { 0.0 };
        let total_span = g_len + div_len + l_len + roulette_len + ACTION_BTN_SPAN;

        // Smooth mouse-wheel + clickable chevron scroll overflow so large libraries
        // NEVER stretch or ruin the compact Dynamic Island pill shape!
        let max_len = if vertical { MAX_PILL_VERT_LEN } else { MAX_PILL_HORIZ_LEN };
        let overflows = total_span > (max_len - dock_pad * 2.0)
            || total_span > (if vertical { pill.height() } else { pill.width() } - dock_pad * 2.0 + 2.0);
        let side_pad = if overflows { 32.0_f32.max(dock_pad) } else { dock_pad };
        let inner_avail = (if vertical { pill.height() } else { pill.width() } - side_pad * 2.0).max(60.0);
        let max_scroll = if overflows { (total_span - inner_avail).max(0.0) } else { 0.0 };

        if max_scroll > 1.0 && !menu_open {
            let over_pill = local_ptr
                .map(|p| pill.expand(24.0).contains(p))
                .unwrap_or_else(|| self.cursor_inside_local.load(Ordering::Relaxed));
            if over_pill {
                let wheel_px: f32 = ui.input(|i| {
                    let mut acc = 0.0_f32;
                    for ev in &i.events {
                        if let egui::Event::MouseWheel { unit, delta, .. } = ev {
                            let d = if delta.y.abs() >= delta.x.abs() { delta.y } else { delta.x };
                            acc += match unit {
                                egui::MouseWheelUnit::Line => d * icon_step * 1.15,
                                egui::MouseWheelUnit::Page => d * inner_avail * 0.75,
                                egui::MouseWheelUnit::Point => d * 1.5,
                            };
                        }
                    }
                    if acc.abs() > 0.1 {
                        acc
                    } else {
                        let sd = if i.raw_scroll_delta.length_sq() > 0.01 {
                            i.raw_scroll_delta
                        } else {
                            i.smooth_scroll_delta
                        };
                        let d = if sd.y.abs() >= sd.x.abs() { sd.y } else { sd.x };
                        d * 1.5
                    }
                });
                if wheel_px.abs() > 0.1 {
                    self.scroll_target = (self.scroll_target - wheel_px).clamp(0.0, max_scroll);
                    needs_anim = true;
                    ctx.request_repaint();
                }
            }
        }
        // Auto-scroll smoothly when dragging a reordered icon near either overflowing edge
        if max_scroll > 1.0 && self.icon_drag_reorder.is_some() {
            if let Some(p) = local_ptr {
                let (axis_p, axis_min, axis_max) = if vertical {
                    (p.y, pill.min.y, pill.max.y)
                } else {
                    (p.x, pill.min.x, pill.max.x)
                };
                let edge_zone = 46.0;
                if axis_p < axis_min + edge_zone {
                    let k = ((axis_min + edge_zone - axis_p) / edge_zone).clamp(0.0, 1.0);
                    self.scroll_target = (self.scroll_target - 260.0 * k * dt).clamp(0.0, max_scroll);
                    needs_anim = true;
                } else if axis_p > axis_max - edge_zone {
                    let k = ((axis_p - (axis_max - edge_zone)) / edge_zone).clamp(0.0, 1.0);
                    self.scroll_target = (self.scroll_target + 260.0 * k * dt).clamp(0.0, max_scroll);
                    needs_anim = true;
                }
            }
        }
        self.scroll_target = self.scroll_target.clamp(0.0, max_scroll);
        let scroll_moving = step_scroll_anim(
            &mut self.scroll_offset,
            &mut self.scroll_vel,
            self.scroll_target,
            self.config.appearance.scroll_anim,
            dt,
        );
        if scroll_moving {
            needs_anim = true;
        }
        // Allow visible elastic rubber-band overshoot while SpringBounce is in motion;
        // clamp cleanly to exact [0, max_scroll] once settled or for other styles.
        if scroll_moving
            && max_scroll > 1.0
            && self.config.appearance.scroll_anim == ScrollAnimStyle::SpringBounce
        {
            self.scroll_offset = self.scroll_offset.clamp(-18.0, max_scroll + 18.0);
        } else {
            self.scroll_offset = self.scroll_offset.clamp(0.0, max_scroll.max(0.0));
        }

        // Live 0.85s animation preview sweep across the dock when the user picks a style in Settings
        let preview_ptr: Option<Pos2> = if let Some(started) = self.anim_preview_start {
            let t = started.elapsed().as_secs_f32() / 0.85;
            if t >= 1.0 {
                self.anim_preview_start = None;
                None
            } else {
                needs_anim = true;
                // Smooth sine-eased sweep left->right (or top->bottom) across the pill
                let u = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
                let pos = if vertical {
                    Pos2::new(
                        pill.center().x,
                        pill.min.y + side_pad + u * (pill.height() - side_pad * 2.0).max(1.0),
                    )
                } else {
                    Pos2::new(
                        pill.min.x + side_pad + u * (pill.width() - side_pad * 2.0).max(1.0),
                        pill.center().y,
                    )
                };
                Some(pos)
            }
        } else {
            None
        };
        let eff_ptr = preview_ptr.or(local_ptr);

        // Track configurable hold-to-reorder icon drag lifecycle
        let hold_reorder_secs = self.config.hold_reorder_secs.clamp(0.3, 5.0);
        let primary_down = ui.input(|i| i.pointer.primary_down());
        if menu_open || !primary_down {
            if self.icon_drag_reorder.is_some() {
                self.icon_drag_reorder = None;
                let _ = save_config(&self.config);
                self.toast = Some((
                    tr(self.config.language, "Icon order saved", "تم حفظ ترتيب الأيقونات"),
                    std::time::Instant::now(),
                ));
                ctx.request_repaint();
            }
            self.icon_hold_state = None;
        } else if let Some((ref hold_id, hold_cat, started, origin_pos)) = self.icon_hold_state {
            let drifted = local_ptr
                .map(|p| p.distance(origin_pos) > 18.0)
                .unwrap_or(true);
            if drifted {
                self.icon_hold_state = None;
            } else if started.elapsed().as_secs_f32() >= hold_reorder_secs {
                let id_owned = hold_id.clone();
                self.icon_drag_reorder = Some((id_owned.clone(), hold_cat));
                self.suppress_launch_id = Some(id_owned);
                self.icon_hold_state = None;
                if self.config.sort_order != SortOrder::Custom {
                    self.config.sort_order = SortOrder::Custom;
                    self.toast = Some((
                        tr(
                            self.config.language,
                            "Move mode (sort set to Custom)",
                            "وضع التحريك (الترتيب: يدوي)",
                        ),
                        std::time::Instant::now(),
                    ));
                }
                needs_anim = true;
                ctx.request_repaint();
            } else {
                needs_anim = true;
            }
        }
        if self.icon_drag_reorder.is_some() {
            needs_anim = true;
        }

        let mut cursor = if max_scroll > 1.0 {
            (if vertical { pill.min.y } else { pill.min.x }) + side_pad - self.scroll_offset
        } else if vertical {
            pill.center().y - total_span * 0.5
        } else {
            pill.center().x - total_span * 0.5
        };
        let fixed_axis = if vertical { pill.center().x } else { pill.center().y };
        let open_elapsed = self.open_anim_start.elapsed().as_secs_f32();
        let crown_id = self.most_played_game_id();
        let roulette_highlight_id = self
            .roulette
            .as_ref()
            .and_then(|r| r.game_ids.get(r.display_idx).cloned());

        let mut clicked_launch: Option<(String, Pos2)> = None;
        let mut open_entry_menu: Option<(String, Pos2, String)> = None;
        let mut hovered_aura: Option<[f32; 3]> = None;
        let mut slot_index: usize = 0;
        let mut reorder_slots: Vec<(String, EntryCategory, f32, f32)> = Vec::new();

        // Tight clip inset right behind the frosted scroll chevron capsules (eliminates the dead empty cap gap!)
        let clip_inset = 22.0;
        let clip_rect = if vertical {
            Rect::from_min_max(
                Pos2::new(0.0, pill.min.y + clip_inset),
                Pos2::new(self.vp_size().0, pill.max.y - clip_inset),
            )
        } else {
            Rect::from_min_max(
                Pos2::new(pill.min.x + clip_inset, 0.0),
                Pos2::new(pill.max.x - clip_inset, self.vp_size().1),
            )
        };
        let _clip_guard_used = max_scroll > 1.0;
        let prev_clip = ui.clip_rect();
        if _clip_guard_used {
            ui.set_clip_rect(clip_rect);
        }

        if games.is_empty() {
            cursor += 34.0;
        } else {
            for entry in &games {
                let (cx, cy) = if vertical {
                    (fixed_axis, cursor + icon_step * 0.5)
                } else {
                    (cursor + icon_step * 0.5, fixed_axis)
                };
                let is_crowned = crown_id.as_deref() == Some(entry.id.as_str());
                let is_r_pick = roulette_highlight_id.as_deref() == Some(entry.id.as_str())
                    || self.gamepad_focus_idx == Some(slot_index);
                let (m, c, r, hov) = self.draw_icon_slot(
                    ui,
                    entry,
                    slot_index,
                    open_elapsed,
                    cx,
                    cy,
                    pill,
                    eff_ptr,
                    dt,
                    is_crowned,
                    is_r_pick,
                );
                reorder_slots.push((entry.id.clone(), entry.category, cx, cy));
                needs_anim |= m;
                if hov || is_r_pick {
                    hovered_aura = Some([
                        f32::from(entry.accent_rgb[0]) / 255.0,
                        f32::from(entry.accent_rgb[1]) / 255.0,
                        f32::from(entry.accent_rgb[2]) / 255.0,
                    ]);
                }
                if c {
                    clicked_launch = Some((entry.id.clone(), Pos2::new(cx, cy)));
                }
                if r {
                    self.dock_menu_pos = None;
                    open_entry_menu = Some((entry.id.clone(), Pos2::new(cx, cy), entry.title.clone()));
                }
                cursor += icon_step;
                slot_index += 1;
            }
        }

        if !launchers.is_empty() {
            let d = cursor + div_len * 0.5;
            if vertical {
                ui.painter().line_segment(
                    [Pos2::new(pill.min.x + 18.0, d), Pos2::new(pill.max.x - 18.0, d)],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, (64.0 * self.opacity) as u8)),
                );
            } else {
                ui.painter().line_segment(
                    [Pos2::new(d, pill.min.y + 18.0), Pos2::new(d, pill.max.y - 18.0)],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, (64.0 * self.opacity) as u8)),
                );
            }
            cursor += div_len;

            for entry in &launchers {
                let (cx, cy) = if vertical {
                    (fixed_axis, cursor + icon_step * 0.5)
                } else {
                    (cursor + icon_step * 0.5, fixed_axis)
                };
                let (m, c, r, hov) = self.draw_icon_slot(
                    ui,
                    entry,
                    slot_index,
                    open_elapsed,
                    cx,
                    cy,
                    pill,
                    eff_ptr,
                    dt,
                    false,
                    self.gamepad_focus_idx == Some(slot_index),
                );
                reorder_slots.push((entry.id.clone(), entry.category, cx, cy));
                needs_anim |= m;
                if hov {
                    hovered_aura = Some([
                        f32::from(entry.accent_rgb[0]) / 255.0,
                        f32::from(entry.accent_rgb[1]) / 255.0,
                        f32::from(entry.accent_rgb[2]) / 255.0,
                    ]);
                }
                if c {
                    clicked_launch = Some((entry.id.clone(), Pos2::new(cx, cy)));
                }
                if r {
                    self.dock_menu_pos = None;
                    open_entry_menu = Some((entry.id.clone(), Pos2::new(cx, cy), entry.title.clone()));
                }
                cursor += icon_step;
                slot_index += 1;
            }
        }

        // Vector-drawn 4-point Prism Star Game Roulette button (zero tofu glyphs!)
        if show_roulette {
            let center = if vertical {
                Pos2::new(fixed_axis, cursor + ACTION_BTN_SPAN * 0.5)
            } else {
                Pos2::new(cursor + ACTION_BTN_SPAN * 0.5, fixed_axis)
            };
            let resp = ui.interact(Rect::from_center_size(center, Vec2::splat(36.0)), ui.id().with("roulette_btn"), Sense::click());
            let hov = resp.hovered();
            let spinning = self.roulette.is_some();
            let btn_r = if resp.is_pointer_button_down_on() {
                13.0
            } else if hov || spinning {
                15.5
            } else {
                14.0
            };
            ui.painter().circle_filled(
                center,
                btn_r,
                Color32::from_rgba_unmultiplied(
                    if spinning { 90 } else { 255 },
                    if spinning { 190 } else { 255 },
                    255,
                    ((if hov || spinning { 68.0 } else { 28.0 }) * self.opacity) as u8,
                ),
            );
            ui.painter().circle_stroke(
                center,
                btn_r,
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(
                        210,
                        230,
                        255,
                        ((if hov || spinning { 150.0 } else { 58.0 }) * self.opacity) as u8,
                    ),
                ),
            );
            let spin_angle = if spinning {
                self.roulette
                    .as_ref()
                    .filter(|r| !r.landed)
                    .map(|r| r.started.elapsed().as_secs_f32() * 9.0)
                    .unwrap_or(0.0)
            } else if hov {
                0.32
            } else {
                0.0
            };
            let star_col = if spinning {
                Color32::from_rgba_unmultiplied(250, 224, 96, alpha)
            } else {
                Color32::from_rgba_unmultiplied(238, 246, 255, alpha)
            };
            draw_prism_star(ui.painter(), center, 7.6, spin_angle, star_col);
            if hov && !menu_open {
                self.draw_inward_label(ui.painter(), center, pill, "Surprise Me (Random Game)");
            }
            if resp.clicked() && !menu_open {
                self.start_roulette();
                needs_anim = true;
            }
            cursor += ACTION_BTN_SPAN;
        }

        // Vector-drawn '+' browse & add button (crisp at every DPI!)
        let add_center = if vertical {
            Pos2::new(fixed_axis, cursor + ACTION_BTN_SPAN * 0.5)
        } else {
            Pos2::new(cursor + ACTION_BTN_SPAN * 0.5, fixed_axis)
        };
        let add_resp = ui.interact(Rect::from_center_size(add_center, Vec2::splat(36.0)), ui.id().with("quick_add_btn"), Sense::click());
        let add_hover = add_resp.hovered();
        let add_r = if add_resp.is_pointer_button_down_on() {
            13.0
        } else if add_hover {
            15.5
        } else {
            14.0
        };
        ui.painter().circle_filled(
            add_center,
            add_r,
            Color32::from_rgba_unmultiplied(255, 255, 255, ((if add_hover { 62.0 } else { 26.0 }) * self.opacity) as u8),
        );
        ui.painter().circle_stroke(
            add_center,
            add_r,
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, ((if add_hover { 120.0 } else { 52.0 }) * self.opacity) as u8)),
        );
        let plus_col = Color32::from_rgba_unmultiplied(245, 248, 255, alpha);
        let arm = 5.4;
        ui.painter().line_segment(
            [Pos2::new(add_center.x - arm, add_center.y), Pos2::new(add_center.x + arm, add_center.y)],
            Stroke::new(1.9_f32, plus_col),
        );
        ui.painter().line_segment(
            [Pos2::new(add_center.x, add_center.y - arm), Pos2::new(add_center.x, add_center.y + arm)],
            Stroke::new(1.9_f32, plus_col),
        );
        let detected_count = self.pending_detected_games.len();
        if detected_count > 0 {
            let badge_pos = Pos2::new(add_center.x + 11.0, add_center.y - 11.0);
            let badge_txt = format!("+{detected_count}");
            let badge_w = if detected_count >= 10 { 22.0 } else { 18.0 };
            let badge_r = Rect::from_center_size(badge_pos, Vec2::new(badge_w, 13.0));
            ui.painter().rect_filled(
                badge_r,
                CornerRadius::same(7),
                Color32::from_rgba_unmultiplied(56, 189, 248, alpha),
            );
            ui.painter().text(
                badge_r.center(),
                Align2::CENTER_CENTER,
                badge_txt,
                FontId::proportional(8.8),
                Color32::from_rgba_unmultiplied(8, 16, 28, alpha),
            );
        }
        if add_hover && !menu_open {
            let tip = if detected_count > 0 {
                tr(
                    self.config.language,
                    &format!("Review {detected_count} New Detected Game(s)"),
                    &format!("مراجعة {detected_count} لعبة جديدة مكتشفة"),
                )
            } else {
                tr(self.config.language, "Add Game / Launcher", "إضافة لعبة / مشغّل")
            };
            self.draw_inward_label(ui.painter(), add_center, pill, &tip);
        }
        if add_resp.clicked() && !menu_open {
            if detected_count > 0 {
                self.open_detected_games_picker(ctx);
            } else {
                self.pending_browse = true;
            }
        } else if add_resp.secondary_clicked() {
            self.dock_menu_pos = local_ptr.or(Some(add_center));
            self.dock_menu_just_opened = true;
            ctx.request_repaint();
        }

        if _clip_guard_used {
            ui.set_clip_rect(prev_clip);
        }

        // Tiny glowing active-filter indicator on the inward Dock edge when a collection
        // filter other than "All" is active and the detached floating pill is hidden.
        if self.active_tag.is_some() && self.collections_pill_anim < 0.35 && !menu_open {
            let dot_fade = (1.0 - (self.collections_pill_anim / 0.35).clamp(0.0, 1.0)) * self.opacity;
            let dot_pos = match self.dock_edge {
                DockEdge::Bottom => Pos2::new(pill.center().x, pill.min.y + 4.5),
                DockEdge::Left => Pos2::new(pill.max.x - 4.5, pill.center().y),
                DockEdge::Right => Pos2::new(pill.min.x + 4.5, pill.center().y),
            };
            let glow_col = Color32::from_rgba_unmultiplied(125, 211, 252, (95.0 * dot_fade) as u8);
            let core_col = Color32::from_rgba_unmultiplied(186, 230, 253, (235.0 * dot_fade) as u8);
            ui.painter().circle_filled(dot_pos, 5.2, glow_col);
            ui.painter().circle_filled(dot_pos, 2.2, core_col);
        }

        // Overflow uses crisp `<` / `>` chevrons + `clip_rect` directly — never paint dark
        // stair-stepped `CornerRadius::ZERO` bands over the subpixel GLSL rounded caps!
        let _ = (
            self.config.appearance.dock_corner_radius,
            vertical,
            visual_pill,
        );

        // Sleek frosted glass scroll chevron capsules tightly framing the clip seam (zero dead empty gap!)
        if max_scroll > 1.0 && !menu_open {
            let can_prev = self.scroll_offset > 2.0;
            let can_next = self.scroll_offset < max_scroll - 2.0;
            let (prev_pos, next_pos, cap_sz) = if vertical {
                (
                    Pos2::new(visual_pill.center().x, visual_pill.min.y + 16.0),
                    Pos2::new(visual_pill.center().x, visual_pill.max.y - 16.0),
                    Vec2::new(34.0, 20.0),
                )
            } else {
                (
                    Pos2::new(visual_pill.min.x + 16.0, visual_pill.center().y),
                    Pos2::new(visual_pill.max.x - 16.0, visual_pill.center().y),
                    Vec2::new(20.0, 36.0),
                )
            };
            let prev_r = Rect::from_center_size(prev_pos, cap_sz);
            let next_r = Rect::from_center_size(next_pos, cap_sz);
            let prev_resp = ui.interact(prev_r.expand(3.0), ui.id().with("scroll_prev"), Sense::click());
            let next_resp = ui.interact(next_r.expand(3.0), ui.id().with("scroll_next"), Sense::click());
            let draw_cap = |painter: &egui::Painter, r: Rect, pos: Pos2, is_prev: bool, enabled: bool, hov: bool| {
                let fill_a = if enabled { if hov { 188.0 } else { 132.0 } } else { 64.0 };
                let rim_a = if enabled { if hov { 132.0 } else { 62.0 } } else { 26.0 };
                let arrow_a = if enabled { if hov { 248.0 } else { 205.0 } } else { 58.0 };
                painter.rect_filled(
                    r,
                    CornerRadius::same(10),
                    Color32::from_rgba_unmultiplied(14, 19, 30, (fill_a * self.opacity) as u8),
                );
                painter.rect_stroke(
                    r,
                    CornerRadius::same(10),
                    Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(210, 228, 255, (rim_a * self.opacity) as u8)),
                    StrokeKind::Inside,
                );
                draw_scroll_chevron(
                    painter,
                    pos,
                    vertical,
                    is_prev,
                    Color32::from_rgba_unmultiplied(238, 246, 255, (arrow_a * self.opacity) as u8),
                );
            };
            draw_cap(ui.painter(), prev_r, prev_pos, true, can_prev, prev_resp.hovered());
            draw_cap(ui.painter(), next_r, next_pos, false, can_next, next_resp.hovered());
            if prev_resp.clicked() && can_prev {
                self.scroll_target = (self.scroll_target - icon_step * 2.0).clamp(0.0, max_scroll);
                needs_anim = true;
            }
            if next_resp.clicked() && can_next {
                self.scroll_target = (self.scroll_target + icon_step * 2.0).clamp(0.0, max_scroll);
                needs_anim = true;
            }
        }

        // Update Adaptive Prism Aura target smoothly
        if let Some(rgb) = hovered_aura {
            self.aura_target_rgb = rgb;
            self.aura_target_str = if self.roulette.is_some() { 0.85 } else { 0.44 };
        } else {
            self.aura_target_str = 0.0;
        }

        // Live drag-to-reorder swapping when cursor crosses another icon in the same category
        if let (Some((ref drag_id, drag_cat)), Some(ptr)) = (&self.icon_drag_reorder, local_ptr) {
            let drag_axis = if vertical { ptr.y } else { ptr.x };
            let mut closest: Option<(String, f32)> = None;
            for (sid, scat, scx, scy) in &reorder_slots {
                if *scat != *drag_cat {
                    continue;
                }
                let slot_axis = if vertical { *scy } else { *scx };
                let d = (drag_axis - slot_axis).abs();
                if d < ICON_STEP * 0.48
                    && closest.as_ref().map(|(_, best)| d < *best).unwrap_or(true)
                {
                    closest = Some((sid.clone(), d));
                }
            }
            if let Some((target_id, _)) = closest {
                if target_id != *drag_id {
                    if let (Some(from_i), Some(to_i)) = (
                        self.config.entries.iter().position(|e| e.id == *drag_id),
                        self.config.entries.iter().position(|e| e.id == target_id),
                    ) {
                        let target_pinned = self.config.entries[to_i].pinned;
                        let mut item = self.config.entries.remove(from_i);
                        item.pinned = target_pinned;
                        let insert_at = to_i.min(self.config.entries.len());
                        self.config.entries.insert(insert_at, item);
                        ctx.request_repaint();
                    }
                }
            }
        }

        if let Some((id, origin)) = clicked_launch {
            if self.suppress_launch_id.as_deref() == Some(id.as_str()) {
                self.suppress_launch_id = None;
            } else if !menu_open && self.icon_drag_reorder.is_none() {
                self.launch_game(&id, origin);
            }
        } else if !primary_down {
            self.suppress_launch_id = None;
        }
        if let Some((id, pos, title)) = open_entry_menu {
            // Right-clicking the SAME icon again smoothly closes its menu; a different icon switches to it!
            let same_open = self
                .entry_menu
                .as_ref()
                .map(|m| m.entry_id == id && !self.entry_menu_closing)
                .unwrap_or(false);
            if same_open {
                self.entry_menu_closing = true;
            } else {
                self.dock_menu_pos = None;
                self.dock_menu_closing = false;
                self.entry_menu_closing = false;
                self.entry_menu_anim = 0.0;
                self.entry_menu = Some(EntryMenuState {
                    entry_id: id,
                    pos,
                    mode: MenuMode::Main,
                    input_buf: title,
                    just_entered_edit: false,
                    just_opened: true,
                });
            }
            ctx.request_repaint();
        }

        // Optional pixel companion cat (`Mochi`) perched along the top rim of the dock
        if self.is_open && self.opacity > 0.25 && self.config.show_companion && !vertical {
            let [ar, ag, ab] = crate::storage::parse_hex_rgb(&self.config.appearance.accent_hex)
                .unwrap_or([56, 189, 248]);
            crate::ui::quick_hub::draw_pixel_companion(
                ui.painter(),
                visual_pill,
                self.app_start.elapsed().as_secs_f32(),
                local_ptr,
                Color32::from_rgb(ar, ag, ab),
                self.opacity,
            );
            needs_anim = true;
        }

        needs_anim
    }

    pub(crate) fn draw_inward_label(&self, painter: &egui::Painter, slot: Pos2, pill: Rect, text: &str) {
        if !self.config.appearance.show_tooltips {
            return;
        }
        let font_sz = 12.0 * self.config.appearance.label_scale.clamp(0.75, 1.4);
        let [lr, lg, lb] = crate::storage::parse_hex_rgb(&self.config.appearance.label_color_hex)
            .unwrap_or([245, 247, 250]);
        let txt_col = Color32::from_rgb(lr, lg, lb);
        let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(font_sz), txt_col);
        let box_size = galley.size() + Vec2::new(22.0, 12.0);
        let bg = self.inward_tooltip_rect(slot, pill, box_size);
        let tip_painter = painter.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("prismdeck_inward_label"),
        ));
        tip_painter.rect_filled(bg, CornerRadius::same(10), Color32::from_rgba_unmultiplied(15, 20, 34, (224.0 * self.opacity) as u8));
        tip_painter.rect_stroke(bg, CornerRadius::same(10), Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, (72.0 * self.opacity) as u8)), StrokeKind::Inside);
        tip_painter.galley(bg.center() - galley.size() * 0.5, galley, txt_col);
    }

    pub(crate) fn inward_tooltip_rect(&self, slot: Pos2, pill: Rect, box_size: Vec2) -> Rect {
        let (vp_w, vp_h) = self.vp_size();
        let mut rect = match self.dock_edge {
            DockEdge::Bottom => {
                let cx = slot.x.clamp(box_size.x * 0.5 + 12.0, vp_w - box_size.x * 0.5 - 12.0);
                Rect::from_center_size(Pos2::new(cx, pill.min.y - 12.0 - box_size.y * 0.5), box_size)
            }
            DockEdge::Left => {
                let cy = slot.y.clamp(box_size.y * 0.5 + 12.0, vp_h - box_size.y * 0.5 - 12.0);
                Rect::from_center_size(Pos2::new(pill.max.x + 12.0 + box_size.x * 0.5, cy), box_size)
            }
            DockEdge::Right => {
                let cy = slot.y.clamp(box_size.y * 0.5 + 12.0, vp_h - box_size.y * 0.5 - 12.0);
                Rect::from_center_size(Pos2::new(pill.min.x - 12.0 - box_size.x * 0.5, cy), box_size)
            }
        };
        // Avoid overlapping the floating Glass Tiles / Date / Now Playing pill
        if let Some(aux) = self.aux_strip_rect {
            if rect.intersects(aux.expand(4.0)) {
                rect = match self.dock_edge {
                    DockEdge::Bottom => {
                        let new_cy = (aux.min.y - 8.0 - box_size.y * 0.5)
                            .max(box_size.y * 0.5 + 8.0);
                        Rect::from_center_size(Pos2::new(rect.center().x, new_cy), box_size)
                    }
                    DockEdge::Left => {
                        let new_cx = (aux.max.x + 8.0 + box_size.x * 0.5)
                            .min(vp_w - box_size.x * 0.5 - 8.0);
                        Rect::from_center_size(Pos2::new(new_cx, rect.center().y), box_size)
                    }
                    DockEdge::Right => {
                        let new_cx = (aux.min.x - 8.0 - box_size.x * 0.5)
                            .max(box_size.x * 0.5 + 8.0);
                        Rect::from_center_size(Pos2::new(new_cx, rect.center().y), box_size)
                    }
                };
            }
        }
        rect
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_icon_slot(
        &mut self,
        ui: &mut egui::Ui,
        entry: &GameEntry,
        slot_index: usize,
        open_elapsed: f32,
        cx: f32,
        cy: f32,
        pill: Rect,
        ptr: Option<Pos2>,
        dt: f32,
        is_crowned: bool,
        is_roulette_pick: bool,
    ) -> (bool, bool, bool, bool) {
        let stagger_t = ((open_elapsed - slot_index as f32 * 0.028) / 0.24).clamp(0.0, 1.0);
        let entrance = ease_out_back(stagger_t).clamp(0.0, 1.15);
        let slot_alpha = (self.opacity * stagger_t.clamp(0.0, 1.0) * 255.0).round() as u8;

        let slide_off = (1.0 - entrance) * 14.0;
        let base_center = match self.dock_edge {
            DockEdge::Bottom => Pos2::new(cx, cy + slide_off),
            DockEdge::Left => Pos2::new(cx - slide_off, cy),
            DockEdge::Right => Pos2::new(cx + slide_off, cy),
        };

        let hit_size = if is_vertical_edge(self.dock_edge) {
            Vec2::new(PILL_THICKNESS - 10.0, ICON_STEP - 4.0)
        } else {
            Vec2::new(ICON_STEP - 4.0, PILL_THICKNESS - 10.0)
        };
        let resp = ui.interact(
            Rect::from_center_size(Pos2::new(cx, cy), hit_size),
            ui.id().with(&entry.id),
            Sense::click_and_drag(),
        );

        let is_dragged_self = self
            .icon_drag_reorder
            .as_ref()
            .map(|(id, _)| id == &entry.id)
            .unwrap_or(false);

        // Glowing drop-slot indicator while dragging to reorder
        if is_dragged_self {
            let glow = Color32::from_rgba_unmultiplied(125, 211, 252, (190.0 * self.opacity) as u8);
            if is_vertical_edge(self.dock_edge) {
                ui.painter().line_segment(
                    [
                        Pos2::new(pill.min.x + 12.0, cy - ICON_STEP * 0.44),
                        Pos2::new(pill.max.x - 12.0, cy - ICON_STEP * 0.44),
                    ],
                    Stroke::new(2.5_f32, glow),
                );
            } else {
                ui.painter().line_segment(
                    [
                        Pos2::new(cx - ICON_STEP * 0.44, pill.min.y + 12.0),
                        Pos2::new(cx - ICON_STEP * 0.44, pill.max.y - 12.0),
                    ],
                    Stroke::new(2.5_f32, glow),
                );
            }
        }

        // Separator / Group Divider entry: crisp hairline glass divider + optional group label
        if entry.category.is_separator() {
            let sep_op = self.config.appearance.separator_opacity.clamp(0.1, 1.0);
            let line_alpha = ((if resp.hovered() { 200.0 } else { 220.0 * sep_op }) * self.opacity) as u8;
            let line_col = Color32::from_rgba_unmultiplied(255, 255, 255, line_alpha);
            if is_vertical_edge(self.dock_edge) {
                ui.painter().line_segment(
                    [
                        Pos2::new(pill.min.x + 14.0, base_center.y),
                        Pos2::new(pill.max.x - 14.0, base_center.y),
                    ],
                    Stroke::new(2.0_f32, line_col),
                );
            } else {
                ui.painter().line_segment(
                    [
                        Pos2::new(base_center.x, pill.min.y + 14.0),
                        Pos2::new(base_center.x, pill.max.y - 14.0),
                    ],
                    Stroke::new(2.0_f32, line_col),
                );
            }
            if !entry.title.trim().is_empty() {
                let lbl_col = Color32::from_rgba_unmultiplied(226, 236, 252, (200.0 * self.opacity) as u8);
                let pill_bg = Color32::from_rgba_unmultiplied(15, 23, 42, (165.0 * self.opacity) as u8);
                let short = crate::ui::helpers::truncate_str(entry.title.trim(), 8);
                let tag_rect = Rect::from_center_size(base_center, Vec2::new(42.0, 15.0));
                ui.painter().rect_filled(tag_rect, CornerRadius::same(7), pill_bg);
                ui.painter().text(
                    tag_rect.center(),
                    Align2::CENTER_CENTER,
                    short,
                    FontId::proportional(8.8),
                    lbl_col,
                );
            }
            if resp.hovered() && self.entry_menu.is_none() && self.dock_menu_pos.is_none() {
                let tip = if entry.title.trim().is_empty() {
                    tr(
                        self.config.language,
                        "Separator (Right-click to rename/remove)",
                        "فاصل (انقر يميناً للتعديل/الحذف)",
                    )
                } else {
                    entry.title.clone()
                };
                self.draw_inward_label(ui.painter(), base_center, pill, &tip);
            }
            return (stagger_t < 1.0, false, resp.secondary_clicked(), resp.hovered());
        }
        let is_sibling_jiggle = self
            .icon_drag_reorder
            .as_ref()
            .map(|(id, cat)| id != &entry.id && *cat == entry.category)
            .unwrap_or(false);

        // Start 2-second hold timer when primary button presses down on this icon
        let menu_open = self.entry_menu.is_some() || self.dock_menu_pos.is_some();
        if !menu_open
            && self.icon_drag_reorder.is_none()
            && self.icon_hold_state.is_none()
            && resp.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.primary_down())
        {
            if let Some(p) = ptr {
                self.icon_hold_state = Some((
                    entry.id.clone(),
                    entry.category,
                    std::time::Instant::now(),
                    p,
                ));
            }
        }

        let hold_reorder_secs = self.config.hold_reorder_secs.clamp(0.3, 5.0);
        let hold_progress: f32 = self
            .icon_hold_state
            .as_ref()
            .filter(|(id, _, _, _)| id == &entry.id)
            .map(|(_, _, started, _)| {
                (started.elapsed().as_secs_f32() / hold_reorder_secs).clamp(0.0, 1.0)
            })
            .unwrap_or(0.0);

        let dist = ptr
            .map(|p| {
                if is_vertical_edge(self.dock_edge) {
                    (p.y - cy).abs().hypot((p.x - cx).abs() * 0.7)
                } else {
                    (p.x - cx).abs().hypot((p.y - cy).abs() * 0.7)
                }
            })
            .unwrap_or(999.0);
        let anim_style = self.config.appearance.scroll_anim;
        let mag_delta = (self.config.appearance.hover_scale.clamp(1.0, 1.55) - 1.0).max(0.0);
        let ptr_near_pill = ptr.map(|p| pill.expand(40.0).contains(p)).unwrap_or(false);
        let mut wave_push: f32 = 0.0;
        let mut carousel_dim: f32 = 1.0;
        let mut carousel_focused = false;
        let mut hover_mag = match anim_style {
            ScrollAnimStyle::WaveMagnify => {
                // True macOS/Nexus parabolic fish-eye wave rippling across 3–4 neighboring icons
                // plus smooth outward neighbor spreading so magnified icons breathe cleanly.
                let wave_r = 175.0;
                if let Some(p) = ptr {
                    let signed_axis = if is_vertical_edge(self.dock_edge) {
                        cy - p.y
                    } else {
                        cx - p.x
                    };
                    if dist < wave_r {
                        let norm = 1.0 - dist / wave_r;
                        let push_bell = (norm * std::f32::consts::PI).sin();
                        wave_push = signed_axis.signum() * push_bell * (10.5 + mag_delta * 12.0);
                    }
                }
                if dist < wave_r {
                    1.0 + (mag_delta * 1.45 + 0.08) * (1.0 - dist / wave_r).powi(2)
                } else {
                    1.0
                }
            }
            ScrollAnimStyle::CarouselFocus => {
                // Spotlight carousel: active icon pops large & bright while non-focused icons
                // noticeably recede in scale and opacity so focus jumps out immediately.
                let focus_r = 88.0;
                if ptr_near_pill {
                    if dist < focus_r {
                        let t = (1.0 - dist / focus_r).powi(2);
                        carousel_dim = 0.54 + 0.46 * t;
                        carousel_focused = t > 0.45;
                        0.78 + (0.22 + mag_delta * 1.35 + 0.12) * t
                    } else {
                        carousel_dim = 0.54;
                        0.78
                    }
                } else {
                    1.0
                }
            }
            ScrollAnimStyle::SpringBounce => {
                // Punchy spring pop with generous overshoot & bounce
                let r = 98.0;
                if dist < r {
                    1.0 + (mag_delta * 1.25 + 0.06) * (1.0 - dist / r).powi(2)
                } else {
                    1.0
                }
            }
            ScrollAnimStyle::InstantSnap => {
                // Crisp zero-ease step snap strictly on the hovered icon
                if dist < ICON_STEP * 0.54 {
                    1.0 + (mag_delta * 0.85).max(0.18)
                } else {
                    1.0
                }
            }
            ScrollAnimStyle::SmoothGlide => {
                if dist < 96.0 {
                    1.0 + mag_delta * (1.0 - dist / 96.0).powi(2)
                } else {
                    1.0
                }
            }
        };
        if is_roulette_pick {
            hover_mag = hover_mag.max(1.28);
            carousel_dim = 1.0;
        }
        let target_scale = if resp.is_pointer_button_down_on() {
            hover_mag * 0.85
        } else {
            hover_mag
        };

        let smooth = self.config.appearance.hover_smoothness.clamp(0.4, 2.0);
        let (scale, vel) = self.icon_scales.entry(entry.id.clone()).or_insert((1.0, 0.0));
        let moving = if anim_style == ScrollAnimStyle::InstantSnap {
            let changed = (*scale - target_scale).abs() > 0.001;
            *scale = target_scale;
            *vel = 0.0;
            changed
        } else {
            let (stiff, damp) = match anim_style {
                ScrollAnimStyle::SpringBounce => (430.0 * smooth, 11.5 * smooth.sqrt()),
                ScrollAnimStyle::WaveMagnify => (310.0 * smooth, 19.5 * smooth.sqrt()),
                ScrollAnimStyle::CarouselFocus => (360.0 * smooth, 20.0 * smooth.sqrt()),
                _ => (340.0 * smooth, 22.0 * smooth.sqrt()),
            };
            spring_step(scale, vel, target_scale, stiff, damp, dt)
        };
        let s = *scale * entrance.max(0.6);

        let base_sz = self.config.appearance.icon_size.clamp(32.0, 62.0);
        let size = base_sz * if is_dragged_self { 1.22 } else { s };
        let lift_mult = match anim_style {
            ScrollAnimStyle::SpringBounce => 0.85,
            ScrollAnimStyle::WaveMagnify => 0.72,
            ScrollAnimStyle::CarouselFocus => 0.90,
            ScrollAnimStyle::InstantSnap => 0.45,
            ScrollAnimStyle::SmoothGlide => 0.42,
        };
        let lift = (s - 1.0).max(0.0) * 18.0 * lift_mult;
        let jiggle = if is_sibling_jiggle {
            let t = self.app_start.elapsed().as_secs_f32();
            (t * 20.0 + slot_index as f32 * 1.7).sin() * 1.5
        } else {
            0.0
        };
        let mut icon_center = match self.dock_edge {
            DockEdge::Bottom => Pos2::new(base_center.x + jiggle + wave_push, base_center.y - lift),
            DockEdge::Left => Pos2::new(base_center.x + lift, base_center.y + jiggle + wave_push),
            DockEdge::Right => Pos2::new(base_center.x - lift, base_center.y + jiggle + wave_push),
        };
        if is_dragged_self {
            if let Some(p) = ptr {
                if is_vertical_edge(self.dock_edge) {
                    icon_center.y = p.y.clamp(pill.min.y + 24.0, pill.max.y - 24.0);
                } else {
                    icon_center.x = p.x.clamp(pill.min.x + 24.0, pill.max.x - 24.0);
                }
            }
        }
        let icon_rect = Rect::from_center_size(icon_center, Vec2::splat(size));

        let matched_win = self.running_windows.matched_by_entry.get(&entry.id).cloned();
        let is_running = self.running_ids_cache.contains(&entry.id) || matched_win.is_some();
        let painter = ui.painter();

        if is_dragged_self {
            painter.circle_filled(
                icon_rect.center(),
                size * 0.62,
                Color32::from_rgba_unmultiplied(125, 211, 252, (110.0 * self.opacity) as u8),
            );
            painter.rect_stroke(
                icon_rect.expand(3.5),
                CornerRadius::same(13),
                Stroke::new(
                    2.0_f32,
                    Color32::from_rgba_unmultiplied(255, 255, 255, (235.0 * self.opacity) as u8),
                ),
                StrokeKind::Outside,
            );
        }

        if hold_progress > 0.09 {
            let frac = ((hold_progress - 0.09) / 0.91).clamp(0.0, 1.0);
            let segs = 28usize;
            let active_segs = ((segs as f32) * frac).ceil() as usize;
            let ring_r = size * 0.56;
            let ring_col = Color32::from_rgba_unmultiplied(
                125,
                211,
                252,
                ((135.0 + 120.0 * frac) * self.opacity) as u8,
            );
            for k in 0..active_segs.min(segs) {
                let a0 = -std::f32::consts::FRAC_PI_2 + (k as f32 / segs as f32) * std::f32::consts::TAU;
                let a1 = -std::f32::consts::FRAC_PI_2 + ((k + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                painter.line_segment(
                    [
                        Pos2::new(icon_rect.center().x + a0.cos() * ring_r, icon_rect.center().y + a0.sin() * ring_r),
                        Pos2::new(icon_rect.center().x + a1.cos() * ring_r, icon_rect.center().y + a1.sin() * ring_r),
                    ],
                    Stroke::new(2.2_f32, ring_col),
                );
            }
        }

        if s > 1.04 || is_roulette_pick {
            let t = ((s - 1.0) / 0.36).clamp(0.0, 1.0);
            let er = entry.accent_rgb[0];
            let eg = entry.accent_rgb[1];
            let eb = entry.accent_rgb[2];
            let c = icon_rect.center();
            let draw_bar = |painter: &egui::Painter| {
                let bar_w = size * (0.38 + 0.24 * t);
                let bar_y = icon_rect.bottom() + 4.0;
                let halo_r = Rect::from_center_size(Pos2::new(c.x, bar_y), Vec2::new(bar_w + 8.0, 5.2));
                painter.rect_filled(
                    halo_r,
                    CornerRadius::same(3),
                    Color32::from_rgba_unmultiplied(er, eg, eb, (t * 62.0 * self.opacity).min(72.0) as u8),
                );
                let bar_r = Rect::from_center_size(Pos2::new(c.x, bar_y), Vec2::new(bar_w, 2.4));
                painter.rect_filled(
                    bar_r,
                    CornerRadius::same(2),
                    Color32::from_rgba_unmultiplied(
                        (er as u16 + 70).min(255) as u8,
                        (eg as u16 + 70).min(255) as u8,
                        (eb as u16 + 70).min(255) as u8,
                        (t * 215.0 * self.opacity).min(230.0) as u8,
                    ),
                );
            };
            let draw_frame = |painter: &egui::Painter| {
                let fr = icon_rect.expand(4.0);
                painter.rect_filled(
                    fr,
                    CornerRadius::same(12),
                    Color32::from_rgba_unmultiplied(er, eg, eb, (t * 44.0 * self.opacity).min(56.0) as u8),
                );
                painter.rect_stroke(
                    fr,
                    CornerRadius::same(12),
                    Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(er, eg, eb, (t * 175.0 * self.opacity).min(195.0) as u8)),
                    StrokeKind::Inside,
                );
                painter.line_segment(
                    [Pos2::new(fr.left() + 8.0, fr.top() + 1.0), Pos2::new(fr.right() - 8.0, fr.top() + 1.0)],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, (t * 145.0 * self.opacity).min(165.0) as u8)),
                );
            };
            match self.config.icon_hover_effect {
                crate::storage::IconHoverEffect::Bar => {
                    draw_bar(painter);
                }
                crate::storage::IconHoverEffect::Glow => {
                    let glow_a = (t * 92.0 * self.opacity).min(108.0) as u8;
                    painter.circle_filled(c, size * 0.56, Color32::from_rgba_unmultiplied(er, eg, eb, glow_a));
                }
                crate::storage::IconHoverEffect::Ring => {
                    painter.circle_stroke(
                        c,
                        size * 0.56,
                        Stroke::new(4.2_f32, Color32::from_rgba_unmultiplied(er, eg, eb, (t * 48.0 * self.opacity).min(60.0) as u8)),
                    );
                    painter.circle_stroke(
                        c,
                        size * 0.56,
                        Stroke::new(1.6_f32, Color32::from_rgba_unmultiplied(er, eg, eb, (t * 210.0 * self.opacity).min(225.0) as u8)),
                    );
                }
                crate::storage::IconHoverEffect::Frame => {
                    draw_frame(painter);
                }
                crate::storage::IconHoverEffect::Prism => {
                    draw_frame(painter);
                    draw_bar(painter);
                }
            }
        }

        if is_running {
            painter.circle_stroke(
                icon_rect.center(),
                size * 0.54,
                Stroke::new(1.8_f32, Color32::from_rgba_unmultiplied(52, 211, 153, (175.0 * self.opacity) as u8)),
            );
        }

        if is_roulette_pick {
            painter.rect_stroke(
                icon_rect.expand(3.0),
                CornerRadius::same(12),
                Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, slot_alpha)),
                StrokeKind::Outside,
            );
        }

        if carousel_focused {
            painter.rect_stroke(
                icon_rect.expand(3.0),
                CornerRadius::same(12),
                Stroke::new(
                    1.5_f32,
                    Color32::from_rgba_unmultiplied(255, 255, 255, (140.0 * self.opacity) as u8),
                ),
                StrokeKind::Outside,
            );
        }

        let is_broken = self.broken_entry_ids.contains(&entry.id);
        if entry.category.is_stack() {
            // Render a frosted 2x2 mini-grid glass stack tile showing up to 4 child icons!
            painter.rect_filled(
                icon_rect,
                CornerRadius::same(11),
                Color32::from_rgba_unmultiplied(24, 34, 54, (205.0 * self.opacity) as u8),
            );
            painter.rect_stroke(
                icon_rect,
                CornerRadius::same(11),
                Stroke::new(
                    1.2_f32,
                    Color32::from_rgba_unmultiplied(125, 211, 252, (140.0 * self.opacity) as u8),
                ),
                StrokeKind::Inside,
            );
            if entry.stack_items.is_empty() {
                let c = icon_rect.center();
                let w = icon_rect.width() * 0.42;
                let h = icon_rect.height() * 0.14;
                for row in [-1.0_f32, 0.0, 1.0] {
                    painter.rect_filled(
                        Rect::from_center_size(
                            Pos2::new(c.x, c.y + row * (h + 2.5)),
                            Vec2::new(w, h),
                        ),
                        CornerRadius::same(2),
                        Color32::from_rgba_unmultiplied(186, 230, 253, slot_alpha),
                    );
                }
            } else {
                let pad = 4.5_f32;
                let gap = 2.5_f32;
                let cell = ((icon_rect.width() - pad * 2.0 - gap) * 0.5).max(8.0);
                for (ci, child) in entry.stack_items.iter().take(4).enumerate() {
                    let col = (ci % 2) as f32;
                    let row = (ci / 2) as f32;
                    let cr = Rect::from_min_size(
                        Pos2::new(
                            icon_rect.min.x + pad + col * (cell + gap),
                            icon_rect.min.y + pad + row * (cell + gap),
                        ),
                        Vec2::splat(cell),
                    );
                    if let Some(ctex) = self.textures.get(&child.id) {
                        painter.image(
                            ctex.id(),
                            cr,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::from_rgba_unmultiplied(255, 255, 255, slot_alpha),
                        );
                    } else {
                        painter.rect_filled(
                            cr,
                            CornerRadius::same(3),
                            Color32::from_rgba_unmultiplied(
                                child.accent_rgb[0],
                                child.accent_rgb[1],
                                child.accent_rgb[2],
                                slot_alpha,
                            ),
                        );
                    }
                }
            }
        } else if let Some(tex) = self.textures.get(&entry.id) {
            let base_alpha = if is_broken {
                f32::from(slot_alpha) * 0.42
            } else {
                f32::from(slot_alpha)
            };
            let img_alpha = (base_alpha * carousel_dim).round().clamp(0.0, 255.0) as u8;
            painter.image(
                tex.id(),
                icon_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::from_rgba_unmultiplied(255, 255, 255, img_alpha),
            );
        }
        if is_broken {
            let warn_pos = Pos2::new(icon_rect.max.x - 3.0, icon_rect.min.y + 3.0);
            painter.circle_filled(
                warn_pos,
                5.0,
                Color32::from_rgba_unmultiplied(245, 158, 11, slot_alpha),
            );
            painter.text(
                warn_pos,
                Align2::CENTER_CENTER,
                "!",
                FontId::proportional(8.5),
                Color32::from_rgba_unmultiplied(15, 18, 28, slot_alpha),
            );
        } else if entry.pinned {
            let pin_pos = Pos2::new(icon_rect.min.x + 3.0, icon_rect.min.y + 3.0);
            painter.circle_filled(
                pin_pos,
                3.0,
                Color32::from_rgba_unmultiplied(56, 189, 248, slot_alpha),
            );
        }

        // Golden Playtime Crown diamond on the user's #1 most-played game!
        if is_crowned {
            let cp = Pos2::new(icon_rect.center().x, icon_rect.min.y - 4.0);
            let pts = vec![
                Pos2::new(cp.x, cp.y - 3.6),
                Pos2::new(cp.x + 3.6, cp.y),
                Pos2::new(cp.x, cp.y + 3.6),
                Pos2::new(cp.x - 3.6, cp.y),
            ];
            painter.add(egui::Shape::convex_polygon(
                pts,
                Color32::from_rgba_unmultiplied(250, 204, 21, slot_alpha),
                Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(120, 70, 0, slot_alpha)),
            ));
        }

        // Glowing running indicator bar anchored to outer pill edge
        if is_running {
            let win_count = matched_win.as_ref().map(|m| m.window_count).unwrap_or(1);
            let bar_len = if win_count > 1 { 18.0 } else { 13.0 };
            let bar_rect = match self.dock_edge {
                DockEdge::Bottom => Rect::from_center_size(
                    Pos2::new(icon_center.x, pill.max.y - 6.5),
                    Vec2::new(bar_len, 3.2),
                ),
                DockEdge::Left => Rect::from_center_size(
                    Pos2::new(pill.min.x + 6.5, icon_center.y),
                    Vec2::new(3.2, bar_len),
                ),
                DockEdge::Right => Rect::from_center_size(
                    Pos2::new(pill.max.x - 6.5, icon_center.y),
                    Vec2::new(3.2, bar_len),
                ),
            };
            painter.rect_filled(
                bar_rect.expand(1.4),
                CornerRadius::same(3),
                Color32::from_rgba_unmultiplied(52, 211, 153, (78.0 * self.opacity) as u8),
            );
            painter.rect_filled(
                bar_rect,
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(110, 231, 183, slot_alpha),
            );
        }

        let show_roulette_tip = is_roulette_pick
            && self.roulette.as_ref().map(|r| r.landed).unwrap_or(false)
            && self.entry_menu.is_none()
            && self.dock_menu_pos.is_none();

        let hovered_for_preview = resp.hovered()
            && self.entry_menu.is_none()
            && self.dock_menu_pos.is_none()
            && self.scan_picker.is_none()
            && !self.playtime_dashboard_open
            && self.icon_drag_reorder.is_none()
            && self.launching.is_none();
        if resp.hovered() {
            if self.last_hover_sound_id.as_deref() != Some(entry.id.as_str()) {
                self.last_hover_sound_id = Some(entry.id.clone());
                crate::sound_cues::play_cue_if_enabled(
                    &self.config.sounds,
                    crate::sound_cues::SoundCue::Hover,
                );
            }
        } else if self.last_hover_sound_id.as_deref() == Some(entry.id.as_str()) {
            self.last_hover_sound_id = None;
        }
        let mut showed_dwm_preview = false;
        if hovered_for_preview {
            if let Some(ref mw) = matched_win {
                self.hover_preview_target = Some((
                    entry.id.clone(),
                    icon_center,
                    mw.primary_hwnd,
                    mw.primary_title.clone(),
                    mw.window_count,
                ));
                showed_dwm_preview = true;
            }
        }

        if (resp.hovered() || show_roulette_tip)
            && !showed_dwm_preview
            && self.entry_menu.is_none()
            && self.dock_menu_pos.is_none()
            && self.icon_drag_reorder.is_none()
        {
            if resp.hovered() && ui.input(|i| i.key_pressed(egui::Key::F2)) {
                self.entry_menu = Some(EntryMenuState {
                    entry_id: entry.id.clone(),
                    pos: Pos2::new(cx, cy),
                    mode: MenuMode::Rename,
                    input_buf: entry.title.clone(),
                    just_entered_edit: true,
                    just_opened: true,
                });
                ui.ctx().request_repaint();
            }

            let title_text = if show_roulette_tip {
                tr(self.config.language, &format!("Tonight's Pick: {}", entry.title), &format!("اختيار الليلة: {}", entry.title))
            } else {
                entry.title.clone()
            };
            let title_galley = painter.layout_no_wrap(title_text, FontId::proportional(12.5), Color32::WHITE);

            let is_game = entry.category == EntryCategory::Game;
            let sub_text = if show_roulette_tip {
                tr(self.config.language, "Click to launch now", "انقر للتشغيل الآن")
            } else if is_running && is_game {
                let elapsed_sess = self
                    .session_unix_cache
                    .get(&entry.id)
                    .map(|s| now_unix().saturating_sub(*s))
                    .unwrap_or(0);
                format!(
                    "{}  |  {} {}",
                    format_playtime(entry.total_play_secs),
                    tr(self.config.language, "Playing", "قيد اللعب"),
                    format_session_timer(elapsed_sess)
                )
            } else if is_running {
                format!(
                    "{}  |  {}",
                    entry.category.label(self.config.language),
                    tr(self.config.language, "Running", "يعمل")
                )
            } else if is_game {
                let eff_tags = entry.effective_tags();
                let tag_part = if eff_tags.is_empty() {
                    String::new()
                } else {
                    format!("  |  {}", eff_tags.join(", "))
                };
                let note_part = if entry.notes.trim().is_empty() {
                    String::new()
                } else {
                    format!(
                        "  |  {}",
                        crate::ui::helpers::truncate_str(entry.notes.trim(), 28)
                    )
                };
                format!(
                    "{}  |  {}{}{}",
                    format_playtime(entry.total_play_secs),
                    format_last_played_lang(entry.last_played_unix, false, self.config.language),
                    tag_part,
                    note_part
                )
            } else {
                let note_part = if entry.notes.trim().is_empty() {
                    String::new()
                } else {
                    format!(
                        "  |  {}",
                        crate::ui::helpers::truncate_str(entry.notes.trim(), 28)
                    )
                };
                format!("{}{}", entry.category.label(self.config.language), note_part)
            };
            let sub_color = if show_roulette_tip {
                Color32::from_rgb(250, 204, 21)
            } else if is_running {
                Color32::from_rgb(52, 211, 153)
            } else {
                Color32::from_rgb(190, 206, 234)
            };
            let sub_galley = painter.layout_no_wrap(sub_text, FontId::proportional(11.0), sub_color);

            let box_size = Vec2::new(
                title_galley.size().x.max(sub_galley.size().x) + 24.0,
                title_galley.size().y + sub_galley.size().y + 14.0,
            );
            let bg = self.inward_tooltip_rect(Pos2::new(cx, cy), pill, box_size);
            let tip_painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("prismdeck_icon_tooltip"),
            ));

            tip_painter.rect_filled(bg.translate(Vec2::new(0.0, 2.0)).expand(2.5), CornerRadius::same(12), Color32::from_rgba_unmultiplied(4, 6, 14, (36.0 * self.opacity) as u8));
            tip_painter.rect_filled(bg, CornerRadius::same(11), Color32::from_rgba_unmultiplied(15, 20, 34, (224.0 * self.opacity) as u8));
            tip_painter.rect_stroke(
                bg,
                CornerRadius::same(11),
                Stroke::new(
                    1.0_f32,
                    if show_roulette_tip {
                        Color32::from_rgba_unmultiplied(250, 204, 21, (140.0 * self.opacity) as u8)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, (72.0 * self.opacity) as u8)
                    },
                ),
                StrokeKind::Inside,
            );
            tip_painter.galley(Pos2::new(bg.center().x - title_galley.size().x * 0.5, bg.min.y + 6.0), title_galley, Color32::WHITE);
            tip_painter.galley(Pos2::new(bg.center().x - sub_galley.size().x * 0.5, bg.max.y - sub_galley.size().y - 6.0), sub_galley, sub_color);
        }

        (moving || stagger_t < 1.0, resp.clicked(), resp.secondary_clicked(), resp.hovered())
    }
}

pub(crate) fn draw_scroll_chevron(painter: &egui::Painter, c: Pos2, vertical: bool, is_prev: bool, color: Color32) {
    let s = 4.2;
    let stroke = Stroke::new(1.7_f32, color);
    if vertical {
        let dir = if is_prev { -1.0 } else { 1.0 };
        painter.line_segment([Pos2::new(c.x - s, c.y - dir * 2.0), Pos2::new(c.x, c.y + dir * 2.4)], stroke);
        painter.line_segment([Pos2::new(c.x, c.y + dir * 2.4), Pos2::new(c.x + s, c.y - dir * 2.0)], stroke);
    } else {
        let dir = if is_prev { -1.0 } else { 1.0 };
        painter.line_segment([Pos2::new(c.x - dir * 2.0, c.y - s), Pos2::new(c.x + dir * 2.4, c.y)], stroke);
        painter.line_segment([Pos2::new(c.x + dir * 2.4, c.y), Pos2::new(c.x - dir * 2.0, c.y + s)], stroke);
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn pill_corner_chord_inset(dist_from_end: f32, radius: f32) -> f32 {
    if dist_from_end >= radius || radius <= 0.0 {
        return 0.0;
    }
    let dx = (radius - dist_from_end).max(0.0);
    (radius - (radius * radius - dx * dx).max(0.0).sqrt()).max(0.0)
}

pub(crate) fn draw_prism_star(painter: &egui::Painter, center: Pos2, outer_r: f32, angle: f32, color: Color32) {
    let inner_r = outer_r * 0.36;
    let mut pts = Vec::with_capacity(8);
    for i in 0..8 {
        let a = angle - std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::FRAC_PI_4;
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        pts.push(Pos2::new(center.x + a.cos() * r, center.y + a.sin() * r));
    }
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

#[cfg(test)]
mod tests {
    use super::pill_corner_chord_inset;

    #[test]
    fn overflow_fade_chord_inset_stays_strictly_inside_rounded_corner() {
        let r = 28.0_f32;
        assert!((pill_corner_chord_inset(0.0, r) - r).abs() < 0.01);
        assert!((pill_corner_chord_inset(r, r)).abs() < 0.01);
        assert_eq!(pill_corner_chord_inset(r + 10.0, r), 0.0);
        let mid = pill_corner_chord_inset(14.0, r);
        assert!(mid > 3.5 && mid < 4.5, "unexpected mid inset {mid}");
    }
}