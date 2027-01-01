//! Two-column Liquid Glass Settings Panel (safe, offline-by-default port).
//! - Slim icon sidebar (Left in LTR, mirrored to Right in Arabic RTL)
//! - Instant cross-category Search bar with clear (`x`) button
//! - 5 Tabs: Appearance, Display, Controls, Library, About & Stats
//! - Rendered directly on the real GLSL 330 Liquid Glass SDF shader.

use crate::app::{PrismDeckApp, SettingsTab};
use crate::auto_categorize::categorize_library;
use crate::gamepad::ControllerFamily;
use crate::i18n::{tr, Language};
use crate::scanner::detect_broken_entry_ids;
use crate::storage::{
    format_playtime, save_config, save_sgdb_key, DockEdge, EntryCategory, GlassPreset, GlassTheme,
    HotkeyConfig, ScrollAnimStyle, SortOrder, DEFAULT_GAMEPAD_SUMMON_MASK,
};
use crate::ui::helpers::{ease_out_cubic, egui_key_to_vk};
use crate::ui::menus::{
    align_label, color_swatch_dot, glass_divider, side_chip, GlassMenuStyle,
};
use crate::win_utils::{
    apply_stream_visibility, focus_window, monitor_dpi_scale_for_point, open_data_folder,
    open_https_url, open_releases_page, primary_work_area, rebind_global_hotkey,
    set_autostart_enabled,
};
use egui::{
    Align2, Color32, Context, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};
use std::sync::atomic::Ordering;
use std::time::Instant;

struct PanelActions {
    keep_open: bool,
    instant_close: bool,
    clicked_inside: bool,
    switch_edge: Option<DockEdge>,
    new_theme: Option<GlassTheme>,
}

impl PrismDeckApp {
    pub(crate) fn draw_settings_panel(&mut self, ctx: &Context) {
        let Some(pos) = self.dock_menu_pos else {
            return;
        };
        let lang = self.config.language;
        let is_rtl = lang.is_rtl();
        let just_opened = self.dock_menu_just_opened;
        self.dock_menu_just_opened = false;

        let mut act = PanelActions {
            keep_open: !self.dock_menu_closing,
            instant_close: false,
            clicked_inside: false,
            switch_edge: None,
            new_theme: None,
        };

        let recording_pad = self.gamepad.recording_combo.load(Ordering::Relaxed);
        let eased = ease_out_cubic(self.dock_menu_anim.clamp(0.0, 1.0));
        let (pivot, base_anchor) = self.menu_anchor(pos);
        let anchor = base_anchor + self.menu_slide_offset(eased);
        let (vp_w, vp_h) = self.vp_size();
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));
        let mut style = self.glass_menu_style();
        if self.config.glass_theme != GlassTheme::Frost {
            style.text = Color32::from_rgb(244, 247, 252);
            style.title_accent = Color32::from_rgba_unmultiplied(226, 236, 252, 210);
            style.muted = Color32::from_rgba_unmultiplied(198, 210, 232, 178);
        }

        let accent_rgb_f = self.config.glass_theme.rgb(self.config.glass_custom_hue);
        let accent_col = if let Some([ar, ag, ab]) =
            crate::storage::parse_hex_rgb(&self.config.appearance.accent_hex)
        {
            Color32::from_rgb(ar, ag, ab)
        } else if self.config.glass_theme == GlassTheme::Frost {
            // High-contrast royal blue accent on light frosted glass (never white-on-white!)
            Color32::from_rgb(37, 99, 235)
        } else if self.config.glass_theme == GlassTheme::Adaptive {
            Color32::from_rgb(56, 189, 248)
        } else {
            Color32::from_rgb(
                (accent_rgb_f[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (accent_rgb_f[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (accent_rgb_f[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            )
        };

        let total_w = match self.dock_edge {
            DockEdge::Bottom => (vp_w - 36.0).clamp(460.0, 652.0),
            DockEdge::Left | DockEdge::Right => (vp_w - 110.0).clamp(360.0, 520.0),
        };
        let sidebar_w = if total_w >= 500.0 { 180.0 } else { 142.0 };
        let content_w = (total_w - sidebar_w - 33.0).max(200.0);
        let max_body_h = match self.dock_edge {
            DockEdge::Bottom => (base_anchor.y - 36.0).clamp(240.0, 380.0),
            DockEdge::Left | DockEdge::Right => (vp_h - 68.0).clamp(260.0, 440.0),
        };
        let local_ptr = ctx.input(|i| i.pointer.hover_pos());
        let reduced_motion = self.config.reduced_motion;

        let area_resp = egui::Area::new(egui::Id::new("prismdeck_dock_menu"))
            .pivot(pivot)
            .fixed_pos(anchor)
            .constrain_to(constrain)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.multiply_opacity(eased);
                ui.visuals_mut().override_text_color = Some(style.text);
                ui.visuals_mut().widgets.inactive.fg_stroke.color = style.text;
                let hover_fg = if style.is_light {
                    Color32::from_rgb(15, 23, 42)
                } else {
                    Color32::WHITE
                };
                ui.visuals_mut().widgets.hovered.fg_stroke.color = hover_fg;
                ui.visuals_mut().widgets.active.fg_stroke.color = hover_fg;
                ui.visuals_mut().selection.stroke = Stroke::new(1.2_f32, accent_col);
                ui.visuals_mut().selection.bg_fill = Color32::from_rgba_unmultiplied(
                    accent_col.r(),
                    accent_col.g(),
                    accent_col.b(),
                    68,
                );
                // Refined floating thin pill scrollbar matching macOS / Arc / Linear
                {
                    let sc = &mut ui.spacing_mut().scroll;
                    sc.floating = true;
                    sc.bar_width = 4.0;
                    sc.floating_width = 4.0;
                    sc.floating_allocated_width = 0.0;
                    sc.handle_min_length = 28.0;
                    sc.bar_inner_margin = 2.0;
                    sc.bar_outer_margin = 1.0;
                    let w = &mut ui.visuals_mut().widgets;
                    w.inactive.bg_fill = if style.is_light {
                        Color32::from_rgba_unmultiplied(15, 23, 42, 42)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 38)
                    };
                    w.hovered.bg_fill = if style.is_light {
                        Color32::from_rgba_unmultiplied(15, 23, 42, 92)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 86)
                    };
                    w.active.bg_fill = accent_col.gamma_multiply(0.92);
                }

                let bg_idx = ui.painter().add(egui::Shape::Noop);
                let is_frost = self.config.glass_theme == GlassTheme::Frost;
                let panel_veil = if is_frost {
                    // Calm smoked silver-blue glass (zero bright white glare!)
                    Color32::from_rgba_unmultiplied(148, 162, 182, 228)
                } else {
                    Color32::from_rgba_unmultiplied(9, 12, 20, 226)
                };
                let panel_rim = if is_frost {
                    Color32::from_rgba_unmultiplied(15, 23, 42, 42)
                } else {
                    Color32::from_rgba_unmultiplied(190, 214, 248, 36)
                };

                let frame_resp = Frame::new()
                    .fill(panel_veil)
                    .stroke(Stroke::new(0.9_f32, panel_rim))
                    .corner_radius(CornerRadius::same(22))
                    .inner_margin(Margin::symmetric(20, 16))
                    .show(ui, |ui| {
                        ui.set_width(total_w);

                        self.draw_settings_top_bar(ui, ctx, lang, &style, accent_col, &mut act);
                        ui.add_space(4.0);
                        glass_divider(ui);
                        ui.add_space(4.0);

                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 16.0;
                            let div_h = max_body_h;
                            if is_rtl {
                                ui.vertical(|ui| {
                                    ui.set_width(content_w);
                                    ui.set_max_width(content_w);
                                    self.draw_settings_content(
                                        ui, ctx, lang, is_rtl, &style, accent_col, max_body_h,
                                        recording_pad, reduced_motion, &mut act,
                                    );
                                });
                                draw_vertical_glass_divider(ui, div_h);
                                ui.vertical(|ui| {
                                    ui.set_width(sidebar_w);
                                    ui.set_max_width(sidebar_w);
                                    self.draw_settings_sidebar(
                                        ui, ctx, lang, is_rtl, &style, accent_col, &mut act,
                                    );
                                });
                            } else {
                                ui.vertical(|ui| {
                                    ui.set_width(sidebar_w);
                                    ui.set_max_width(sidebar_w);
                                    self.draw_settings_sidebar(
                                        ui, ctx, lang, is_rtl, &style, accent_col, &mut act,
                                    );
                                });
                                draw_vertical_glass_divider(ui, div_h);
                                ui.vertical(|ui| {
                                    ui.set_width(content_w);
                                    ui.set_max_width(content_w);
                                    self.draw_settings_content(
                                        ui, ctx, lang, is_rtl, &style, accent_col, max_body_h,
                                        recording_pad, reduced_motion, &mut act,
                                    );
                                });
                            }
                        });
                    });

                let panel_rect = frame_resp.response.rect;
                // Subtle optical top specular bevel across the outer settings window
                let sheen_c = if is_frost {
                    Color32::from_rgba_unmultiplied(204, 218, 236, 78)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 48)
                };
                ui.painter().line_segment(
                    [
                        Pos2::new(panel_rect.left() + 26.0, panel_rect.top() + 0.9),
                        Pos2::new(panel_rect.right() - 26.0, panel_rect.top() + 0.9),
                    ],
                    Stroke::new(1.0_f32, sheen_c),
                );
                let has_shader = self
                    .glass_renderer
                    .lock()
                    .map(|g| g.is_some())
                    .unwrap_or(false);
                if has_shader {
                    let cb = self.build_glass_pill_callback(
                        panel_rect,
                        22.0,
                        eased * self.opacity,
                        local_ptr,
                    );
                    ui.painter().set(bg_idx, egui::Shape::Callback(cb));
                } else {
                    ui.painter().set(
                        bg_idx,
                        egui::Shape::rect_filled(
                            panel_rect,
                            CornerRadius::same(22),
                            Color32::from_rgba_unmultiplied(11, 15, 25, (232.0 * eased) as u8),
                        ),
                    );
                }
            });

        if let Some(theme) = act.new_theme {
            self.apply_glass_theme(theme, ctx);
        }
        if let Some(edge) = act.switch_edge {
            self.switch_dock_edge(ctx, edge, None);
        }
        if !self.dock_menu_closing && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.recording_hotkey {
                self.recording_hotkey = false;
            } else if recording_pad {
                self.gamepad.recording_combo.store(false, Ordering::Relaxed);
                self.gamepad.preview_combo.store(0, Ordering::Relaxed);
            } else if !self.settings_search.is_empty() {
                self.settings_search.clear();
            } else {
                act.keep_open = false;
            }
        }
        if !just_opened
            && !self.dock_menu_closing
            && !act.clicked_inside
            && ctx.input(|i| i.pointer.primary_clicked() || i.pointer.secondary_clicked())
        {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !area_resp.response.rect.expand(4.0).contains(p) {
                    act.keep_open = false;
                }
            }
        }
        if !act.keep_open {
            if act.instant_close {
                self.dock_menu_pos = None;
                self.dock_menu_just_opened = false;
                self.dock_menu_glass_mode = false;
                self.dock_menu_sgdb_mode = false;
                self.dock_menu_closing = false;
                self.dock_menu_anim = 0.0;
                self.recording_hotkey = false;
                self.gamepad.recording_combo.store(false, Ordering::Relaxed);
                self.gamepad.preview_combo.store(0, Ordering::Relaxed);
            } else if !self.dock_menu_closing {
                self.dock_menu_closing = true;
                ctx.request_repaint();
            }
        }
    }

    fn draw_settings_top_bar(
        &mut self,
        ui: &mut egui::Ui,
        _ctx: &Context,
        lang: Language,
        style: &GlassMenuStyle,
        accent_col: Color32,
        act: &mut PanelActions,
    ) {
        let is_rtl = lang.is_rtl();
        let draw_brand = |ui: &mut egui::Ui| {
            let (mr, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            let mc = mr.center();
            // Soft outer halo behind the prism diamond
            ui.painter().circle_filled(
                mc,
                10.5,
                Color32::from_rgba_unmultiplied(accent_col.r(), accent_col.g(), accent_col.b(), 36),
            );
            let pts = vec![
                Pos2::new(mc.x, mc.y - 7.5),
                Pos2::new(mc.x + 7.5, mc.y),
                Pos2::new(mc.x, mc.y + 7.5),
                Pos2::new(mc.x - 7.5, mc.y),
            ];
            ui.painter().add(egui::Shape::convex_polygon(
                pts,
                accent_col.gamma_multiply(0.95),
                Stroke::new(
                    0.9_f32,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 195),
                ),
            ));
            // Subtle upper-left diamond facet highlight
            let facet = vec![
                Pos2::new(mc.x, mc.y - 6.0),
                Pos2::new(mc.x + 1.8, mc.y - 0.8),
                Pos2::new(mc.x - 5.2, mc.y - 0.4),
            ];
            ui.painter().add(egui::Shape::convex_polygon(
                facet,
                Color32::from_rgba_unmultiplied(255, 255, 255, 115),
                Stroke::NONE,
            ));
            ui.label(
                egui::RichText::new("PrismDeck")
                    .strong()
                    .size(15.0)
                    .color(style.text),
            );
            let badge_fill = if style.is_light {
                Color32::from_rgba_unmultiplied(15, 23, 42, 12)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 14)
            };
            let badge_stroke = if style.is_light {
                Color32::from_rgba_unmultiplied(15, 23, 42, 28)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 26)
            };
            Frame::new()
                .fill(badge_fill)
                .stroke(Stroke::new(0.8_f32, badge_stroke))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(7, 2))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .monospace()
                            .size(9.3)
                            .color(style.muted),
                    );
                });
        };

        if is_rtl {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                draw_brand(ui);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if draw_close_icon_btn(ui, style.text, style.is_light) {
                        act.clicked_inside = true;
                        act.keep_open = false;
                    }
                });
            });
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                draw_brand(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if draw_close_icon_btn(ui, style.text, style.is_light) {
                        act.clicked_inside = true;
                        act.keep_open = false;
                    }
                });
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_settings_sidebar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        act: &mut PanelActions,
    ) {
        let (te, cleared) = glass_search_input(
            ui,
            &mut self.settings_search,
            &tr(lang, "Search settings...", "بحث في الإعدادات..."),
            ui.available_width(),
            accent_col,
            style.text,
            style.muted,
            is_rtl,
        );
        if te.clicked() || te.changed() || cleared {
            act.clicked_inside = true;
        }
        ui.add_space(10.0);

        let tabs = [
            (SettingsTab::Appearance, "Appearance", "المظهر"),
            (SettingsTab::Display, "Display", "الشاشة"),
            (SettingsTab::Controls, "Controls", "التحكم"),
            (SettingsTab::Library, "Library", "المكتبة"),
            (SettingsTab::Discord, "Discord", "Discord"),
            (SettingsTab::About, "About & Stats", "حول والإحصائيات"),
        ];

        ui.spacing_mut().item_spacing.y = 3.0;
        let has_update = matches!(
            self.update_status,
            crate::updater::UpdateStatus::UpdateAvailable(_)
        );
        for (tab, en, ar) in tabs {
            let active = self.settings_search.trim().is_empty() && self.settings_tab == tab;
            let show_dot = tab == SettingsTab::About && has_update;
            if sidebar_tab_btn(
                ui,
                tab,
                &tr(lang, en, ar),
                active,
                show_dot,
                accent_col,
                style.text,
                style.muted,
                style.is_light,
                is_rtl,
            ) {
                self.settings_tab = tab;
                self.settings_search.clear();
                act.clicked_inside = true;
                ctx.request_repaint();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_settings_content(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        max_body_h: f32,
        recording_pad: bool,
        reduced_motion: bool,
        act: &mut PanelActions,
    ) {
        let is_searching = !self.settings_search.trim().is_empty();
        // Smooth subtle fade when switching between tabs (respects Reduced Motion).
        let active_key = if is_searching { 99u8 } else { self.settings_tab as u8 };
        let last_id = egui::Id::new("settings_last_tab_key");
        let fade_id = egui::Id::new("settings_tab_fade_t");
        let prev_key = ctx.data(|d| d.get_temp::<u8>(last_id)).unwrap_or(active_key);
        let tab_alpha = if reduced_motion {
            1.0
        } else {
            let now = ctx.input(|i| i.time);
            let t0 = if prev_key != active_key {
                ctx.data_mut(|d| {
                    d.insert_temp(last_id, active_key);
                    d.insert_temp(fade_id, now);
                });
                now
            } else {
                ctx.data(|d| d.get_temp::<f64>(fade_id)).unwrap_or(now - 1.0)
            };
            let p = ((now - t0) as f32 / 0.16).clamp(0.0, 1.0);
            if p < 1.0 {
                ctx.request_repaint();
            }
            0.35 + 0.65 * ease_out_cubic(p)
        };

        let scroll_salt = (
            "settings_body_scroll",
            self.settings_tab as u8,
            is_searching,
        );
        egui::ScrollArea::vertical()
            .id_salt(scroll_salt)
            .max_width(ui.available_width())
            .max_height(max_body_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.multiply_opacity(tab_alpha);
                let inner_w = ui.available_width();
                ui.set_width(inner_w);
                ui.set_max_width(inner_w);
                let q = self.settings_search.trim().to_ascii_lowercase();
                if !q.is_empty() {
                    ui.add_space(2.0);
                    self.draw_settings_search_results(
                        ui, ctx, &q, lang, is_rtl, style, accent_col, recording_pad, act,
                    );
                    ui.add_space(14.0);
                    return;
                }
                let page_title = match self.settings_tab {
                    SettingsTab::Appearance => tr(lang, "Appearance", "المظهر"),
                    SettingsTab::Display => tr(lang, "Display", "الشاشة"),
                    SettingsTab::Controls => tr(lang, "Controls", "التحكم"),
                    SettingsTab::Library => tr(lang, "Library", "المكتبة"),
                    SettingsTab::Discord => tr(lang, "Discord", "Discord"),
                    SettingsTab::About => tr(lang, "About & Stats", "حول والإحصائيات"),
                };
                draw_page_header(ui, style, &page_title, accent_col, is_rtl);
                match self.settings_tab {
                    SettingsTab::Appearance => {
                        self.draw_tab_appearance(ui, ctx, lang, is_rtl, style, accent_col, act);
                    }
                    SettingsTab::Display => {
                        self.draw_tab_display(ui, ctx, lang, is_rtl, style, accent_col, act);
                    }
                    SettingsTab::Controls => {
                        self.draw_tab_controls(
                            ui, ctx, lang, is_rtl, style, accent_col, recording_pad, act,
                        );
                    }
                    SettingsTab::Library => {
                        self.draw_tab_library(ui, ctx, lang, is_rtl, style, accent_col, act);
                    }
                    SettingsTab::Discord => {
                        self.draw_tab_discord(ui, ctx, lang, is_rtl, style, act);
                    }
                    SettingsTab::About => {
                        self.draw_tab_about(ui, ctx, lang, is_rtl, style, act);
                    }
                }
                ui.add_space(16.0);
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_appearance(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        act: &mut PanelActions,
    ) {
        // ── SECTION 1: THEMES ────────────────────────────────────────────────
        section_header(ui, style, &tr(lang, "THEMES", "السمات"), is_rtl, true);

        glass_card(
            ui,
            style,
            &tr(lang, "Curated Themes", "السمات المصمّمة"),
            is_rtl,
            |ui| {
                let gap = 8.0;
                let half_w = ((ui.available_width() - gap) * 0.5).max(74.0);
                let themes = crate::theme_pack::builtin_themes();
                let count = themes.len().max(1);
                let tile_w = ((ui.available_width() - gap * (count.saturating_sub(1) as f32)) / count as f32).max(58.0);
                let tile_h = 84.0;

                // Mini desktop-and-dock visual preview cards tailored to each theme palette
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for theme in &themes {
                        let is_active = self.config.glass_theme == theme.glass_theme
                            && self.config.appearance.glass_tint_hex.eq_ignore_ascii_case(&theme.appearance.glass_tint_hex)
                            && self.config.appearance.accent_hex.eq_ignore_ascii_case(&theme.appearance.accent_hex);
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click());
                        let hov = resp.hovered();
                        let trgb = crate::storage::parse_hex_rgb(&theme.appearance.glass_tint_hex).unwrap_or([14, 20, 32]);
                        let argb = crate::storage::parse_hex_rgb(&theme.appearance.accent_hex).unwrap_or([56, 189, 248]);
                        let rrgb = crate::storage::parse_hex_rgb(&theme.appearance.rim_glow_hex).unwrap_or(argb);
                        let acc_c = Color32::from_rgb(argb[0], argb[1], argb[2]);
                        let rim_c = Color32::from_rgb(rrgb[0], rrgb[1], rrgb[2]);
                        let is_theme_light = theme.glass_theme == GlassTheme::Frost;
                        let bg_fill = if is_active {
                            Color32::from_rgba_unmultiplied(argb[0], argb[1], argb[2], if style.is_light { 30 } else { 28 })
                        } else if hov {
                            if style.is_light {
                                Color32::from_rgba_unmultiplied(15, 23, 42, 12)
                            } else {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 14)
                            }
                        } else if style.is_light {
                            Color32::from_rgba_unmultiplied(172, 186, 206, 152)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 6)
                        };
                        let border = if is_active {
                            acc_c
                        } else if hov {
                            if style.is_light {
                                Color32::from_rgba_unmultiplied(15, 23, 42, 62)
                            } else {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 74)
                            }
                        } else if style.is_light {
                            Color32::from_rgba_unmultiplied(15, 23, 42, 24)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 24)
                        };
                        if is_active {
                            ui.painter().rect_filled(
                                rect.expand(1.5),
                                CornerRadius::same(13),
                                Color32::from_rgba_unmultiplied(argb[0], argb[1], argb[2], 32),
                            );
                        }
                        ui.painter().rect_filled(rect, CornerRadius::same(12), bg_fill);
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(12),
                            Stroke::new(if is_active { 1.5_f32 } else { 0.8_f32 }, border),
                            StrokeKind::Inside,
                        );

                        // Mini desktop wallpaper viewport inside each card
                        let prev_r = Rect::from_min_max(
                            Pos2::new(rect.left() + 6.0, rect.top() + 6.0),
                            Pos2::new(rect.right() - 6.0, rect.top() + 58.0),
                        );
                        ui.painter().rect_filled(
                            prev_r,
                            CornerRadius::same(8),
                            Color32::from_rgb(trgb[0], trgb[1], trgb[2]),
                        );
                        // Multi-layer soft radial atmospheric wallpaper glow clipped strictly inside prev_r
                        let glow_painter = ui.painter().with_clip_rect(prev_r);
                        let top_glow = Pos2::new(prev_r.center().x - prev_r.width() * 0.24, prev_r.top() + 14.0);
                        let bot_glow = Pos2::new(prev_r.center().x + prev_r.width() * 0.28, prev_r.bottom() - 10.0);
                        for (scale, a_mul) in [(1.15_f32, 0.20_f32), (0.85, 0.26), (0.60, 0.34), (0.38, 0.42)] {
                            let ga = ((if is_theme_light { 24.0 } else { 28.0 }) * a_mul).round() as u8;
                            glow_painter.circle_filled(
                                top_glow,
                                prev_r.width() * 0.48 * scale,
                                Color32::from_rgba_unmultiplied(argb[0], argb[1], argb[2], ga),
                            );
                            glow_painter.circle_filled(
                                bot_glow,
                                prev_r.width() * 0.40 * scale,
                                Color32::from_rgba_unmultiplied(rrgb[0], rrgb[1], rrgb[2], (ga as f32 * 0.85) as u8),
                            );
                        }
                        // Re-clip inner sheen nicely with border inset
                        let mini_notch = Rect::from_center_size(
                            Pos2::new(prev_r.center().x, prev_r.top() + 7.5),
                            Vec2::new((prev_r.width() * 0.36).max(16.0), 5.0),
                        );
                        ui.painter().rect_filled(
                            mini_notch,
                            CornerRadius::same(3),
                            if is_theme_light {
                                Color32::from_rgba_unmultiplied(15, 23, 42, 185)
                            } else {
                                Color32::from_rgba_unmultiplied(6, 9, 16, 220)
                            },
                        );
                        ui.painter().circle_filled(
                            Pos2::new(mini_notch.left() + 4.0, mini_notch.center().y),
                            1.3,
                            acc_c,
                        );
                        // Subtle frosted glass mini-dock pill with 4 tiny colored app icons
                        let dock_w = (prev_r.width() * 0.80).max(28.0);
                        let dock_r = Rect::from_center_size(
                            Pos2::new(prev_r.center().x, prev_r.bottom() - 10.5),
                            Vec2::new(dock_w, 12.0),
                        );
                        let dock_fill = if is_theme_light {
                            Color32::from_rgba_unmultiplied(212, 224, 238, 196)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 36)
                        };
                        let dock_stroke = if is_theme_light {
                            Color32::from_rgba_unmultiplied(15, 23, 42, 34)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 110)
                        };
                        ui.painter().rect_filled(dock_r, CornerRadius::same(6), dock_fill);
                        ui.painter().rect_stroke(
                            dock_r,
                            CornerRadius::same(6),
                            Stroke::new(0.7_f32, dock_stroke),
                            StrokeKind::Inside,
                        );
                        ui.painter().line_segment(
                            [
                                Pos2::new(dock_r.left() + 5.0, dock_r.top() + 0.7),
                                Pos2::new(dock_r.right() - 5.0, dock_r.top() + 0.7),
                            ],
                            Stroke::new(0.6_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 175)),
                        );
                        let icon_cols = [
                            acc_c,
                            rim_c,
                            Color32::from_rgb(129, 140, 248),
                            Color32::from_rgb(52, 211, 153),
                        ];
                        let icon_sz = 6.2_f32;
                        let icon_gap = 2.6_f32;
                        let row_w = icon_sz * 4.0 + icon_gap * 3.0;
                        let start_x = dock_r.center().x - row_w * 0.5 + icon_sz * 0.5;
                        for (idx, ic) in icon_cols.iter().enumerate() {
                            let ir = Rect::from_center_size(
                                Pos2::new(start_x + idx as f32 * (icon_sz + icon_gap), dock_r.center().y),
                                Vec2::splat(icon_sz),
                            );
                            ui.painter().rect_filled(ir, CornerRadius::same(2), *ic);
                        }
                        // Crisp viewport frame border
                        ui.painter().rect_stroke(
                            prev_r,
                            CornerRadius::same(8),
                            Stroke::new(
                                0.8_f32,
                                if is_theme_light {
                                    Color32::from_rgba_unmultiplied(15, 23, 42, 34)
                                } else {
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 42)
                                },
                            ),
                            StrokeKind::Inside,
                        );

                        // Properly weighted theme name below thumbnail
                        ui.painter().text(
                            Pos2::new(rect.center().x, rect.bottom() - 13.0),
                            egui::Align2::CENTER_CENTER,
                            &theme.name,
                            egui::FontId::proportional(if is_active { 10.6 } else { 10.2 }),
                            if is_active { style.text } else { style.muted },
                        );

                        if resp.clicked() {
                            self.apply_theme_file(theme, ctx);
                            act.clicked_inside = true;
                        }
                    }
                });
                ui.add_space(8.0);

                glass_divider(ui);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    if secondary_chip(
                        ui,
                        &tr(lang, "Import Theme...", "استيراد سمة..."),
                        half_w,
                        style.is_light,
                    ) {
                        self.import_theme_from_dialog(ctx);
                        act.clicked_inside = true;
                    }
                    if secondary_chip(
                        ui,
                        &tr(lang, "Export Theme...", "تصدير سمة..."),
                        half_w,
                        style.is_light,
                    ) {
                        self.export_theme_to_dialog(ctx);
                        act.clicked_inside = true;
                    }
                });
                ui.add_space(3.0);
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(tr(
                        lang,
                        "Drop a .prismtheme.json file onto the dock to apply.",
                        "أفلت أي ملف .prismtheme.json على الشريط لتطبيقه.",
                    ))
                    .size(9.0)
                    .color(style.muted),
                );
            },
        );

        ui.add_space(6.0);
        glass_card(
            ui,
            style,
            &tr(lang, "Icon Hover Effect", "تأثير تمرير المؤشر"),
            is_rtl,
            |ui| {
                let gap = 5.0;
                let opts = crate::storage::IconHoverEffect::ALL;
                let w = ((ui.available_width() - gap * (opts.len() as f32 - 1.0)) / opts.len() as f32).max(46.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for eff in opts {
                        let active = self.config.icon_hover_effect == eff;
                        if side_chip(ui, eff.label(), active, w) {
                            self.config.icon_hover_effect = eff;
                            let _ = save_config(&self.config);
                            act.clicked_inside = true;
                            ctx.request_repaint();
                        }
                    }
                });
            },
        );

        ui.add_space(6.0);
        glass_card(
            ui,
            style,
            &tr(lang, "Looks & Extras", "المظاهر والإضافات"),
            is_rtl,
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(tr(lang, "Pixel Companion (Luma)", "رفيق البكسل (لوما)"))
                            .size(11.4)
                            .color(style.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(accent_col.r(), accent_col.g(), accent_col.b(), 36))
                            .stroke(Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(accent_col.r(), accent_col.g(), accent_col.b(), 120)))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(tr(lang, "COMING SOON", "قريباً"))
                                        .size(8.8)
                                        .strong()
                                        .color(accent_col),
                                );
                            });
                    });
                });
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(tr(
                        lang,
                        "Luma — PrismDeck's glowing desk companion — is coming soon.",
                        "لوما — رفيق سطح المكتب المضيء — قادمة قريباً.",
                    ))
                    .size(9.0)
                    .color(style.muted.gamma_multiply(0.75)),
                );
            },
        );

        // ── SECTION 2: GLASS & COLOR ─────────────────────────────────────────
        section_header(ui, style, &tr(lang, "GLASS & COLOR", "الزجاج واللون"), is_rtl, false);

        self.draw_glass_style_card(ui, ctx, lang, is_rtl, style, accent_col, act);

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "Saved Presets", "الإعدادات المحفوظة"), is_rtl, |ui| {
            let input_w = (ui.available_width() - 62.0).max(90.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (te, _) = glass_text_input(
                    ui,
                    &mut self.new_preset_buf,
                    &tr(lang, "Preset name...", "اسم النمط..."),
                    input_w,
                    style.text,
                    style.muted,
                    false,
                    false,
                );
                if te.clicked() || te.changed() {
                    act.clicked_inside = true;
                }
                if side_chip(ui, &tr(lang, "Save", "حفظ"), true, 54.0) {
                    let name = self.new_preset_buf.trim().to_string();
                    if !name.is_empty() {
                        self.config
                            .glass_presets
                            .retain(|p| !p.name.eq_ignore_ascii_case(&name));
                        self.config.glass_presets.push(GlassPreset {
                            name,
                            theme: self.config.glass_theme,
                            custom_hue: self.config.glass_custom_hue,
                            tint: self.config.glass_tint,
                            frost: self.config.glass_frost,
                        });
                        self.new_preset_buf.clear();
                        let _ = save_config(&self.config);
                    }
                    act.clicked_inside = true;
                }
            });
            if !self.config.glass_presets.is_empty() {
                ui.add_space(5.0);
                let mut apply_idx: Option<usize> = None;
                let mut del_idx: Option<usize> = None;
                for (i, p) in self.config.glass_presets.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let bw = (ui.available_width() - 28.0).max(80.0);
                        if side_chip(ui, &p.name, false, bw) {
                            apply_idx = Some(i);
                            act.clicked_inside = true;
                        }
                        if secondary_chip(ui, "×", 22.0, style.is_light) {
                            del_idx = Some(i);
                            act.clicked_inside = true;
                        }
                    });
                }
                if let Some(i) = apply_idx {
                    if let Some(p) = self.config.glass_presets.get(i).cloned() {
                        self.config.glass_theme = p.theme;
                        self.config.glass_custom_hue = p.custom_hue;
                        self.config.glass_tint = p.tint;
                        self.config.glass_frost = p.frost;
                        let _ = save_config(&self.config);
                        ctx.request_repaint();
                    }
                } else if let Some(i) = del_idx {
                    if i < self.config.glass_presets.len() {
                        self.config.glass_presets.remove(i);
                        let _ = save_config(&self.config);
                    }
                }
            }
        });

        // ── SECTION 3: MOTION & AUDIO ────────────────────────────────────────
        section_header(ui, style, &tr(lang, "MOTION & AUDIO", "الحركة والصوت"), is_rtl, false);

        glass_card(
            ui,
            style,
            &tr(lang, "Scroll & Switch Animation", "حركة التمرير والتبديل"),
            is_rtl,
            |ui| {
                let gap = 6.0;
                let chip_w = ((ui.available_width() - gap) * 0.5).max(74.0);
                for pair in ScrollAnimStyle::ALL.chunks(2) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        let w = if pair.len() == 1 {
                            ui.available_width()
                        } else {
                            chip_w
                        };
                        for &st in pair {
                            if side_chip(
                                ui,
                                &st.label(lang),
                                self.config.appearance.scroll_anim == st,
                                w,
                            ) {
                                self.config.appearance.scroll_anim = st;
                                self.anim_preview_start = Some(Instant::now());
                                let _ = save_config(&self.config);
                                act.clicked_inside = true;
                                ctx.request_repaint();
                            }
                        }
                    });
                    ui.add_space(4.0);
                }
            },
        );

        // ── SECTION 4: LAYOUT & FINE-TUNING ──────────────────────────────────
        section_header(
            ui,
            style,
            &tr(lang, "LAYOUT & FINE-TUNING", "الأبعاد والتفاصيل"),
            is_rtl,
            false,
        );

        glass_card(ui, style, &tr(lang, "Dock Geometry & Hover", "أبعاد الشريط والتكبير"), is_rtl, |ui| {
            let mut changed = false;
            let sz_txt = format!("{:.0} px", self.config.appearance.icon_size);
            if glass_slider(
                ui,
                &mut self.config.appearance.icon_size,
                32.0..=62.0,
                &tr(lang, "Icon Size", "حجم الأيقونة"),
                &sz_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            let gap_txt = format!("{:.0} px", self.config.appearance.icon_gap);
            if glass_slider(
                ui,
                &mut self.config.appearance.icon_gap,
                4.0..=26.0,
                &tr(lang, "Icon Gap", "المسافة بين الأيقونات"),
                &gap_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            let pad_txt = format!("{:.0} px", self.config.appearance.dock_padding);
            if glass_slider(
                ui,
                &mut self.config.appearance.dock_padding,
                8.0..=32.0,
                &tr(lang, "Dock Padding", "الحشو الداخلي"),
                &pad_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            let rad_txt = format!("{:.0} px", self.config.appearance.dock_corner_radius);
            if glass_slider(
                ui,
                &mut self.config.appearance.dock_corner_radius,
                10.0..=38.0,
                &tr(lang, "Corner Radius", "استدارة الزوايا"),
                &rad_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            let off_txt = format!("{:.0} px", self.config.appearance.dock_edge_offset);
            if glass_slider(
                ui,
                &mut self.config.appearance.dock_edge_offset,
                4.0..=48.0,
                &tr(lang, "Edge Offset", "البُعد عن الحافة"),
                &off_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            let hs_txt = format!("{:.2}x", self.config.appearance.hover_scale);
            if glass_slider(
                ui,
                &mut self.config.appearance.hover_scale,
                1.0..=1.55,
                &tr(lang, "Hover Scale", "تكبير التمرير"),
                &hs_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            let sm_txt = format!("{:.2}", self.config.appearance.hover_smoothness);
            if glass_slider(
                ui,
                &mut self.config.appearance.hover_smoothness,
                0.4..=2.0,
                &tr(lang, "Smoothness", "السلاسة"),
                &sm_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            if changed {
                self.config.appearance.clamp_safe();
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }
        });

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "Surface & Typography", "السطح والنصوص"), is_rtl, |ui| {
            let mut changed = false;
            let op_txt = format!("{:.0}%", self.config.appearance.glass_opacity * 100.0);
            if glass_slider(
                ui,
                &mut self.config.appearance.glass_opacity,
                0.35..=1.0,
                &tr(lang, "Opacity", "الشفافية"),
                &op_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            let rim_glow_txt = format!("{:.2}", self.config.appearance.rim_glow_intensity);
            if glass_slider(
                ui,
                &mut self.config.appearance.rim_glow_intensity,
                0.0..=2.0,
                &tr(lang, "Rim Glow", "توهّج الحافة"),
                &rim_glow_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            let rim_bw_txt = format!("{:.1} px", self.config.appearance.rim_border_thickness);
            if glass_slider(
                ui,
                &mut self.config.appearance.rim_border_thickness,
                0.0..=3.0,
                &tr(lang, "Border Width", "سُمك الإطار"),
                &rim_bw_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            let shadow_txt = format!("{:.2}", self.config.appearance.shadow_strength);
            if glass_slider(
                ui,
                &mut self.config.appearance.shadow_strength,
                0.0..=2.0,
                &tr(lang, "Shadow", "الظل"),
                &shadow_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            let ls_txt = format!("{:.0}%", self.config.appearance.label_scale * 100.0);
            if glass_slider(
                ui,
                &mut self.config.appearance.label_scale,
                0.75..=1.4,
                &tr(lang, "Label Scale", "حجم النص"),
                &ls_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }
            let so_txt = format!("{:.0}%", self.config.appearance.separator_opacity * 100.0);
            if glass_slider(
                ui,
                &mut self.config.appearance.separator_opacity,
                0.1..=1.0,
                &tr(lang, "Separator Opacity", "وضوح الفاصل"),
                &so_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                changed = true;
            }

            ui.add_space(4.0);
            let half_w = ((ui.available_width() - 6.0) * 0.5).max(80.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (te1, c1) = glass_hex_input(
                    ui,
                    &mut self.config.appearance.glass_tint_hex,
                    &tr(lang, "Tint #RRGGBB", "لون #RRGGBB"),
                    half_w,
                    style.text,
                    style.muted,
                    accent_col,
                );
                if te1.changed() || c1 {
                    changed = true;
                } else if te1.clicked() {
                    act.clicked_inside = true;
                }
                let (te2, c2) = glass_hex_input(
                    ui,
                    &mut self.config.appearance.rim_glow_hex,
                    &tr(lang, "Rim #RRGGBB", "حافة #RRGGBB"),
                    half_w,
                    style.text,
                    style.muted,
                    Color32::WHITE,
                );
                if te2.changed() || c2 {
                    changed = true;
                } else if te2.clicked() {
                    act.clicked_inside = true;
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (te3, c3) = glass_hex_input(
                    ui,
                    &mut self.config.appearance.accent_hex,
                    &tr(lang, "Accent #RRGGBB", "تمييز #RRGGBB"),
                    half_w,
                    style.text,
                    style.muted,
                    accent_col,
                );
                if te3.changed() || c3 {
                    changed = true;
                } else if te3.clicked() {
                    act.clicked_inside = true;
                }
                let (te4, c4) = glass_hex_input(
                    ui,
                    &mut self.config.appearance.label_color_hex,
                    &tr(lang, "Label #RRGGBB", "نص #RRGGBB"),
                    half_w,
                    style.text,
                    style.muted,
                    Color32::from_rgb(245, 247, 250),
                );
                if te4.changed() || c4 {
                    changed = true;
                } else if te4.clicked() {
                    act.clicked_inside = true;
                }
            });

            ui.add_space(4.0);
            let mut show_tips = self.config.appearance.show_tooltips;
            if pill_toggle(
                ui,
                &mut show_tips,
                &tr(lang, "Show Hover Labels & Tooltips", "إظهار أسماء الأيقونات عند التمرير"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.appearance.show_tooltips = show_tips;
                changed = true;
            }
            if changed {
                self.config.appearance.clamp_safe();
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }

            glass_divider(ui);
            if secondary_chip(
                ui,
                &tr(lang, "Reset Appearance to Defaults", "استعادة المظهر الافتراضي"),
                ui.available_width(),
                style.is_light,
            ) {
                self.config.reset_appearance_defaults();
                let _ = save_config(&self.config);
                self.toast = Some((
                    tr(lang, "Appearance reset to defaults", "تمت استعادة المظهر الافتراضي"),
                    Instant::now(),
                ));
                act.clicked_inside = true;
                ctx.request_repaint();
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_display(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        act: &mut PanelActions,
    ) {
        // ── SECTION 1: POSITION & VISIBILITY ─────────────────────────────────
        section_header(
            ui,
            style,
            &tr(lang, "POSITION & VISIBILITY", "الموضع والظهور"),
            is_rtl,
            true,
        );

        glass_card(
            ui,
            style,
            &tr(lang, "Notch Studio", "استوديو النوتش"),
            is_rtl,
            |ui| {
                let mut notch_on = self.config.notch_enabled;
                if pill_toggle(
                    ui,
                    &mut notch_on,
                    &tr(lang, "Enable Top Notch (Independent)", "تفعيل النوتش العلوي (مستقل)"),
                    accent_col,
                    style.text,
                    is_rtl,
                ) {
                    self.config.notch_enabled = notch_on;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }

                if self.config.notch_enabled {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(tr(
                            lang,
                            "Customize shape, themes & custom color from ⋯ inside the Notch. 12h clock, synced lyrics & game auto-hide run automatically.",
                            "خصّص الشكل والألوان واللون المخصص من زر ⋯ داخل النوتش. الساعة 12، الكلمات المتزامنة والإخفاء في الألعاب تعمل تلقائياً.",
                        ))
                        .size(10.8)
                        .color(style.muted),
                    );
                }

                let mut red_m = self.config.reduced_motion;
                if pill_toggle(
                    ui,
                    &mut red_m,
                    &tr(lang, "Reduced Motion (instant states)", "تقليل الحركة (فوري)"),
                    accent_col,
                    style.text,
                    is_rtl,
                ) {
                    self.config.reduced_motion = red_m;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }

                let rep = self.telemetry.report();
                let txt = format!(
                    "{}Hz (2x {:.1}ms) · Notch p95 {:.1}ms (>{} drops) · Dock p95 {:.1}ms",
                    rep.refresh_hz,
                    rep.budget_2x_ms,
                    rep.notch.p95_ms,
                    rep.notch.over_budget_2x,
                    rep.dock.p95_ms,
                );
                ui.add_space(2.0);
                align_label(ui, false, egui::RichText::new(txt).size(9.5).color(style.muted));
            },
        );
        ui.add_space(6.0);

        glass_card(ui, style, &tr(lang, "Dock Position", "موضع الشريط"), is_rtl, |ui| {
            let gap = 6.0;
            let card_w = ((ui.available_width() - gap * 2.0) / 3.0).max(58.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if dock_edge_card(
                    ui,
                    &tr(lang, "Left", "يسار"),
                    DockEdge::Left,
                    self.dock_edge == DockEdge::Left,
                    accent_col,
                    card_w,
                    style.is_light,
                ) {
                    act.switch_edge = Some(DockEdge::Left);
                    act.clicked_inside = true;
                }
                if dock_edge_card(
                    ui,
                    &tr(lang, "Bottom", "أسفل"),
                    DockEdge::Bottom,
                    self.dock_edge == DockEdge::Bottom,
                    accent_col,
                    card_w,
                    style.is_light,
                ) {
                    act.switch_edge = Some(DockEdge::Bottom);
                    act.clicked_inside = true;
                }
                if dock_edge_card(
                    ui,
                    &tr(lang, "Right", "يمين"),
                    DockEdge::Right,
                    self.dock_edge == DockEdge::Right,
                    accent_col,
                    card_w,
                    style.is_light,
                ) {
                    act.switch_edge = Some(DockEdge::Right);
                    act.clicked_inside = true;
                }
            });
            ui.add_space(5.0);
            if secondary_chip(
                ui,
                &tr(lang, "Center Dock", "توسيط الشريط"),
                ui.available_width(),
                style.is_light,
            ) {
                self.center_dock(ctx);
                act.clicked_inside = true;
            }
        });

        ui.add_space(6.0);
        self.draw_auto_hide_card(ui, ctx, lang, is_rtl, style, accent_col, act);

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "Window & Startup", "النافذة والتشغيل"), is_rtl, |ui| {
            let mut stream_val = self.config.show_in_streams;
            if pill_toggle(
                ui,
                &mut stream_val,
                &tr(lang, "Appear in Live Streams", "الظهور في البث المباشر"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.show_in_streams = stream_val;
                if let Ok(mut s) = self.shared.lock() {
                    s.show_in_streams = stream_val;
                }
                let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
                apply_stream_visibility(hwnd, stream_val);
                self.capture_backdrop_now();
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }

            let mut auto_val = self.autostart_cached;
            if pill_toggle(
                ui,
                &mut auto_val,
                &tr(lang, "Start with Windows", "التشغيل مع Windows"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                if set_autostart_enabled(auto_val).is_ok() {
                    self.autostart_cached = auto_val;
                }
                act.clicked_inside = true;
            }

            let mut smart_mon = self.config.smart_monitor_summon;
            if pill_toggle(
                ui,
                &mut smart_mon,
                &tr(
                    lang,
                    "Smart Multi-Monitor Summon",
                    "استدعاء ذكي على شاشة المؤشر",
                ),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.smart_monitor_summon = smart_mon;
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        });

        // ── SECTION 2: PERFORMANCE & TILES ───────────────────────────────────
        section_header(
            ui,
            style,
            &tr(lang, "PERFORMANCE & TILES", "الأداء والبلاطات"),
            is_rtl,
            false,
        );

        glass_card(ui, style, &tr(lang, "Game Mode", "وضع اللعب"), is_rtl, |ui| {
            let mut gm = self.config.auto_game_mode;
            if pill_toggle(
                ui,
                &mut gm,
                &tr(
                    lang,
                    "Auto Game Mode (Eco Glass)",
                    "وضع اللعب التلقائي (زجاج اقتصادي)",
                ),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.auto_game_mode = gm;
                if !gm {
                    self.game_mode_active = false;
                }
                if let Ok(mut s) = self.shared.lock() {
                    s.auto_game_mode = gm;
                    if !gm {
                        s.game_mode_active = false;
                        s.backdrop_dirty = true;
                    }
                }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }
            if self.config.auto_game_mode {
                let mut sup = self.config.suppress_edge_in_fullscreen;
                if pill_toggle(
                    ui,
                    &mut sup,
                    &tr(
                        lang,
                        "Block Edge Reveal in Fullscreen Games",
                        "منع الإظهار من الحافة أثناء الألعاب بملء الشاشة",
                    ),
                    accent_col,
                    style.text,
                    is_rtl,
                ) {
                    self.config.suppress_edge_in_fullscreen = sup;
                    if let Ok(mut s) = self.shared.lock() {
                        s.suppress_edge_in_fullscreen = sup;
                    }
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
                let status_txt = if self.game_mode_active {
                    tr(
                        lang,
                        "Active — Eco Glass protecting FPS (Alt+G / controller still summon).",
                        "نشط — الزجاج الاقتصادي يحمي الإطارات (Alt+G / اليد تعمل كالمعتاد).",
                    )
                } else {
                    tr(
                        lang,
                        "Standby — switches to Eco Glass when a game or heavy GPU app (>70%) runs.",
                        "استعداد — يتحول للزجاج الاقتصادي عند تشغيل لعبة أو ضغط رسوميات (>70%).",
                    )
                };
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(status_txt)
                        .size(9.1)
                        .color(if self.game_mode_active {
                            accent_col
                        } else {
                            style.muted
                        }),
                );
            }
        });

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "Glass Tiles", "بلاطات الزجاج الحية"), is_rtl, |ui| {
            let mut tiles_changed = false;
            let mut show_clock = self.config.tiles.show_clock;
            if pill_toggle(
                ui,
                &mut show_clock,
                &tr(lang, "Clock & Date", "الساعة والتاريخ"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.tiles.show_clock = show_clock;
                tiles_changed = true;
            }
            let mut show_cpu = self.config.tiles.show_cpu;
            if pill_toggle(
                ui,
                &mut show_cpu,
                &tr(lang, "CPU Usage %", "استخدام المعالج %"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.tiles.show_cpu = show_cpu;
                tiles_changed = true;
            }
            let mut show_ram = self.config.tiles.show_ram;
            if pill_toggle(
                ui,
                &mut show_ram,
                &tr(lang, "RAM Usage %", "استخدام الذاكرة %"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.tiles.show_ram = show_ram;
                tiles_changed = true;
            }
            let mut show_gpu = self.config.tiles.show_gpu;
            if pill_toggle(
                ui,
                &mut show_gpu,
                &tr(lang, "GPU Usage %", "استخدام الرسوميات %"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.tiles.show_gpu = show_gpu;
                tiles_changed = true;
            }
            let mut show_net = self.config.tiles.show_net;
            if pill_toggle(
                ui,
                &mut show_net,
                &tr(lang, "Network Up / Down", "سرعة الشبكة (تحميل/رفع)"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.tiles.show_net = show_net;
                tiles_changed = true;
            }
            if tiles_changed {
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }
            ui.add_space(2.0);
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    "Updates only while open (0% polling when hidden). GPU temp omitted (needs admin/driver).",
                    "تُحدّث فقط أثناء الظهور (0% عند الإخفاء). حرارة الرسوميات مستبعدة لأنها تتطلب صلاحيات مسؤول.",
                ))
                .size(9.1)
                .color(style.muted),
            );
        });

        // ── SECTION 3: ORDER & LANGUAGE ──────────────────────────────────────
        section_header(
            ui,
            style,
            &tr(lang, "ORDER & LANGUAGE", "الترتيب واللغة"),
            is_rtl,
            false,
        );

        glass_card(ui, style, &tr(lang, "Game Sort Order", "ترتيب الألعاب"), is_rtl, |ui| {
            let gap = 6.0;
            let w = ((ui.available_width() - gap) * 0.5).max(70.0);
            let orders = [
                (SortOrder::Custom, "Custom", "يدوي"),
                (SortOrder::RecentlyPlayed, "Recent", "الأحدث"),
                (SortOrder::MostPlayed, "Most Played", "الأكثر لعباً"),
                (SortOrder::Alphabetical, "A - Z", "أبجدي"),
            ];
            for pair in orders.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &(ord, en, ar) in pair {
                        if side_chip(ui, &tr(lang, en, ar), self.config.sort_order == ord, w) {
                            self.config.sort_order = ord;
                            let _ = save_config(&self.config);
                            act.clicked_inside = true;
                            ctx.request_repaint();
                        }
                    }
                });
                ui.add_space(4.0);
            }
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    "Tip: Press Tab / Ctrl+1..9 on the dock to switch collections.",
                    "تلميح: اضغط Tab أو Ctrl+1..9 للتبديل بين التصنيفات.",
                ))
                .size(9.1)
                .color(style.muted),
            );
        });

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "Language", "اللغة"), is_rtl, |ui| {
            let gap = 6.0;
            let w = ((ui.available_width() - gap) * 0.5).max(70.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if side_chip(ui, "English", lang == Language::En, w) {
                    self.config.language = Language::En;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
                let ar_btn = crate::i18n::shape_rtl("العربية");
                if side_chip(ui, &ar_btn, lang == Language::Ar, w) {
                    self.config.language = Language::Ar;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
            });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_controls(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        recording_pad: bool,
        act: &mut PanelActions,
    ) {
        // ── SECTION 1: KEYBOARD ──────────────────────────────────────────────
        section_header(ui, style, &tr(lang, "KEYBOARD", "لوحة المفاتيح"), is_rtl, true);

        glass_card(ui, style, &tr(lang, "Global Hotkey", "الاختصار العام"), is_rtl, |ui| {
            let hk_label = if self.recording_hotkey {
                tr(lang, "Press key combo... (Esc cancel)", "اضغط الاختصار... (Esc إلغاء)")
            } else {
                format!(
                    "{}: {}",
                    tr(lang, "Toggle Dock", "إظهار / إخفاء"),
                    self.config.hotkey.display()
                )
            };
            align_label(ui, is_rtl, egui::RichText::new(hk_label).size(11.0).color(style.text));
            ui.add_space(5.0);

            if self.recording_hotkey {
                let captured = ctx.input(|i| {
                    let mods = i.modifiers;
                    for ev in &i.events {
                        if let egui::Event::Key {
                            key,
                            pressed: true,
                            repeat: false,
                            ..
                        } = ev
                        {
                            if *key == egui::Key::Escape {
                                continue;
                            }
                            if let Some(vk) = egui_key_to_vk(*key) {
                                return Some(HotkeyConfig {
                                    ctrl: mods.ctrl,
                                    alt: mods.alt,
                                    shift: mods.shift,
                                    vk,
                                });
                            }
                        }
                    }
                    None
                });
                if let Some(new_hk) = captured {
                    self.config.hotkey = new_hk;
                    rebind_global_hotkey(new_hk);
                    let _ = save_config(&self.config);
                    self.recording_hotkey = false;
                    self.toast = Some((
                        format!("{} {}", tr(lang, "Hotkey:", "الاختصار:"), new_hk.display()),
                        Instant::now(),
                    ));
                    ctx.request_repaint();
                }
            }

            let gap = 6.0;
            let w = ((ui.available_width() - gap) * 0.5).max(66.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let rec_lbl = if self.recording_hotkey {
                    tr(lang, "Cancel", "إلغاء")
                } else {
                    tr(lang, "Rebind", "تغيير")
                };
                if side_chip(ui, &rec_lbl, self.recording_hotkey, w) {
                    self.recording_hotkey = !self.recording_hotkey;
                    if self.recording_hotkey {
                        focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                    }
                    act.clicked_inside = true;
                }
                if secondary_chip(ui, &tr(lang, "Default", "افتراضي"), w, style.is_light) {
                    let def = HotkeyConfig::default();
                    self.config.hotkey = def;
                    rebind_global_hotkey(def);
                    self.recording_hotkey = false;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                }
            });
        });

        // ── SECTION 2: CONTROLLER ────────────────────────────────────────────
        section_header(ui, style, &tr(lang, "CONTROLLER", "يد التحكم"), is_rtl, false);

        glass_card(ui, style, &tr(lang, "Game Controller", "يد التحكم"), is_rtl, |ui| {
            let fam = self
                .gamepad
                .connected_family
                .lock()
                .ok()
                .and_then(|g| *g);
            let fam_disp = fam.unwrap_or(ControllerFamily::Xbox);
            let status_txt = match fam {
                Some(f) => format!("{}: {}", tr(lang, "Connected", "متصل"), f.display_name(lang)),
                None => tr(lang, "No controller detected", "لا توجد يد تحكم متصلة"),
            };
            align_label(ui, is_rtl, egui::RichText::new(status_txt).size(10.4).color(style.muted));

            let combo_txt = if recording_pad {
                let preview = self.gamepad.preview_combo.load(Ordering::Relaxed);
                if preview == 0 {
                    tr(lang, "Hold 2+ buttons & release...", "اضغط زرين معاً ثم اتركهما...")
                } else {
                    fam_disp.format_combo(preview)
                }
            } else {
                format!(
                    "{}: {}",
                    tr(lang, "Summon", "استدعاء"),
                    fam_disp.format_combo(self.config.gamepad_summon_mask)
                )
            };
            align_label(ui, is_rtl, egui::RichText::new(combo_txt).size(11.0).color(style.text));
            ui.add_space(5.0);

            let gap = 6.0;
            let w = ((ui.available_width() - gap) * 0.5).max(66.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let lbl = if recording_pad {
                    tr(lang, "Cancel", "إلغاء")
                } else {
                    tr(lang, "Rebind", "تغيير")
                };
                if side_chip(ui, &lbl, recording_pad, w) {
                    let next = !recording_pad;
                    self.gamepad.recording_combo.store(next, Ordering::Relaxed);
                    self.gamepad.preview_combo.store(0, Ordering::Relaxed);
                    act.clicked_inside = true;
                }
                if secondary_chip(ui, &tr(lang, "Default", "افتراضي"), w, style.is_light) {
                    self.config.gamepad_summon_mask = DEFAULT_GAMEPAD_SUMMON_MASK;
                    self.gamepad
                        .summon_mask
                        .store(DEFAULT_GAMEPAD_SUMMON_MASK, Ordering::Relaxed);
                    self.gamepad.recording_combo.store(false, Ordering::Relaxed);
                    self.gamepad.preview_combo.store(0, Ordering::Relaxed);
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                }
            });
            ui.add_space(4.0);
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(fam_disp.nav_hint(lang))
                    .size(9.1)
                    .color(style.muted),
            );
        });

        // ── SECTION 3: ICON INTERACTION ──────────────────────────────────────
        section_header(
            ui,
            style,
            &tr(lang, "ICON INTERACTION", "التفاعل مع الأيقونات"),
            is_rtl,
            false,
        );

        glass_card(
            ui,
            style,
            &tr(lang, "Icon Drag & Reorder", "سحب وترتيب الأيقونات"),
            is_rtl,
            |ui| {
                let mut hold_s = self.config.hold_reorder_secs.clamp(0.3, 5.0);
                let hold_txt = format!("{hold_s:.1} s");
                if glass_slider(
                    ui,
                    &mut hold_s,
                    0.3..=5.0,
                    &tr(lang, "Hold time", "مدة الضغط"),
                    &hold_txt,
                    accent_col,
                    style.text,
                    is_rtl,
                    false,
                ) {
                    self.config.hold_reorder_secs = (hold_s * 10.0).round() / 10.0;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                }
                ui.add_space(2.0);
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(tr(
                        lang,
                        "Hold left-click on any icon to lift & reorder it.",
                        "اضغط مطولاً على أي أيقونة لتحريكها وإعادة ترتيبها.",
                    ))
                    .size(9.1)
                    .color(style.muted),
                );
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_library(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        act: &mut PanelActions,
    ) {
        // ── SECTION 1: DISCOVERY & PINNING ───────────────────────────────────
        section_header(
            ui,
            style,
            &tr(lang, "DISCOVERY & PINNING", "الاكتشاف والتثبيت"),
            is_rtl,
            true,
        );

        glass_card(
            ui,
            style,
            &tr(lang, "Scan & Auto-Detect", "الفحص والاكتشاف"),
            is_rtl,
            |ui| {
                let mut auto_det = self.config.auto_detect_games;
                if pill_toggle(
                    ui,
                    &mut auto_det,
                    &tr(lang, "Auto-Detect New Games", "اكتشاف الألعاب الجديدة تلقائياً"),
                    accent_col,
                    style.text,
                    is_rtl,
                ) {
                    self.config.auto_detect_games = auto_det;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                }

                let det_n = self.pending_detected_games.len();
                if det_n > 0 {
                    ui.add_space(4.0);
                    if side_chip(
                        ui,
                        &tr(
                            lang,
                            &format!("Review Detected Games (+{det_n})"),
                            &format!("مراجعة الألعاب المكتشفة (+{det_n})"),
                        ),
                        true,
                        ui.available_width(),
                    ) {
                        self.open_detected_games_picker(ctx);
                        act.clicked_inside = true;
                        act.instant_close = true;
                        act.keep_open = false;
                    }
                }

                ui.add_space(5.0);
                let gap = 6.0;
                let w = ((ui.available_width() - gap) * 0.5).max(70.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    if side_chip(ui, &tr(lang, "Scan Games", "فحص الألعاب"), false, w) {
                        self.run_library_scan(ctx);
                        act.clicked_inside = true;
                        act.instant_close = true;
                        act.keep_open = false;
                    }
                    if side_chip(ui, &tr(lang, "Scan Apps", "فحص التطبيقات"), false, w) {
                        self.run_app_scan(ctx);
                        act.clicked_inside = true;
                        act.instant_close = true;
                        act.keep_open = false;
                    }
                });

                glass_divider(ui);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    if secondary_chip(ui, &tr(lang, "Auto-Tag", "تصنيف تلقائي"), w, style.is_light) {
                        let n = categorize_library(&mut self.config.entries);
                        if n > 0 {
                            let _ = save_config(&self.config);
                        }
                        self.toast = Some((
                            tr(
                                lang,
                                &format!("Auto-tagged {n} game(s)"),
                                &format!("تم تصنيف {n} لعبة"),
                            ),
                            Instant::now(),
                        ));
                        act.clicked_inside = true;
                        ctx.request_repaint();
                    }
                    if secondary_chip(
                        ui,
                        &tr(lang, "Check Paths", "فحص المسارات"),
                        w,
                        style.is_light,
                    ) {
                        self.broken_entry_ids = detect_broken_entry_ids(&self.config.entries);
                        let n = self.broken_entry_ids.len();
                        self.toast = Some((
                            if n == 0 {
                                tr(lang, "All game paths look valid", "جميع المسارات سليمة")
                            } else {
                                tr(
                                    lang,
                                    &format!("Found {n} missing game path(s)"),
                                    &format!("تم العثور على {n} مسار مفقود"),
                                )
                            },
                            Instant::now(),
                        ));
                        act.clicked_inside = true;
                        ctx.request_repaint();
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    if secondary_chip(
                        ui,
                        &tr(lang, "Import Nexus...", "استيراد Nexus..."),
                        w,
                        style.is_light,
                    ) {
                        self.run_nexus_import(ctx);
                        act.clicked_inside = true;
                        act.instant_close = true;
                        act.keep_open = false;
                    }
                    if secondary_chip(
                        ui,
                        &tr(lang, "Import Playnite...", "استيراد Playnite..."),
                        w,
                        style.is_light,
                    ) {
                        self.run_playnite_import(ctx);
                        act.clicked_inside = true;
                        act.instant_close = true;
                        act.keep_open = false;
                    }
                });
                let broken_n = self.broken_entry_ids.len();
                if broken_n > 0 {
                    ui.add_space(3.0);
                    align_label(
                        ui,
                        is_rtl,
                        egui::RichText::new(tr(
                            lang,
                            &format!("{broken_n} pinned item(s) have missing file paths."),
                            &format!("يوجد {broken_n} عنصر بمسار مفقود."),
                        ))
                        .size(9.1)
                        .color(if style.is_light {
                            Color32::from_rgb(185, 28, 28)
                        } else {
                            Color32::from_rgb(252, 165, 165)
                        }),
                    );
                }
            },
        );

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "Add Manually", "إضافة يدوية"), is_rtl, |ui| {
            let gap = 6.0;
            let w = ((ui.available_width() - gap) * 0.5).max(70.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if side_chip(ui, &tr(lang, "+ App / File", "+ تطبيق / ملف"), false, w) {
                    self.pending_browse = true;
                    act.clicked_inside = true;
                    act.instant_close = true;
                    act.keep_open = false;
                }
                if side_chip(ui, &tr(lang, "+ Folder", "+ مجلد"), false, w) {
                    self.pending_browse_folder = true;
                    act.clicked_inside = true;
                    act.instant_close = true;
                    act.keep_open = false;
                }
            });
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let pw = (ui.available_width() - 56.0).max(90.0);
                let (te, _) = glass_text_input(
                    ui,
                    &mut self.paste_path_buf,
                    &tr(lang, "Paste path or https:// URL...", "الصق مساراً أو رابطاً..."),
                    pw,
                    style.text,
                    style.muted,
                    false,
                    true,
                );
                if te.clicked() || te.changed() {
                    act.clicked_inside = true;
                }
                let enter_add = te.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !self.paste_path_buf.trim().is_empty();
                if (side_chip(ui, &tr(lang, "Pin", "تثبيت"), true, 50.0) || enter_add)
                    && !self.paste_path_buf.trim().is_empty()
                {
                    let raw = std::mem::take(&mut self.paste_path_buf);
                    let ok = self.add_entry_from_pasted_input(ctx, &raw);
                    self.toast = Some((
                        if ok {
                            tr(lang, "Pinned to dock", "تم التثبيت على الشريط")
                        } else {
                            tr(
                                lang,
                                "Path or URL invalid / already pinned",
                                "المسار أو الرابط غير صالح أو مثبّت مسبقاً",
                            )
                        },
                        Instant::now(),
                    ));
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
            });
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let sw = (ui.available_width() - 88.0).max(80.0);
                let (te, _) = glass_text_input(
                    ui,
                    &mut self.separator_label_buf,
                    &tr(lang, "Group label (optional)...", "عنوان الفاصل (اختياري)..."),
                    sw,
                    style.text,
                    style.muted,
                    false,
                    true,
                );
                if te.clicked() || te.changed() {
                    act.clicked_inside = true;
                }
                if secondary_chip(ui, &tr(lang, "+ Separator", "+ فاصل"), 82.0, style.is_light) {
                    let lbl = std::mem::take(&mut self.separator_label_buf);
                    self.add_separator_entry(ctx, &lbl);
                    self.toast = Some((
                        tr(lang, "Inserted dock separator", "تمت إضافة فاصل للشريط"),
                        Instant::now(),
                    ));
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
            });
        });

        // ── SECTION 2: WORKSPACES ────────────────────────────────────────────
        section_header(ui, style, &tr(lang, "WORKSPACES", "مساحات العمل"), is_rtl, false);

        glass_card(ui, style, &tr(lang, "Dock Profiles", "ملفات الشريط"), is_rtl, |ui| {
            let gap = 6.0;
            self.config.ensure_profiles_initialized();
            let active_prof = self.config.active_profile.clone();
            let prof_names: Vec<String> =
                self.config.profiles.iter().map(|p| p.name.clone()).collect();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                for pname in &prof_names {
                    let is_act = pname.eq_ignore_ascii_case(&active_prof);
                    if side_chip(ui, pname, is_act, 78.0) {
                        if self.config.switch_profile(pname) {
                            self.open_stack = None;
                            self.scroll_target = 0.0;
                            let _ = save_config(&self.config);
                            self.toast = Some((
                                format!("{} {pname}", tr(lang, "Profile:", "الملف:")),
                                Instant::now(),
                            ));
                        }
                        act.clicked_inside = true;
                        ctx.request_repaint();
                    }
                }
            });
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let pw = (ui.available_width() - 94.0).max(80.0);
                let (te, _) = glass_text_input(
                    ui,
                    &mut self.new_profile_buf,
                    &tr(lang, "New profile (Work, Study)...", "ملف جديد (عمل، دراسة)..."),
                    pw,
                    style.text,
                    style.muted,
                    false,
                    true,
                );
                if te.clicked() || te.changed() {
                    act.clicked_inside = true;
                }
                if side_chip(ui, &tr(lang, "+ Profile", "+ ملف"), false, 88.0) {
                    let name = std::mem::take(&mut self.new_profile_buf);
                    if self.config.create_profile(&name, false) {
                        self.open_stack = None;
                        let _ = save_config(&self.config);
                        self.toast = Some((
                            format!(
                                "{} {}",
                                tr(lang, "Created profile:", "تم إنشاء الملف:"),
                                self.config.active_profile
                            ),
                            Instant::now(),
                        ));
                    }
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
            });
            if self.config.profiles.len() > 1 {
                ui.add_space(4.0);
                if danger_chip(
                    ui,
                    &tr(lang, "Delete Active Profile", "حذف الملف النشط"),
                    ui.available_width(),
                    style.is_light,
                ) {
                    let cur = self.config.active_profile.clone();
                    if self.config.delete_profile(&cur) {
                        let _ = save_config(&self.config);
                    }
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
            }
            ui.add_space(3.0);
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    "Switch profiles with Ctrl+Alt+Left/Right, Ctrl+[/], or LB/RB on controller.",
                    "بدّل الملفات عبر Ctrl+Alt+يمين/يسار أو Ctrl+[/] أو LB/RB في يد التحكم.",
                ))
                .size(9.1)
                .color(style.muted),
            );
        });

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "Glass Stacks", "المجموعات الزجاجية"), is_rtl, |ui| {
            let gap = 6.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let sw = (ui.available_width() - 94.0).max(80.0);
                let (te, _) = glass_text_input(
                    ui,
                    &mut self.new_stack_buf,
                    &tr(lang, "New stack name...", "اسم المجموعة الجديدة..."),
                    sw,
                    style.text,
                    style.muted,
                    false,
                    true,
                );
                if te.clicked() || te.changed() {
                    act.clicked_inside = true;
                }
                if side_chip(ui, &tr(lang, "+ Stack", "+ مجموعة"), false, 88.0) {
                    let name = std::mem::take(&mut self.new_stack_buf);
                    self.add_stack_entry(ctx, &name);
                    self.toast = Some((
                        tr(lang, "Created glass stack on dock", "تم إنشاء مجموعة زجاجية"),
                        Instant::now(),
                    ));
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
            });
        });

        // ── SECTION 3: INTEGRATIONS ──────────────────────────────────────────
        section_header(ui, style, &tr(lang, "INTEGRATIONS", "التكاملات"), is_rtl, false);

        glass_card(
            ui,
            style,
            &tr(lang, "SteamGridDB (Opt-In)", "SteamGridDB (اختياري)"),
            is_rtl,
            |ui| {
                let has_key = !self.config.steamgriddb_api_key.trim().is_empty();
                if collapsible_row(
                    ui,
                    &if has_key {
                        tr(lang, "API Key (Saved • DPAPI)", "المفتاح (محفوظ • DPAPI)")
                    } else {
                        tr(lang, "API Key (Not Set)", "المفتاح (غير مضاف)")
                    },
                    self.settings_sgdb_open,
                    style.text,
                    style.is_light,
                    is_rtl,
                ) {
                    self.settings_sgdb_open = !self.settings_sgdb_open;
                    if self.settings_sgdb_open && self.sgdb_key_buf.is_empty() {
                        self.sgdb_key_buf = self.config.steamgriddb_api_key.clone();
                    }
                    act.clicked_inside = true;
                }
                if self.settings_sgdb_open {
                    ui.add_space(4.0);
                    let (te, _) = glass_text_input(
                        ui,
                        &mut self.sgdb_key_buf,
                        &tr(lang, "Paste SteamGridDB key...", "الصق مفتاح SteamGridDB..."),
                        ui.available_width(),
                        style.text,
                        style.muted,
                        true,
                        false,
                    );
                    if te.clicked() || te.changed() {
                        act.clicked_inside = true;
                    }
                    ui.add_space(4.0);
                    let gap = 6.0;
                    let w = ((ui.available_width() - gap) * 0.5).max(66.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        if side_chip(ui, &tr(lang, "Save", "حفظ"), true, w) {
                            let k = self.sgdb_key_buf.trim().to_string();
                            if save_sgdb_key(&k).is_ok() {
                                self.config.steamgriddb_api_key = k;
                                self.toast = Some((
                                    tr(lang, "SteamGridDB key saved (DPAPI)", "تم حفظ المفتاح (DPAPI)"),
                                    Instant::now(),
                                ));
                            }
                            self.settings_sgdb_open = false;
                            act.clicked_inside = true;
                        }
                        if secondary_chip(ui, &tr(lang, "Clear", "مسح"), w, style.is_light) {
                            self.sgdb_key_buf.clear();
                            let _ = save_sgdb_key("");
                            self.config.steamgriddb_api_key.clear();
                            self.toast = Some((
                                tr(lang, "SteamGridDB key cleared", "تم مسح المفتاح"),
                                Instant::now(),
                            ));
                            self.settings_sgdb_open = false;
                            act.clicked_inside = true;
                        }
                    });
                }
                ui.add_space(3.0);
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(tr(
                        lang,
                        "Offline by default. Network is only used when clicking Fetch Art.",
                        "يعمل بدون إنترنت افتراضياً. لا اتصال إلا عند جلب الغلاف.",
                    ))
                    .size(9.1)
                    .color(style.muted),
                );
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_discord(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        act: &mut PanelActions,
    ) {
        section_header(ui, style, &tr(lang, "DISCORD VOICE", "صوت Discord"), is_rtl, true);
        glass_card(ui, style, &tr(lang, "Discord Voice RPC (Call Panel)", "صوت Discord (لوحة المكالمة)"), is_rtl, |ui| {
            let snap = crate::discord_voice::start_and_snapshot();
            let creds = crate::discord_voice::load_creds_info();
            let col = if snap.connected {
                Color32::from_rgb(52, 211, 153)
            } else {
                style.muted
            };
            ui.label(
                egui::RichText::new(format!("Status: {}", snap.status_text))
                    .size(11.0)
                    .color(col),
            );
            ui.label(
                egui::RichText::new("Real Discord Mute, Deafen, Leave, Rejoin Last Channel & member avatars. Secrets sealed with Windows DPAPI.")
                    .size(10.2)
                    .color(style.muted),
            );
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(88, 101, 242, 22))
                .stroke(Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(88, 101, 242, 82)))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Quick 1-Time Setup Guide")
                            .strong()
                            .size(10.8)
                            .color(style.text),
                    );
                    ui.label(
                        egui::RichText::new(
                            "1. Open Discord Developer Portal -> New Application.\n\
                             2. Open OAuth2 -> Redirects -> add http://127.0.0.1 -> Save.\n\
                             3. Copy Client ID & Client Secret (OAuth2 -> General) into the boxes below.\n\
                             4. Click Save & Connect -> click Authorize in Discord once.",
                        )
                        .size(10.0)
                        .color(style.muted),
                    );
                    ui.add_space(4.0);
                    let gw = ((ui.available_width() - 8.0) * 0.5).max(80.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if secondary_chip(ui, "Open Developer Portal", gw, style.is_light) {
                            crate::notch_native::panels::launch_uri(
                                "https://discord.com/developers/applications",
                            );
                            act.clicked_inside = true;
                        }
                        if secondary_chip(ui, "Copy http://127.0.0.1", gw, style.is_light) {
                            ctx.copy_text("http://127.0.0.1".to_string());
                            self.toast = Some(("Copied redirect URI!".into(), Instant::now()));
                            act.clicked_inside = true;
                        }
                    });
                });
            ui.add_space(8.0);
            let (id_resp, _) = glass_text_input(
                ui,
                &mut self.discord_voice_id_buf,
                "Discord Application Client ID (17-20 digits)",
                ui.available_width(),
                style.text,
                style.muted,
                false,
                true,
            );
            if id_resp.clicked() || id_resp.changed() {
                act.clicked_inside = true;
            }
            ui.add_space(6.0);
            let sec_hint = if creds.has_secret {
                "Client Secret saved (DPAPI) — leave blank to keep"
            } else {
                "Discord Client Secret (saved encrypted via DPAPI)"
            };
            let (sec_resp, _) = glass_text_input(
                ui,
                &mut self.discord_voice_secret_buf,
                sec_hint,
                ui.available_width(),
                style.text,
                style.muted,
                true,
                false,
            );
            if sec_resp.clicked() || sec_resp.changed() {
                act.clicked_inside = true;
            }
            ui.add_space(8.0);
            let bw = ((ui.available_width() - 12.0) / 3.0).max(60.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if secondary_chip(ui, "Save & Connect", bw, style.is_light) {
                    match crate::discord_voice::save_credentials(
                        &self.discord_voice_id_buf,
                        &self.discord_voice_secret_buf,
                    ) {
                        Ok(()) => {
                            self.discord_voice_secret_buf.clear();
                            crate::discord_voice::send_command(crate::discord_voice::VoiceCommand::Connect);
                            self.toast = Some(("Connecting to Discord Voice…".into(), Instant::now()));
                        }
                        Err(err) => {
                            self.toast = Some((err, Instant::now()));
                        }
                    }
                    act.clicked_inside = true;
                }
                if secondary_chip(ui, if snap.connected { "Disconnect" } else { "Reconnect" }, bw, style.is_light) {
                    if snap.connected {
                        crate::discord_voice::send_command(crate::discord_voice::VoiceCommand::Disconnect);
                    } else {
                        crate::discord_voice::send_command(crate::discord_voice::VoiceCommand::Connect);
                    }
                    act.clicked_inside = true;
                }
                if secondary_chip(ui, "Clear Keys", bw, style.is_light) {
                    crate::discord_voice::clear_credentials();
                    self.discord_voice_id_buf.clear();
                    self.discord_voice_secret_buf.clear();
                    self.discord_bot_token_buf.clear();
                    act.clicked_inside = true;
                }
            });
            ui.add_space(10.0);
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(244, 63, 94, 18))
                .stroke(Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(244, 63, 94, 68)))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Optional · Bot Token Setup Guide (Server Mute / Deafen / Move / Kick)")
                            .strong()
                            .size(10.4)
                            .color(style.text),
                    );
                    ui.label(
                        egui::RichText::new(
                            "1. In Developer Portal → open Bot tab → Reset Token → paste below & click Save Bot Token.\n\
                             2. Open OAuth2 → URL Generator → check scope: bot.\n\
                             3. Bot Permissions: check Mute Members, Deafen Members, Move Members (+ Kick Members for server kick), or Administrator.\n\
                             4. Click Invite Bot URL below (or copy the generated URL) and add the bot to your server.\n\
                             5. Right-click any member in Notch → Call to open Mute / Deafen / Move / Disconnect / Kick menu.",
                        )
                        .size(9.8)
                        .color(style.muted),
                    );
                    ui.add_space(4.0);
                    let cid = self.discord_voice_id_buf.trim();
                    let can_invite = (17..=20).contains(&cid.len()) && cid.bytes().all(|b| b.is_ascii_digit());
                    if secondary_chip(ui, "Open Bot Invite URL (Recommended Perms)", ui.available_width(), style.is_light) {
                        if can_invite {
                            // 29360130 = Kick Members | Mute Members | Deafen Members | Move Members
                            let url = format!(
                                "https://discord.com/oauth2/authorize?client_id={cid}&scope=bot&permissions=29360130"
                            );
                            crate::notch_native::panels::launch_uri(&url);
                        } else {
                            self.toast = Some(("Enter your 17-20 digit Client ID first".into(), Instant::now()));
                        }
                        act.clicked_inside = true;
                    }
                });
            ui.add_space(8.0);
            let bot_hint = if creds.has_bot_token {
                "Bot Token saved (DPAPI) — leave blank to keep"
            } else {
                "Discord Bot Token (optional)"
            };
            let (bot_resp, _) = glass_text_input(
                ui,
                &mut self.discord_bot_token_buf,
                bot_hint,
                ui.available_width(),
                style.text,
                style.muted,
                true,
                false,
            );
            if bot_resp.clicked() || bot_resp.changed() {
                act.clicked_inside = true;
            }
            ui.add_space(8.0);
            let bbw = ((ui.available_width() - 6.0) * 0.5).max(70.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if secondary_chip(ui, "Save Bot Token", bbw, style.is_light) {
                    match crate::discord_voice::save_bot_token(&self.discord_bot_token_buf) {
                        Ok(()) => {
                            self.discord_bot_token_buf.clear();
                            self.toast = Some(("Bot Token saved (DPAPI)".into(), Instant::now()));
                        }
                        Err(err) => {
                            self.toast = Some((err, Instant::now()));
                        }
                    }
                    act.clicked_inside = true;
                }
                if secondary_chip(ui, "Clear Bot Token", bbw, style.is_light) {
                    crate::discord_voice::clear_bot_token();
                    self.discord_bot_token_buf.clear();
                    self.toast = Some(("Bot Token cleared".into(), Instant::now()));
                    act.clicked_inside = true;
                }
            });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_about(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        act: &mut PanelActions,
    ) {
        if matches!(self.update_status, crate::updater::UpdateStatus::Checking) {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        // ── OPTIONAL BANNER: UPDATE AVAILABLE ────────────────────────────────
        if let crate::updater::UpdateStatus::UpdateAvailable(info) = self.update_status.clone() {
            section_header(
                ui,
                style,
                &tr(lang, "UPDATE AVAILABLE", "تحديث متاح"),
                is_rtl,
                true,
            );
            glass_card(
                ui,
                style,
                &if info.same_tag_rebuild {
                    format!(
                        "{} ({})",
                        info.display_name,
                        tr(lang, "New rebuild", "إصدار محدّث")
                    )
                } else {
                    info.display_name.clone()
                },
                is_rtl,
                |ui| {
                    let size_txt = if info.size_bytes > 0 {
                        format!("  •  {:.2} MiB", info.size_bytes as f64 / 1_048_576.0)
                    } else {
                        String::new()
                    };
                    align_label(
                        ui,
                        is_rtl,
                        egui::RichText::new(format!("{}{}", info.published_date, size_txt))
                            .size(10.0)
                            .color(style.muted),
                    );
                    align_label(
                        ui,
                        is_rtl,
                        egui::RichText::new(&info.summary_line)
                            .size(10.6)
                            .color(style.text),
                    );
                    ui.add_space(6.0);
                    let gap = 6.0;
                    let w = ((ui.available_width() - gap) * 0.5).max(70.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        if side_chip(
                            ui,
                            &tr(lang, "Download Update", "تحميل التحديث"),
                            true,
                            w,
                        ) {
                            open_https_url(&info.download_url);
                            act.clicked_inside = true;
                        }
                        if secondary_chip(
                            ui,
                            &tr(lang, "Release Notes", "ملاحظات الإصدار"),
                            w,
                            style.is_light,
                        ) {
                            open_https_url(&info.html_url);
                            act.clicked_inside = true;
                        }
                    });
                },
            );
        }

        let stats_first = !matches!(
            self.update_status,
            crate::updater::UpdateStatus::UpdateAvailable(_)
        );

        // ── SECTION 1: STATS ─────────────────────────────────────────────────
        section_header(ui, style, &tr(lang, "STATS", "الإحصائيات"), is_rtl, stats_first);

        let games = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game)
            .count();
        let launchers = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Launcher)
            .count();
        let total_secs: u64 = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game)
            .map(|e| e.total_play_secs)
            .sum();
        let most_played = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game && e.total_play_secs >= 60)
            .max_by_key(|e| e.total_play_secs)
            .map(|e| e.title.clone())
            .unwrap_or_else(|| "-".to_string());

        glass_card(ui, style, &tr(lang, "Library Stats", "إحصائيات المكتبة"), is_rtl, |ui| {
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(format!(
                    "{}: {games}   •   {}: {launchers}",
                    tr(lang, "Games", "الألعاب"),
                    tr(lang, "Launchers", "المشغّلات")
                ))
                .size(11.0)
                .color(style.text),
            );
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(format!(
                    "{}: {}",
                    tr(lang, "Total Playtime", "إجمالي اللعب"),
                    format_playtime(total_secs)
                ))
                .size(11.0)
                .color(style.text),
            );
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(format!(
                    "{}: {most_played}",
                    tr(lang, "Most Played", "الأكثر لعباً")
                ))
                .size(10.4)
                .color(style.muted),
            );
            ui.add_space(6.0);
            if side_chip(
                ui,
                &tr(lang, "Open Playtime Dashboard", "فتح لوحة وقت اللعب"),
                true,
                ui.available_width(),
            ) {
                self.playtime_dashboard_open = true;
                act.clicked_inside = true;
                act.instant_close = true;
                act.keep_open = false;
            }
        });

        // ── SECTION 2: APP & DATA ────────────────────────────────────────────
        section_header(ui, style, &tr(lang, "APP & DATA", "التطبيق والبيانات"), is_rtl, false);

        glass_card(ui, style, &tr(lang, "PrismDeck", "PrismDeck"), is_rtl, |ui| {
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    concat!(
                        "PrismDeck v",
                        env!("CARGO_PKG_VERSION"),
                        "  •  Native offline Windows dock"
                    ),
                    concat!(
                        "PrismDeck v",
                        env!("CARGO_PKG_VERSION"),
                        "  •  شريط أصلي بدون إنترنت"
                    ),
                ))
                .size(10.2)
                .color(style.muted),
            );
            let status_line: Option<(String, Color32)> = match &self.update_status {
                crate::updater::UpdateStatus::Checking => Some((
                    tr(lang, "Checking for updates…", "جارٍ التحقق من التحديثات…"),
                    style.muted,
                )),
                crate::updater::UpdateStatus::UpToDate { published_date, .. } => {
                    let msg = if published_date.is_empty() {
                        tr(lang, "Up to date", "أنت على أحدث إصدار")
                    } else {
                        tr(
                            lang,
                            &format!("Up to date  •  {published_date}"),
                            &format!("أنت على أحدث إصدار  •  {published_date}"),
                        )
                    };
                    Some((msg, Color32::from_rgb(74, 222, 128)))
                }
                crate::updater::UpdateStatus::Error(err) => Some((
                    tr(
                        lang,
                        &format!("Update check failed: {err}"),
                        &format!("تعذر التحقق: {err}"),
                    ),
                    Color32::from_rgb(248, 113, 113),
                )),
                _ => None,
            };
            if let Some((txt, col)) = status_line {
                align_label(ui, is_rtl, egui::RichText::new(txt).size(9.9).color(col));
            }
            ui.add_space(6.0);
            let gap = 6.0;
            let w = ((ui.available_width() - gap) * 0.5).max(70.0);
            let is_checking = matches!(self.update_status, crate::updater::UpdateStatus::Checking);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if secondary_chip(ui, &tr(lang, "Data Folder", "مجلد البيانات"), w, style.is_light) {
                    open_data_folder();
                    act.clicked_inside = true;
                }
                let upd_label = if is_checking {
                    tr(lang, "Checking…", "جارٍ التحقق…")
                } else {
                    tr(lang, "Check Updates", "التحقق من التحديث")
                };
                if secondary_chip(ui, &upd_label, w, style.is_light) && !is_checking {
                    self.start_update_check(ctx, true);
                    act.clicked_inside = true;
                }
            });
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if secondary_chip(
                    ui,
                    &tr(lang, "Report Bug", "إبلاغ عن مشكلة"),
                    w,
                    style.is_light,
                ) {
                    let work = primary_work_area();
                    let dpi = monitor_dpi_scale_for_point(
                        (work.left + work.right) / 2,
                        (work.top + work.bottom) / 2,
                    );
                    let mon_res = format!(
                        "{}x{}",
                        (work.right - work.left).abs(),
                        (work.bottom - work.top).abs()
                    );
                    let notch_summary = format!(
                        "{:?} / {}",
                        self.config.notch_shape,
                        if self.config.notch_click_to_open {
                            "Click"
                        } else {
                            "Hover"
                        }
                    );
                    let url = crate::updater::build_bug_report_url(
                        &crate::updater::BugReportContext {
                            version: format!("v{}", env!("CARGO_PKG_VERSION")),
                            windows_label: crate::updater::detect_windows_label(),
                            dpi_label: crate::updater::dpi_dropdown_label(dpi).to_string(),
                            monitor_res: mon_res,
                            stream_mode_label: if self.config.show_in_streams {
                                "On (PrintWindow blur)".to_string()
                            } else {
                                "Off (4fps BitBlt blur)".to_string()
                            },
                            theme_name: self.config.glass_theme.label_for(Language::En),
                            dock_edge_name: format!("{:?}", self.config.dock_edge),
                            notch_summary,
                            language_code: match lang {
                                Language::En => "EN".to_string(),
                                Language::Ar => "AR".to_string(),
                            },
                        },
                    );
                    open_https_url(&url);
                    act.clicked_inside = true;
                }
                if secondary_chip(
                    ui,
                    &tr(lang, "Releases Page", "صفحة الإصدارات"),
                    w,
                    style.is_light,
                ) {
                    open_releases_page();
                    act.clicked_inside = true;
                }
            });
            ui.add_space(5.0);
            if danger_chip(
                ui,
                &tr(lang, "Quit PrismDeck", "إغلاق PrismDeck"),
                ui.available_width(),
                style.is_light,
            ) {
                self.pending_quit = true;
                act.clicked_inside = true;
                act.instant_close = true;
                act.keep_open = false;
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_glass_style_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        act: &mut PanelActions,
    ) {
        let cur_label = self.config.glass_theme.label_for(lang);
        let elapsed = self.app_start.elapsed().as_secs_f32();
        glass_card(ui, style, &tr(lang, "Glass Style", "نمط الزجاج"), is_rtl, |ui| {
            draw_mini_glass_preview(ui, &self.config, elapsed, &cur_label);
            ui.add_space(7.0);

            // Row 1: Clearly labeled moving multi-color flowing liquid themes!
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(lang, "Moving Flow (Animated)", "ألوان متحركة انسيابية"))
                    .size(9.8)
                    .color(style.muted),
            );
            ui.add_space(3.0);
            let flowing = [
                GlassTheme::Aurora,
                GlassTheme::Nebula,
                GlassTheme::Sunset,
                GlassTheme::Oceanic,
                GlassTheme::Sakura,
            ];
            let fw = ((ui.available_width() - 4.0 * 5.0) / 5.0).max(48.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                for preset in flowing {
                    let active = self.config.glass_theme == preset;
                    if side_chip(ui, &preset.label_for(lang), active, fw) {
                        act.new_theme = Some(preset);
                        act.clicked_inside = true;
                    }
                }
            });
            ui.add_space(7.0);

            // Row 2: Classic static glass tints
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(lang, "Static Glass", "زجاج ثابت"))
                    .size(9.8)
                    .color(style.muted),
            );
            ui.add_space(3.0);
            let statics = [
                GlassTheme::Adaptive,
                GlassTheme::Prism,
                GlassTheme::Violet,
                GlassTheme::Rose,
                GlassTheme::Emerald,
                GlassTheme::Amber,
                GlassTheme::Frost,
            ];
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for preset in statics {
                    let active = self.config.glass_theme == preset;
                    if color_swatch_dot(ui, lang, preset, self.config.glass_custom_hue, active) {
                        act.new_theme = Some(preset);
                        act.clicked_inside = true;
                    }
                }
            });
            ui.add_space(6.0);

            let mut hue = self.config.glass_custom_hue;
            let hue_txt = format!("{hue:.0}°");
            if glass_slider(
                ui,
                &mut hue,
                0.0..=360.0,
                &tr(lang, "Hue", "اللون"),
                &hue_txt,
                accent_col,
                style.text,
                is_rtl,
                true,
            ) {
                self.config.glass_custom_hue = hue;
                self.config.glass_theme = GlassTheme::Custom;
                self.config.appearance.glass_tint_hex.clear();
                self.config.appearance.accent_hex.clear();
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }

            let mut tint = self.config.glass_tint;
            let tint_txt = format!("{:.0}%", tint * 100.0);
            if glass_slider(
                ui,
                &mut tint,
                0.0..=1.0,
                &tr(lang, "Tint", "الصبغة"),
                &tint_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                self.config.glass_tint = tint;
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }

            let mut frost = self.config.glass_frost;
            let frost_txt = format!("{:.0}%", frost * 100.0);
            if glass_slider(
                ui,
                &mut frost,
                0.0..=1.0,
                &tr(lang, "Frost", "الضبابية"),
                &frost_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                self.config.glass_frost = frost;
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }

            ui.add_space(4.0);
            let mut react = self.config.audio_reactive;
            if pill_toggle(
                ui,
                &mut react,
                &tr(lang, "Music-Reactive Light", "إضاءة تفاعلية مع الموسيقى"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.audio_reactive = react;
                if !react {
                    self.audio_monitor.on_disabled_or_hidden();
                }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }
            if self.config.audio_reactive {
                let mut sens = self.config.audio_reactive_sensitivity;
                let sens_txt = format!("{:.0}%", sens * 100.0);
                if glass_slider(
                    ui,
                    &mut sens,
                    0.3..=3.0,
                    &tr(lang, "Beat Sensitivity", "حساسية الإيقاع"),
                    &sens_txt,
                    accent_col,
                    style.text,
                    is_rtl,
                    false,
                ) {
                    self.config.audio_reactive_sensitivity = sens.clamp(0.3, 3.0);
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }

                let mut inten = self.config.audio_reactive_intensity;
                let inten_txt = format!("{:.0}%", inten * 100.0);
                if glass_slider(
                    ui,
                    &mut inten,
                    0.2..=2.5,
                    &tr(lang, "Reactive Intensity", "شدة التفاعل"),
                    &inten_txt,
                    accent_col,
                    style.text,
                    is_rtl,
                    false,
                ) {
                    self.config.audio_reactive_intensity = inten.clamp(0.2, 2.5);
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }

                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(tr(lang, "Beat Light Color", "لون إضاءة الإيقاع"))
                        .size(11.0)
                        .color(style.muted),
                );
                ui.add_space(2.0);
                let mode_w = ((ui.available_width() - 10.0) / 3.0).max(58.0);
                for row in crate::storage::AudioColorMode::ALL.chunks(3) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        for &m in row {
                            let active = self.config.audio_color_mode == m;
                            if side_chip(ui, m.label(is_rtl), active, mode_w) {
                                self.config.audio_color_mode = m;
                                let _ = save_config(&self.config);
                                act.clicked_inside = true;
                                ctx.request_repaint();
                            }
                        }
                    });
                    ui.add_space(3.0);
                }
                if self.config.audio_color_mode == crate::storage::AudioColorMode::Custom {
                    let sw = crate::storage::parse_hex_rgb(&self.config.audio_color_custom_hex)
                        .unwrap_or([56, 189, 248]);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (sr, _) = ui.allocate_exact_size(Vec2::new(20.0, 20.0), Sense::hover());
                        ui.painter().rect_filled(
                            sr,
                            CornerRadius::same(5),
                            Color32::from_rgb(sw[0], sw[1], sw[2]),
                        );
                        let (te, _) = glass_text_input(
                            ui,
                            &mut self.config.audio_color_custom_hex,
                            "#38BDF8",
                            (ui.available_width() - 4.0).max(80.0),
                            style.text,
                            style.muted,
                            false,
                            false,
                        );
                        if te.clicked() || te.changed() {
                            act.clicked_inside = true;
                            if te.changed() {
                                let _ = save_config(&self.config);
                                ctx.request_repaint();
                            }
                        }
                    });
                }
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_auto_hide_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        act: &mut PanelActions,
    ) {
        glass_card(
            ui,
            style,
            &tr(lang, "Auto-Hide & Edge Reveal", "الإخفاء التلقائي عند الحافة"),
            is_rtl,
            |ui| {
                let mut auto_hide = self.config.auto_hide_edge;
                if pill_toggle(
                    ui,
                    &mut auto_hide,
                    &tr(lang, "Ambient Edge Auto-Hide", "إخفاء تلقائي عند حافة الشاشة"),
                    accent_col,
                    style.text,
                    is_rtl,
                ) {
                    self.config.auto_hide_edge = auto_hide;
                    if auto_hide {
                        self.cursor_entered_since_open = true;
                    }
                    if let Ok(mut s) = self.shared.lock() {
                        s.auto_hide_edge = auto_hide;
                        s.auto_hide_delay_ms = self.config.auto_hide_delay_ms;
                    }
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                }
                if self.config.auto_hide_edge {
                    ui.add_space(4.0);
                    let chip_w = ((ui.available_width() - 6.0) * 0.5).max(84.0);
                    let is_pill_mode =
                        self.config.ambient_hide_mode == crate::storage::AmbientHideMode::EdgePill;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if side_chip(
                            ui,
                            &tr(lang, "Ambient Pill", "شريط الحافة"),
                            is_pill_mode,
                            chip_w,
                        ) {
                            self.config.ambient_hide_mode = crate::storage::AmbientHideMode::EdgePill;
                            let _ = save_config(&self.config);
                            act.clicked_inside = true;
                            ctx.request_repaint();
                        }
                        if side_chip(
                            ui,
                            &tr(lang, "Fully Hidden", "إخفاء كامل"),
                            !is_pill_mode,
                            chip_w,
                        ) {
                            self.config.ambient_hide_mode = crate::storage::AmbientHideMode::FullyHidden;
                            let _ = save_config(&self.config);
                            act.clicked_inside = true;
                            ctx.request_repaint();
                        }
                    });
                    if is_pill_mode {
                        ui.add_space(6.0);
                        glass_divider(ui);
                        ui.add_space(2.0);
                        let row_gap = 5.0;
                        let lbl_w = 56.0;
                        let ctrl_w = (ui.available_width() - lbl_w - 8.0).max(120.0);

                        let w3 = ((ctrl_w - row_gap * 2.0) / 3.0).max(40.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.allocate_ui_with_layout(
                                Vec2::new(lbl_w, 26.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(tr(lang, "Show", "الظهور"))
                                            .size(10.6)
                                            .color(style.muted),
                                    );
                                },
                            );
                            ui.spacing_mut().item_spacing.x = row_gap;
                            for (val, en, ar) in [
                                (crate::storage::AmbientPillShow::Always, "Always", "دائماً"),
                                (crate::storage::AmbientPillShow::MusicOnly, "Music", "موسيقى"),
                                (crate::storage::AmbientPillShow::HoverSpot, "On Hover", "عند التمرير"),
                            ] {
                                let active = self.config.ambient_pill_show == val;
                                if side_chip(ui, &tr(lang, en, ar), active, w3) {
                                    self.config.ambient_pill_show = val;
                                    if let Ok(mut s) = self.shared.lock() {
                                        s.ambient_pill_show = val;
                                    }
                                    let _ = save_config(&self.config);
                                    act.clicked_inside = true;
                                    ctx.request_repaint();
                                }
                            }
                        });
                        ui.add_space(3.0);

                        let w2 = ((ctrl_w - row_gap) / 2.0).max(52.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.allocate_ui_with_layout(
                                Vec2::new(lbl_w, 26.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(tr(lang, "Position", "الموضع"))
                                            .size(10.6)
                                            .color(style.muted),
                                    );
                                },
                            );
                            ui.spacing_mut().item_spacing.x = row_gap;
                            for (val, en, ar) in [
                                (crate::storage::AmbientPillPlacement::Flush, "Flush", "ملتصق"),
                                (crate::storage::AmbientPillPlacement::Floating, "Floating", "عائم"),
                            ] {
                                let active = self.config.ambient_pill_placement == val;
                                if side_chip(ui, &tr(lang, en, ar), active, w2) {
                                    self.config.ambient_pill_placement = val;
                                    let _ = save_config(&self.config);
                                    act.clicked_inside = true;
                                    ctx.request_repaint();
                                }
                            }
                        });
                        ui.add_space(4.0);
                        align_label(
                            ui,
                            is_rtl,
                            egui::RichText::new(tr(
                                lang,
                                "Follows your active dock theme in liquid glass; auto-hides to 0% during games or heavy GPU load.",
                                "يتبع سمة الشريط بالزجاج السائل، ويختفي تلقائياً (0%) مع الألعاب أو الحمل العالي.",
                            ))
                            .size(9.4)
                            .color(style.muted),
                        );
                    }
                    // Reveal trigger applies to BOTH Ambient Pill and Fully Hidden modes!
                    ui.add_space(5.0);
                    let row_gap = 5.0;
                    let lbl_w = 56.0;
                    let ctrl_w = (ui.available_width() - lbl_w - 8.0).max(120.0);
                    let w2 = ((ctrl_w - row_gap) / 2.0).max(52.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.allocate_ui_with_layout(
                            Vec2::new(lbl_w, 26.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label(
                                    egui::RichText::new(tr(lang, "Reveal", "الفتح"))
                                        .size(10.6)
                                        .color(style.muted),
                                );
                            },
                        );
                        ui.spacing_mut().item_spacing.x = row_gap;
                        for (val, en, ar) in [
                            (crate::storage::AmbientPillTrigger::PillOnly, "Center Only", "الوسط فقط"),
                            (crate::storage::AmbientPillTrigger::FullEdge, "Full Edge", "كامل الحافة"),
                        ] {
                            let active = self.config.ambient_pill_trigger == val;
                            if side_chip(ui, &tr(lang, en, ar), active, w2) {
                                self.config.ambient_pill_trigger = val;
                                if let Ok(mut s) = self.shared.lock() {
                                    s.ambient_pill_trigger = val;
                                }
                                let _ = save_config(&self.config);
                                act.clicked_inside = true;
                                ctx.request_repaint();
                            }
                        }
                    });
                    let center_only =
                        self.config.ambient_pill_trigger == crate::storage::AmbientPillTrigger::PillOnly;
                    if center_only {
                        ui.add_space(4.0);
                        let mut total_w_f = (self.config.ambient_trigger_half_px.clamp(40, 600) * 2) as f32;
                        let width_txt = format!("{total_w_f:.0} px");
                        if glass_slider(
                            ui,
                            &mut total_w_f,
                            80.0..=1200.0,
                            &tr(lang, "Trigger Width", "عرض منطقة الفتح"),
                            &width_txt,
                            accent_col,
                            style.text,
                            is_rtl,
                            false,
                        ) {
                            let half = ((total_w_f * 0.5 / 5.0).round() as u32 * 5).clamp(40, 600);
                            if half != self.config.ambient_trigger_half_px {
                                self.config.ambient_trigger_half_px = half;
                                if let Ok(mut s) = self.shared.lock() {
                                    s.ambient_trigger_half_px = half;
                                }
                                let _ = save_config(&self.config);
                            }
                            act.clicked_inside = true;
                            ctx.request_repaint();
                        }
                    }
                    ui.add_space(4.0);
                    let mut delay_f = self.config.auto_hide_delay_ms as f32;
                    let delay_txt = if self.config.auto_hide_delay_ms == 0 {
                        tr(lang, "Instant", "فوري")
                    } else {
                        format!("{} ms", self.config.auto_hide_delay_ms)
                    };
                    if glass_slider(
                        ui,
                        &mut delay_f,
                        0.0..=1500.0,
                        &tr(lang, "Edge Reveal Delay", "تأخير الظهور عند الحافة"),
                        &delay_txt,
                        accent_col,
                        style.text,
                        is_rtl,
                        false,
                    ) {
                        let snapped = ((delay_f / 50.0).round() as u32 * 50).min(1500);
                        if snapped != self.config.auto_hide_delay_ms {
                            self.config.auto_hide_delay_ms = snapped;
                            if let Ok(mut s) = self.shared.lock() {
                                s.auto_hide_delay_ms = snapped;
                            }
                            let _ = save_config(&self.config);
                        }
                        act.clicked_inside = true;
                        ctx.request_repaint();
                    }
                    let d_ms = self.config.auto_hide_delay_ms;
                    let tw_px = self.config.ambient_trigger_half_px.clamp(40, 600) * 2;
                    let hint_en = match (center_only, d_ms == 0) {
                        (true, true) => format!("Hover only the center dock spot ({tw_px} px wide) to reveal immediately."),
                        (true, false) => format!("Hold cursor on the center dock spot ({tw_px} px wide) for {d_ms} ms to reveal."),
                        (false, true) => "Touch anywhere along the anchored screen edge to reveal immediately.".to_string(),
                        (false, false) => format!("Hold cursor along the anchored screen edge for {d_ms} ms to reveal."),
                    };
                    let hint_ar = match (center_only, d_ms == 0) {
                        (true, true) => format!("مرّر على موضع الشريط في الوسط فقط ({tw_px} بكسل) لإظهاره فوراً."),
                        (true, false) => format!("ثبّت المؤشر في وسط موضع الشريط ({tw_px} بكسل) لمدة {d_ms} مللي ثانية لإظهاره."),
                        (false, true) => "لامس أي مكان على الحافة لإظهار الشريط فوراً.".to_string(),
                        (false, false) => format!("ثبّت المؤشر على الحافة لمدة {d_ms} مللي ثانية لإظهار الشريط."),
                    };
                    align_label(
                        ui,
                        is_rtl,
                        egui::RichText::new(tr(lang, &hint_en, &hint_ar))
                            .size(9.1)
                            .color(style.muted),
                    );
                }
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_settings_search_results(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        q: &str,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        recording_pad: bool,
        act: &mut PanelActions,
    ) {
        let matches = |en: &str, ar: &str, extra: &str| {
            en.to_ascii_lowercase().contains(q)
                || ar.to_ascii_lowercase().contains(q)
                || extra.to_ascii_lowercase().contains(q)
        };
        let mut hits = 0usize;

        if matches(
            "Curated Themes Liquid Glass Tint Frost Hue Opacity Rim Border Shadow Presets Import Export Moving Flow Animated",
            "سمات مصممة الزجاج اللون الصبغة الضبابية الشفافية الظل استيراد تصدير متحركة انسيابية",
            "color aurora nebula sunset ocean sakura cyan rose violet mint gold obsidian alabaster cyber nordic daylight hex accent beat music reactive",
        ) {
            hits += 1;
            self.draw_glass_style_card(ui, ctx, lang, is_rtl, style, accent_col, act);
            ui.add_space(6.0);
        }
        if matches(
            "Scroll Switch Animation",
            "حركة التمرير التبديل أصوات التفاعل مستوى الصوت",
            "glide bounce wave magnify carousel snap chime click audio",
        ) {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Appearance → Motion & Audio", "فتح المظهر ← الحركة والصوت"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::Appearance;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
            ui.add_space(6.0);
        }
        if matches(
            "Dock Position Edge Left Bottom Right Center",
            "موضع الشريط يسار أسفل يمين توسيط",
            "placement monitor screen",
        ) {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Display → Dock Position", "فتح الشاشة ← موضع الشريط"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::Display;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
            ui.add_space(6.0);
        }
        if matches(
            "Ambient Edge Auto-Hide Delay Pill Flush Floating Reveal Music Hover Show Fully Hidden Trigger Width Space",
            "إخفاء تلقائي الحافة تأخير شريط ملتصق عائم فتح موسيقى تمرير ظهور كامل عرض منطقة",
            "autohide reveal ms pillonly fulledge spot hide zone span",
        ) {
            hits += 1;
            self.draw_auto_hide_card(ui, ctx, lang, is_rtl, style, accent_col, act);
            ui.add_space(6.0);
        }
        if matches("Auto Game Mode Eco Glass Fullscreen", "وضع اللعب الزجاج الاقتصادي ملء الشاشة", "fps gpu performance") {
            hits += 1;
            glass_card(ui, style, &tr(lang, "Performance", "الأداء"), is_rtl, |ui| {
                let mut gm = self.config.auto_game_mode;
                if pill_toggle(
                    ui,
                    &mut gm,
                    &tr(lang, "Auto Game Mode (Eco Glass)", "وضع اللعب التلقائي (زجاج اقتصادي)"),
                    accent_col,
                    style.text,
                    is_rtl,
                ) {
                    self.config.auto_game_mode = gm;
                    if !gm {
                        self.game_mode_active = false;
                    }
                    if let Ok(mut s) = self.shared.lock() {
                        s.auto_game_mode = gm;
                        if !gm {
                            s.game_mode_active = false;
                            s.backdrop_dirty = true;
                        }
                    }
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
            });
            ui.add_space(6.0);
        }
        if matches("Glass Tiles Clock Date CPU RAM GPU Network Sort Order", "بلاطات الزجاج الساعة المعالج الذاكرة الرسوميات الشبكة الترتيب", "widget telemetry") {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Display → Tiles & Order", "فتح الشاشة ← البلاطات والترتيب"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::Display;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
            ui.add_space(6.0);
        }
        if matches("Appear in Live Streams", "البث المباشر", "obs stream capture") {
            hits += 1;
            glass_card(ui, style, &tr(lang, "Capture & Visibility", "الالتقاط والظهور"), is_rtl, |ui| {
                let mut v = self.config.show_in_streams;
                if pill_toggle(
                    ui,
                    &mut v,
                    &tr(lang, "Appear in Live Streams", "الظهور في البث المباشر"),
                    accent_col,
                    style.text,
                    is_rtl,
                ) {
                    self.config.show_in_streams = v;
                    if let Ok(mut s) = self.shared.lock() {
                        s.show_in_streams = v;
                    }
                    apply_stream_visibility(self.hwnd_raw.load(Ordering::Relaxed), v);
                    self.capture_backdrop_now();
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                }
            });
            ui.add_space(6.0);
        }
        if matches("Start with Windows Startup Boot PC", "التشغيل مع Windows بدء الكمبيوتر", "autostart boot startup launch pc") {
            hits += 1;
            glass_card(ui, style, &tr(lang, "Window & Startup", "النافذة والتشغيل"), is_rtl, |ui| {
                let mut v = self.autostart_cached;
                if pill_toggle(
                    ui,
                    &mut v,
                    &tr(lang, "Start with Windows", "التشغيل مع Windows"),
                    accent_col,
                    style.text,
                    is_rtl,
                ) {
                    if set_autostart_enabled(v).is_ok() {
                        self.autostart_cached = v;
                    }
                    act.clicked_inside = true;
                }
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(if self.autostart_cached {
                        tr(lang, "Registered to launch this PrismDeck build with Windows.", "مُسجّل لتشغيل هذه النسخة من PrismDeck مع Windows.")
                    } else {
                        tr(lang, "Turn on to launch PrismDeck automatically when your PC starts.", "فعّل لتشغيل PrismDeck تلقائياً عند بدء تشغيل الكمبيوتر.")
                    })
                    .size(9.4)
                    .color(style.muted),
                );
            });
            ui.add_space(6.0);
        }
        if matches("Smart Multi-Monitor Summon", "شاشة المؤشر", "display screen monitor") {
            hits += 1;
            glass_card(ui, style, &tr(lang, "Multi-Monitor", "تعدد الشاشات"), is_rtl, |ui| {
                let mut smart_mon = self.config.smart_monitor_summon;
                if pill_toggle(
                    ui,
                    &mut smart_mon,
                    &tr(lang, "Smart Multi-Monitor Summon", "استدعاء ذكي على شاشة المؤشر"),
                    accent_col,
                    style.text,
                    is_rtl,
                ) {
                    self.config.smart_monitor_summon = smart_mon;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                }
            });
            ui.add_space(6.0);
        }
        if matches("Global Hotkey Toggle Hold Time Reorder Drag", "الاختصار العام مدة الضغط سحب ترتيب", "alt g keyboard move icon") {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Controls → Hotkey & Drag", "فتح التحكم ← الاختصار والسحب"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::Controls;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
        }
        if matches("Gamepad Controller Summon Combo", "يد التحكم", "xbox ps5 dualsense switch") {
            hits += 1;
            let lbl = if recording_pad {
                tr(lang, "Cancel Rebind", "إلغاء التغيير")
            } else {
                tr(lang, "Open Controls → Controller", "فتح التحكم ← يد التحكم")
            };
            if side_chip(ui, &lbl, recording_pad, ui.available_width()) {
                self.settings_tab = SettingsTab::Controls;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
        }
        if matches("Language Arabic English", "اللغة العربية", "rtl") {
            hits += 1;
            let ar_lbl = format!("Switch to {}", crate::i18n::shape_rtl("العربية"));
            let btn_lbl = if lang == Language::En {
                ar_lbl.as_str()
            } else {
                "Switch to English"
            };
            if side_chip(ui, btn_lbl, false, ui.available_width()) {
                self.config.language = if lang == Language::En {
                    Language::Ar
                } else {
                    Language::En
                };
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }
        }
        if matches(
            "Scan Games Scan Apps Auto-Detect Auto-Tag Check Paths SteamGridDB Profiles Stacks Nexus Playnite Pin Folder Separator",
            "فحص الألعاب فحص التطبيقات اكتشاف تصنيف المسارات ملفات مجموعات استيراد تثبيت مجلد فاصل",
            "library key api url workspace",
        ) {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Library", "فتح المكتبة"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::Library;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
        }
        if matches("Discord Voice RPC Call Guide Mute Deafen Leave Client ID Secret OAuth2", "ديسكورد Discord صوت مكالمة دليل", "voice rpc") {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Discord Voice Setup & Guide", "فتح إعداد ودليل صوت Discord"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::Discord;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
        }
        if matches("Data Folder Updates Quit Playtime Dashboard Stats Bug Report Issue", "مجلد البيانات التحديث إغلاق وقت اللعب إحصائيات إبلاغ مشكلة", "about version") {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open About & Stats", "فتح حول والإحصائيات"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::About;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
        }

        if hits == 0 {
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(lang, "No matching settings", "لا توجد إعدادات مطابقة"))
                    .size(11.0)
                    .color(style.muted),
            );
        }
    }
}

fn draw_page_header(
    ui: &mut egui::Ui,
    style: &GlassMenuStyle,
    title: &str,
    accent: Color32,
    is_rtl: bool,
) {
    ui.horizontal(|ui| {
        if is_rtl {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (dr, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(dr.center(), 3.2, accent);
                ui.label(
                    egui::RichText::new(title)
                        .strong()
                        .size(17.0)
                        .color(style.text),
                );
            });
        } else {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (dr, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
            ui.painter().circle_filled(dr.center(), 3.2, accent);
            ui.label(
                egui::RichText::new(title)
                    .strong()
                    .size(17.0)
                    .color(style.text),
            );
        }
    });
    ui.add_space(6.0);
    let (lr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    let rule_c = if style.is_light {
        Color32::from_rgba_unmultiplied(15, 23, 42, 22)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 20)
    };
    ui.painter().line_segment(
        [Pos2::new(lr.left(), lr.center().y), Pos2::new(lr.right(), lr.center().y)],
        Stroke::new(0.8_f32, rule_c),
    );
    ui.add_space(8.0);
}

#[allow(clippy::too_many_arguments)]
fn glass_search_input(
    ui: &mut egui::Ui,
    buf: &mut String,
    hint: &str,
    width: f32,
    accent: Color32,
    text_col: Color32,
    muted_col: Color32,
    is_rtl: bool,
) -> (egui::Response, bool) {
    let mut cleared = false;
    let mut te_resp: Option<egui::Response> = None;
    let is_light_ui = text_col.r() < 120;
    let focus_id = ui.id().with("settings_search_focused");
    let was_focused = ui.ctx().data(|d| d.get_temp::<bool>(focus_id)).unwrap_or(false);
    let (bg_fill, bg_stroke) = if is_light_ui {
        (
            Color32::from_rgba_unmultiplied(212, 221, 235, if was_focused { 202 } else { 164 }),
            if was_focused {
                accent.gamma_multiply(0.85)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 32)
            },
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(14, 18, 30, if was_focused { 210 } else { 165 }),
            if was_focused {
                accent.gamma_multiply(0.88)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 28)
            },
        )
    };
    let draw_mag = |painter: &egui::Painter, c: Pos2, col: Color32| {
        let st = Stroke::new(1.3_f32, col);
        painter.circle_stroke(Pos2::new(c.x - 1.2, c.y - 1.2), 3.6, st);
        painter.line_segment(
            [Pos2::new(c.x + 1.5, c.y + 1.5), Pos2::new(c.x + 4.4, c.y + 4.4)],
            st,
        );
    };
    let draw_clear = |ui: &mut egui::Ui, buf: &mut String, cleared: &mut bool| {
        let (cr, cresp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
        let c = cr.center();
        let col = if cresp.hovered() { text_col } else { muted_col };
        let s = Stroke::new(1.35_f32, col);
        ui.painter()
            .line_segment([Pos2::new(c.x - 3.0, c.y - 3.0), Pos2::new(c.x + 3.0, c.y + 3.0)], s);
        ui.painter()
            .line_segment([Pos2::new(c.x + 3.0, c.y - 3.0), Pos2::new(c.x - 3.0, c.y + 3.0)], s);
        if cresp.clicked() {
            buf.clear();
            *cleared = true;
        }
    };

    let frame_resp = Frame::new()
        .fill(bg_fill)
        .stroke(Stroke::new(if was_focused { 1.1_f32 } else { 0.8_f32 }, bg_stroke))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(9, 6))
        .show(ui, |ui| {
            ui.set_width((width - 18.0).max(60.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let has_clear = !buf.is_empty();
                let inner_w = (ui.available_width() - 20.0 - if has_clear { 20.0 } else { 0.0 }).max(40.0);
                let icon_col = if was_focused { accent } else { muted_col };
                if is_rtl {
                    if has_clear {
                        draw_clear(ui, buf, &mut cleared);
                    }
                    let resp = ui.add(
                        egui::TextEdit::singleline(buf)
                            .frame(false)
                            .text_color(text_col)
                            .hint_text(egui::RichText::new(hint).size(10.8).color(muted_col))
                            .desired_width(inner_w),
                    );
                    te_resp = Some(resp);
                    let (mr, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    draw_mag(ui.painter(), mr.center(), icon_col);
                } else {
                    let (mr, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    draw_mag(ui.painter(), mr.center(), icon_col);
                    let resp = ui.add(
                        egui::TextEdit::singleline(buf)
                            .frame(false)
                            .text_color(text_col)
                            .hint_text(egui::RichText::new(hint).size(10.8).color(muted_col))
                            .desired_width(inner_w),
                    );
                    te_resp = Some(resp);
                    if has_clear {
                        draw_clear(ui, buf, &mut cleared);
                    }
                }
            });
        });
    let resp = te_resp.unwrap_or(frame_resp.response);
    let focused = resp.has_focus();
    ui.ctx()
        .data_mut(|d| d.insert_temp(focus_id, focused));
    (resp, cleared)
}

fn draw_vertical_glass_divider(ui: &mut egui::Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, height.max(80.0)), Sense::hover());
    let is_light_ui = ui
        .visuals()
        .override_text_color
        .map(|c| c.r() < 120)
        .unwrap_or(false);
    let col = if is_light_ui {
        Color32::from_rgba_unmultiplied(15, 23, 42, 22)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 20)
    };
    ui.painter().line_segment(
        [rect.center_top(), rect.center_bottom()],
        Stroke::new(0.8_f32, col),
    );
}

/// Remastered sleek uppercase section header with subtle letter-spacing & hairline rule.
fn section_header(
    ui: &mut egui::Ui,
    style: &GlassMenuStyle,
    title: &str,
    is_rtl: bool,
    first: bool,
) {
    ui.add_space(if first { 2.0 } else { 16.0 });
    let col = if style.is_light {
        Color32::from_rgba_unmultiplied(71, 85, 105, 220)
    } else {
        Color32::from_rgba_unmultiplied(178, 194, 222, 205)
    };
    let line_c = if style.is_light {
        Color32::from_rgba_unmultiplied(15, 23, 42, 20)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 18)
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let lbl = egui::RichText::new(title)
            .strong()
            .size(9.2)
            .extra_letter_spacing(0.9)
            .color(col);
        if is_rtl {
            let rem = (ui.available_width() - 96.0).max(16.0);
            let (lr, _) = ui.allocate_exact_size(Vec2::new(rem, 8.0), Sense::hover());
            ui.painter().line_segment(
                [Pos2::new(lr.left(), lr.center().y), Pos2::new(lr.right(), lr.center().y)],
                Stroke::new(0.8_f32, line_c),
            );
            ui.label(lbl);
        } else {
            ui.label(lbl);
            let rem = ui.available_width().max(12.0);
            let (lr, _) = ui.allocate_exact_size(Vec2::new(rem, 8.0), Sense::hover());
            ui.painter().line_segment(
                [Pos2::new(lr.left(), lr.center().y), Pos2::new(lr.right(), lr.center().y)],
                Stroke::new(0.8_f32, line_c),
            );
        }
    });
    ui.add_space(7.0);
}

/// Visually quieter secondary action button (Import/Export, Reset, Data Folder, etc.)
/// so primary controls and toggles stand out clearly.
fn secondary_chip(ui: &mut egui::Ui, label: &str, width: f32, is_light: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    let (fill, stroke_col, txt_col) = if is_light {
        if resp.hovered() {
            (
                Color32::from_rgba_unmultiplied(154, 168, 190, if pressed { 215 } else { 190 }),
                Color32::from_rgba_unmultiplied(15, 23, 42, 48),
                Color32::from_rgb(15, 23, 42),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(166, 180, 200, 158),
                Color32::from_rgba_unmultiplied(15, 23, 42, 30),
                Color32::from_rgb(20, 30, 46),
            )
        }
    } else if resp.hovered() {
        (
            Color32::from_rgba_unmultiplied(38, 48, 68, if pressed { 215 } else { 192 }),
            Color32::from_rgba_unmultiplied(190, 212, 245, 56),
            Color32::from_rgb(248, 250, 252),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(22, 29, 43, 172),
            Color32::from_rgba_unmultiplied(180, 202, 238, 26),
            Color32::from_rgba_unmultiplied(206, 218, 238, 218),
        )
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    if !pressed {
        let sheen = if is_light {
            Color32::from_rgba_unmultiplied(236, 242, 252, 86)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 18)
        };
        ui.painter().line_segment(
            [Pos2::new(rect.left() + 8.0, rect.top() + 0.8), Pos2::new(rect.right() - 8.0, rect.top() + 0.8)],
            Stroke::new(0.7_f32, sheen),
        );
    }
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(0.8_f32, stroke_col),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.6),
        txt_col,
    );
    resp.clicked()
}

/// Quiet destructive action button (Quit PrismDeck, Delete Active Profile).
fn danger_chip(ui: &mut egui::Ui, label: &str, width: f32, is_light: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    let (fill, stroke_col, txt_col) = if is_light {
        if resp.hovered() {
            (
                Color32::from_rgba_unmultiplied(220, 38, 38, if pressed { 38 } else { 24 }),
                Color32::from_rgba_unmultiplied(220, 38, 38, 125),
                Color32::from_rgb(185, 28, 28),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(220, 38, 38, 9),
                Color32::from_rgba_unmultiplied(220, 38, 38, 48),
                Color32::from_rgb(185, 28, 28),
            )
        }
    } else if resp.hovered() {
        (
            Color32::from_rgba_unmultiplied(239, 68, 68, if pressed { 60 } else { 40 }),
            Color32::from_rgba_unmultiplied(248, 113, 113, 145),
            Color32::from_rgb(254, 226, 226),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(239, 68, 68, 15),
            Color32::from_rgba_unmultiplied(248, 113, 113, 56),
            Color32::from_rgb(252, 165, 165),
        )
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(0.8_f32, stroke_col),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.6),
        txt_col,
    );
    resp.clicked()
}

fn glass_card(
    ui: &mut egui::Ui,
    style: &GlassMenuStyle,
    title: &str,
    is_rtl: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let (card_fill, card_stroke, top_sheen) = if style.is_light {
        (
            Color32::from_rgba_unmultiplied(168, 182, 202, 158),
            Color32::from_rgba_unmultiplied(15, 23, 42, 28),
            Color32::from_rgba_unmultiplied(206, 218, 236, 76),
        )
    } else {
        // Silky deep obsidian card layer (avoids egui gamma-lift grey compounding!)
        (
            Color32::from_rgba_unmultiplied(18, 24, 36, 158),
            Color32::from_rgba_unmultiplied(180, 206, 246, 24),
            Color32::from_rgba_unmultiplied(255, 255, 255, 30),
        )
    };
    let resp = Frame::new()
        .fill(card_fill)
        .stroke(Stroke::new(0.8_f32, card_stroke))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(16, 13))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(title)
                    .strong()
                    .size(11.8)
                    .color(style.text),
            );
            ui.add_space(8.0);
            add_contents(ui);
        });
    // Subtle optical top specular bevel across every liquid-glass card
    let r = resp.response.rect;
    ui.painter().line_segment(
        [
            Pos2::new(r.left() + 16.0, r.top() + 0.8),
            Pos2::new(r.right() - 16.0, r.top() + 0.8),
        ],
        Stroke::new(0.9_f32, top_sheen),
    );
}

#[allow(clippy::too_many_arguments)]
fn glass_text_input(
    ui: &mut egui::Ui,
    buf: &mut String,
    hint: &str,
    width: f32,
    text_col: Color32,
    muted_col: Color32,
    password: bool,
    show_clear: bool,
) -> (egui::Response, bool) {
    let mut cleared = false;
    let mut te_resp: Option<egui::Response> = None;
    let is_light_ui = text_col.r() < 120;
    let focus_id = ui.id().with(("gti_foc", hint));
    let was_focused = ui.ctx().data(|d| d.get_temp::<bool>(focus_id)).unwrap_or(false);
    let accent = ui.visuals().selection.stroke.color;
    let (bg_fill, bg_stroke) = if is_light_ui {
        (
            Color32::from_rgba_unmultiplied(172, 186, 206, if was_focused { 196 } else { 160 }),
            if was_focused {
                accent.gamma_multiply(0.88)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 36)
            },
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(12, 16, 28, if was_focused { 215 } else { 168 }),
            if was_focused {
                accent.gamma_multiply(0.88)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 28)
            },
        )
    };
    let frame_resp = Frame::new()
        .fill(bg_fill)
        .stroke(Stroke::new(if was_focused { 1.1_f32 } else { 0.8_f32 }, bg_stroke))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(60.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let has_clear = show_clear && !buf.is_empty();
                let inner_w = (ui.available_width() - if has_clear { 18.0 } else { 0.0 }).max(44.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(buf)
                        .frame(false)
                        .password(password)
                        .text_color(text_col)
                        .hint_text(egui::RichText::new(hint).size(10.6).color(muted_col))
                        .desired_width(inner_w),
                );
                te_resp = Some(resp);
                if has_clear {
                    let (cr, cresp) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::click());
                    let c = cr.center();
                    let col = if cresp.hovered() { text_col } else { muted_col };
                    let s = Stroke::new(1.35_f32, col);
                    ui.painter().line_segment(
                        [Pos2::new(c.x - 3.0, c.y - 3.0), Pos2::new(c.x + 3.0, c.y + 3.0)],
                        s,
                    );
                    ui.painter().line_segment(
                        [Pos2::new(c.x + 3.0, c.y - 3.0), Pos2::new(c.x - 3.0, c.y + 3.0)],
                        s,
                    );
                    if cresp.clicked() {
                        buf.clear();
                        cleared = true;
                    }
                }
            });
        });
    let resp = te_resp.unwrap_or(frame_resp.response);
    let focused = resp.has_focus();
    ui.ctx()
        .data_mut(|d| d.insert_temp(focus_id, focused));
    (resp, cleared)
}

/// Translucent glass hex color input with a live preview swatch dot on the left.
fn glass_hex_input(
    ui: &mut egui::Ui,
    buf: &mut String,
    hint: &str,
    width: f32,
    text_col: Color32,
    muted_col: Color32,
    fallback_col: Color32,
) -> (egui::Response, bool) {
    let mut cleared = false;
    let mut te_resp: Option<egui::Response> = None;
    let swatch_col = crate::storage::parse_hex_rgb(buf)
        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
        .unwrap_or(fallback_col);
    let is_light_ui = text_col.r() < 120;
    let focus_id = ui.id().with(("ghi_foc", hint));
    let was_focused = ui.ctx().data(|d| d.get_temp::<bool>(focus_id)).unwrap_or(false);
    let accent = ui.visuals().selection.stroke.color;
    let (bg_fill, bg_stroke) = if is_light_ui {
        (
            Color32::from_rgba_unmultiplied(172, 186, 206, if was_focused { 196 } else { 160 }),
            if was_focused {
                accent.gamma_multiply(0.88)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 36)
            },
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(12, 16, 28, if was_focused { 215 } else { 168 }),
            if was_focused {
                accent.gamma_multiply(0.88)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 28)
            },
        )
    };

    let frame_resp = Frame::new()
        .fill(bg_fill)
        .stroke(Stroke::new(if was_focused { 1.1_f32 } else { 0.8_f32 }, bg_stroke))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(9, 6))
        .show(ui, |ui| {
            ui.set_width((width - 18.0).max(60.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (sr, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                ui.painter().circle_filled(sr.center(), 5.5, swatch_col);
                ui.painter().circle_stroke(
                    sr.center(),
                    5.5,
                    Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
                );
                let has_clear = !buf.is_empty();
                let inner_w = (ui.available_width() - if has_clear { 16.0 } else { 0.0 }).max(36.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(buf)
                        .frame(false)
                        .text_color(text_col)
                        .hint_text(egui::RichText::new(hint).size(10.5).color(muted_col))
                        .desired_width(inner_w),
                );
                te_resp = Some(resp);
                if has_clear {
                    let (cr, cresp) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::click());
                    let c = cr.center();
                    let col = if cresp.hovered() { text_col } else { muted_col };
                    let s = Stroke::new(1.3_f32, col);
                    ui.painter().line_segment([Pos2::new(c.x - 2.8, c.y - 2.8), Pos2::new(c.x + 2.8, c.y + 2.8)], s);
                    ui.painter().line_segment([Pos2::new(c.x + 2.8, c.y - 2.8), Pos2::new(c.x - 2.8, c.y + 2.8)], s);
                    if cresp.clicked() {
                        buf.clear();
                        cleared = true;
                    }
                }
            });
        });
    let resp = te_resp.unwrap_or(frame_resp.response);
    let focused = resp.has_focus();
    ui.ctx()
        .data_mut(|d| d.insert_temp(focus_id, focused));
    (resp, cleared)
}

fn hsv_deg_to_color32(h: f32) -> Color32 {
    let c = 1.0_f32;
    let x = 1.0 - (((h / 60.0).rem_euclid(2.0)) - 1.0).abs();
    let (r, g, b) = match (h.rem_euclid(360.0) / 60.0).floor() as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

/// Modern macOS/visionOS Liquid Glass slider:
/// - Clean header row: crisp label + subtle monospace translucent value pill (scrubbable)
/// - Full-width 4.5px capsule track (accent glow fill or full-spectrum HSV rainbow for Hue)
/// - Glossy white circular thumb (14px -> 16px on hover/drag) with soft shadow & accent halo
#[allow(clippy::too_many_arguments)]
fn glass_slider(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    label: &str,
    value_text: &str,
    accent: Color32,
    text_col: Color32,
    is_rtl: bool,
    is_hue: bool,
) -> bool {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(0.0001);
    let mut changed = false;

    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::hover());

    // 1. Header row: Label + Value Pill
    let header_y = row_rect.min.y + 10.0;
    let pill_w = (value_text.chars().count() as f32 * 6.2 + 14.0).clamp(40.0, 66.0);
    let (lbl_pos, lbl_align, pill_cx) = if is_rtl {
        (
            Pos2::new(row_rect.max.x - 2.0, header_y),
            Align2::RIGHT_CENTER,
            row_rect.min.x + pill_w * 0.5 + 2.0,
        )
    } else {
        (
            Pos2::new(row_rect.min.x + 2.0, header_y),
            Align2::LEFT_CENTER,
            row_rect.max.x - pill_w * 0.5 - 2.0,
        )
    };
    ui.painter()
        .text(lbl_pos, lbl_align, label, FontId::proportional(11.3), text_col);

    let is_light_ui = text_col.r() < 120;
    let pill_rect = Rect::from_center_size(Pos2::new(pill_cx, header_y), Vec2::new(pill_w, 18.0));
    let pill_resp = ui.interact(pill_rect, ui.id().with(("gsl_val", label)), Sense::drag());
    if pill_resp.dragged() {
        let dx = pill_resp.drag_delta().x;
        if dx.abs() > 0.01 {
            *value = (*value + (dx / 120.0) * span).clamp(min, max);
            changed = true;
        }
    }
    let (pill_fill, pill_stroke, pill_txt) = if is_light_ui {
        (
            if pill_resp.hovered() || pill_resp.dragged() {
                Color32::from_rgba_unmultiplied(15, 23, 42, 20)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 10)
            },
            Color32::from_rgba_unmultiplied(15, 23, 42, 28),
            Color32::from_rgb(30, 41, 59),
        )
    } else {
        (
            if pill_resp.hovered() || pill_resp.dragged() {
                Color32::from_rgba_unmultiplied(255, 255, 255, 28)
            } else {
                Color32::from_rgba_unmultiplied(12, 16, 28, 165)
            },
            Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            Color32::from_rgba_unmultiplied(245, 247, 255, 235),
        )
    };
    ui.painter().rect_filled(pill_rect, CornerRadius::same(6), pill_fill);
    ui.painter().rect_stroke(
        pill_rect,
        CornerRadius::same(6),
        Stroke::new(0.8_f32, pill_stroke),
        StrokeKind::Inside,
    );
    ui.painter().text(
        pill_rect.center(),
        Align2::CENTER_CENTER,
        value_text,
        FontId::monospace(9.6),
        pill_txt,
    );

    // 2. Track & Thumb interaction
    let track_y = row_rect.min.y + 28.0;
    let pad_x = 8.0;
    let track_x0 = row_rect.min.x + pad_x;
    let track_x1 = (row_rect.max.x - pad_x).max(track_x0 + 20.0);
    let track_w = track_x1 - track_x0;
    let hit_rect = Rect::from_min_max(
        Pos2::new(row_rect.min.x, track_y - 9.0),
        Pos2::new(row_rect.max.x, track_y + 9.0),
    );
    let resp = ui.interact(hit_rect, ui.id().with(("gsl_trk", label)), Sense::click_and_drag());
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - track_x0) / track_w).clamp(0.0, 1.0);
            let next = (min + t * span).clamp(min, max);
            if (next - *value).abs() > 0.0001 {
                *value = next;
                changed = true;
            }
        }
    }

    let t = ((*value - min) / span).clamp(0.0, 1.0);
    let thumb_x = track_x0 + t * track_w;
    let rail_h = 4.6_f32;
    let rail_rect = Rect::from_min_max(
        Pos2::new(track_x0, track_y - rail_h * 0.5),
        Pos2::new(track_x1, track_y + rail_h * 0.5),
    );

    if is_hue {
        let segs = 36;
        let seg_w = track_w / segs as f32;
        for i in 0..segs {
            let x0 = track_x0 + i as f32 * seg_w;
            let x1 = (x0 + seg_w + 0.6).min(track_x1);
            let col = hsv_deg_to_color32((i as f32 / segs as f32) * 360.0);
            let cr = if i == 0 {
                CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 }
            } else if i == segs - 1 {
                CornerRadius { nw: 0, sw: 0, ne: 3, se: 3 }
            } else {
                CornerRadius::ZERO
            };
            ui.painter().rect_filled(
                Rect::from_min_max(Pos2::new(x0, rail_rect.min.y), Pos2::new(x1, rail_rect.max.y)),
                cr,
                col,
            );
        }
    } else {
        let track_bg = if is_light_ui {
            Color32::from_rgba_unmultiplied(15, 23, 42, 34)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 36)
        };
        ui.painter()
            .rect_filled(rail_rect, CornerRadius::same(3), track_bg);
        if thumb_x > track_x0 + 1.0 {
            let active_rect = Rect::from_min_max(
                rail_rect.min,
                Pos2::new(thumb_x, rail_rect.max.y),
            );
            ui.painter().rect_filled(
                active_rect.expand2(Vec2::new(0.0, 1.4)),
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 64),
            );
            ui.painter().rect_filled(
                active_rect,
                CornerRadius::same(3),
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 235),
            );
        }
    }

    // 3. Glossy Liquid Glass circular thumb
    let active_thumb = resp.hovered() || resp.dragged();
    let thumb_r = if active_thumb { 7.8_f32 } else { 6.8_f32 };
    let thumb_c = Pos2::new(thumb_x, track_y);
    let thumb_accent = if is_hue { hsv_deg_to_color32(*value) } else { accent };
    if active_thumb {
        ui.painter().circle_filled(
            thumb_c,
            thumb_r + 3.2,
            Color32::from_rgba_unmultiplied(thumb_accent.r(), thumb_accent.g(), thumb_accent.b(), 72),
        );
    }
    ui.painter().circle_filled(
        Pos2::new(thumb_c.x, thumb_c.y + 1.4),
        thumb_r,
        Color32::from_rgba_unmultiplied(0, 0, 0, 95),
    );
    ui.painter().circle_filled(thumb_c, thumb_r, Color32::from_rgb(248, 250, 255));
    ui.painter().circle_stroke(
        thumb_c,
        thumb_r,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 220)),
    );
    ui.painter().circle_filled(
        Pos2::new(thumb_c.x - thumb_r * 0.22, thumb_c.y - thumb_r * 0.24),
        thumb_r * 0.28,
        Color32::from_rgba_unmultiplied(255, 255, 255, 255),
    );

    ui.add_space(2.0);
    changed
}

fn draw_close_icon_btn(ui: &mut egui::Ui, text_col: Color32, is_light: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    let (fill, border, icon_col) = if is_light {
        (
            if resp.hovered() {
                Color32::from_rgba_unmultiplied(15, 23, 42, if pressed { 32 } else { 20 })
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 9)
            },
            Color32::from_rgba_unmultiplied(15, 23, 42, if resp.hovered() { 44 } else { 24 }),
            if resp.hovered() {
                Color32::from_rgb(15, 23, 42)
            } else {
                text_col
            },
        )
    } else {
        (
            if resp.hovered() {
                Color32::from_rgba_unmultiplied(255, 255, 255, if pressed { 42 } else { 28 })
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 12)
            },
            Color32::from_rgba_unmultiplied(255, 255, 255, if resp.hovered() { 52 } else { 24 }),
            if resp.hovered() {
                Color32::WHITE
            } else {
                text_col
            },
        )
    };
    ui.painter().circle_filled(rect.center(), 12.0, fill);
    ui.painter()
        .circle_stroke(rect.center(), 12.0, Stroke::new(0.8_f32, border));
    let c = rect.center();
    let d = 3.9;
    let stroke = Stroke::new(1.5_f32, icon_col);
    ui.painter().line_segment(
        [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
        stroke,
    );
    ui.painter().line_segment(
        [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
        stroke,
    );
    resp.clicked()
}

fn collapsible_row(
    ui: &mut egui::Ui,
    label: &str,
    open: bool,
    text_col: Color32,
    is_light: bool,
    is_rtl: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    if resp.hovered() {
        let hover_fill = if is_light {
            Color32::from_rgba_unmultiplied(15, 23, 42, 12)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 14)
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), hover_fill);
    }
    let (lbl_pos, lbl_align, chev_x) = if is_rtl {
        (
            Pos2::new(rect.max.x - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            rect.min.x + 12.0,
        )
    } else {
        (
            Pos2::new(rect.min.x + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            rect.max.x - 12.0,
        )
    };
    ui.painter()
        .text(lbl_pos, lbl_align, label, FontId::proportional(11.3), text_col);
    let cy = rect.center().y;
    let st = Stroke::new(1.4_f32, text_col);
    if open {
        ui.painter().line_segment(
            [Pos2::new(chev_x - 3.5, cy - 1.5), Pos2::new(chev_x, cy + 2.2)],
            st,
        );
        ui.painter().line_segment(
            [Pos2::new(chev_x, cy + 2.2), Pos2::new(chev_x + 3.5, cy - 1.5)],
            st,
        );
    } else if is_rtl {
        ui.painter().line_segment(
            [Pos2::new(chev_x + 2.0, cy - 3.5), Pos2::new(chev_x - 2.0, cy)],
            st,
        );
        ui.painter().line_segment(
            [Pos2::new(chev_x - 2.0, cy), Pos2::new(chev_x + 2.0, cy + 3.5)],
            st,
        );
    } else {
        ui.painter().line_segment(
            [Pos2::new(chev_x - 2.0, cy - 3.5), Pos2::new(chev_x + 2.0, cy)],
            st,
        );
        ui.painter().line_segment(
            [Pos2::new(chev_x + 2.0, cy), Pos2::new(chev_x - 2.0, cy + 3.5)],
            st,
        );
    }
    resp.clicked()
}

/// Uniform 11x11 optical-box sidebar icons with consistent 1.4px stroke weight.
fn draw_sidebar_vector_icon(painter: &egui::Painter, c: Pos2, tab: SettingsTab, col: Color32) {
    let st = Stroke::new(1.4_f32, col);
    match tab {
        SettingsTab::Appearance => {
            let pts = [
                Pos2::new(c.x, c.y - 5.2),
                Pos2::new(c.x + 5.2, c.y),
                Pos2::new(c.x, c.y + 5.2),
                Pos2::new(c.x - 5.2, c.y),
            ];
            painter.line_segment([pts[0], pts[1]], st);
            painter.line_segment([pts[1], pts[2]], st);
            painter.line_segment([pts[2], pts[3]], st);
            painter.line_segment([pts[3], pts[0]], st);
            painter.circle_filled(c, 1.3, col);
        }
        SettingsTab::Display => {
            let screen = Rect::from_center_size(Pos2::new(c.x, c.y - 1.1), Vec2::new(10.8, 7.4));
            painter.rect_stroke(screen, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(c.x - 3.0, c.y + 4.8), Pos2::new(c.x + 3.0, c.y + 4.8)],
                st,
            );
        }
        SettingsTab::Controls => {
            let body = Rect::from_center_size(c, Vec2::new(11.0, 7.4));
            painter.rect_stroke(body, CornerRadius::same(3), st, StrokeKind::Middle);
            painter.line_segment([Pos2::new(c.x - 3.6, c.y), Pos2::new(c.x - 1.2, c.y)], st);
            painter.line_segment(
                [Pos2::new(c.x - 2.4, c.y - 1.2), Pos2::new(c.x - 2.4, c.y + 1.2)],
                st,
            );
            painter.circle_filled(Pos2::new(c.x + 2.1, c.y - 1.0), 0.95, col);
            painter.circle_filled(Pos2::new(c.x + 3.5, c.y + 1.0), 0.95, col);
        }
        SettingsTab::Library => {
            // Crisp 2x2 rounded-square grid matching the exact 11x11 optical weight of sibling icons.
            let cell = Vec2::splat(4.2);
            let off = 2.9;
            for (dx, dy) in [(-off, -off), (off, -off), (-off, off), (off, off)] {
                let r = Rect::from_center_size(Pos2::new(c.x + dx, c.y + dy), cell);
                painter.rect_stroke(r, CornerRadius::same(1), st, StrokeKind::Middle);
            }
        }
        SettingsTab::Discord => {
            // Crisp headset silhouette matching the 11x11 optical weight of sibling icons.
            painter.circle_stroke(Pos2::new(c.x, c.y - 0.6), 4.4, st);
            let ear_l = Rect::from_center_size(Pos2::new(c.x - 4.4, c.y + 1.1), Vec2::new(2.2, 4.2));
            let ear_r = Rect::from_center_size(Pos2::new(c.x + 4.4, c.y + 1.1), Vec2::new(2.2, 4.2));
            painter.rect_filled(ear_l, CornerRadius::same(1), col);
            painter.rect_filled(ear_r, CornerRadius::same(1), col);
            painter.line_segment(
                [Pos2::new(c.x + 3.8, c.y + 3.0), Pos2::new(c.x + 0.6, c.y + 4.4)],
                st,
            );
        }
        SettingsTab::About => {
            painter.circle_stroke(c, 5.2, st);
            painter.circle_filled(Pos2::new(c.x, c.y - 2.1), 0.95, col);
            painter.line_segment([Pos2::new(c.x, c.y - 0.1), Pos2::new(c.x, c.y + 2.9)], st);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sidebar_tab_btn(
    ui: &mut egui::Ui,
    tab: SettingsTab,
    label: &str,
    active: bool,
    show_badge_dot: bool,
    accent: Color32,
    text_col: Color32,
    muted_col: Color32,
    is_light: bool,
    is_rtl: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
    let hov_t = ui.ctx().animate_bool_with_time(resp.id.with("sb_hov"), resp.hovered(), 0.12);
    let act_t = ui.ctx().animate_bool_with_time(resp.id.with("sb_act"), active, 0.15);
    let (fill, stroke, col) = if is_light {
        if act_t > 0.02 {
            (
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), (32.0 * act_t) as u8),
                Some(Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), (76.0 * act_t) as u8)),
                Color32::from_rgb(15, 23, 42),
            )
        } else if hov_t > 0.02 {
            (
                Color32::from_rgba_unmultiplied(15, 23, 42, (16.0 * hov_t) as u8),
                None,
                text_col,
            )
        } else {
            (Color32::TRANSPARENT, None, muted_col)
        }
    } else if act_t > 0.02 {
        (
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), (32.0 * act_t) as u8),
            Some(Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), (82.0 * act_t) as u8)),
            Color32::WHITE,
        )
    } else if hov_t > 0.02 {
        (
            Color32::from_rgba_unmultiplied(38, 48, 68, (118.0 * hov_t) as u8),
            None,
            text_col,
        )
    } else {
        (Color32::TRANSPARENT, None, muted_col)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
    if let Some(sc) = stroke {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(0.8_f32, sc),
            StrokeKind::Inside,
        );
    }
    if act_t > 0.04 {
        // Sleek animated glowing vertical side accent indicator pill (mirrored cleanly on RTL)
        let sx = if is_rtl { rect.right() - 2.6 } else { rect.left() + 2.6 };
        let sh = 6.0 + 10.0 * act_t;
        ui.painter().rect_filled(
            Rect::from_center_size(Pos2::new(sx, rect.center().y), Vec2::new(2.8, sh)),
            CornerRadius::same(2),
            accent.gamma_multiply(act_t),
        );
    }
    let (icon_center, text_pos, align) = if is_rtl {
        (
            Pos2::new(rect.max.x - 16.0, rect.center().y),
            Pos2::new(rect.max.x - 30.0, rect.center().y),
            Align2::RIGHT_CENTER,
        )
    } else {
        (
            Pos2::new(rect.min.x + 16.0, rect.center().y),
            Pos2::new(rect.min.x + 30.0, rect.center().y),
            Align2::LEFT_CENTER,
        )
    };
    draw_sidebar_vector_icon(ui.painter(), icon_center, tab, if active { accent } else { col });
    ui.painter()
        .text(text_pos, align, label, FontId::proportional(11.6), col);
    if show_badge_dot {
        let dot_x = if is_rtl {
            rect.min.x + 12.0
        } else {
            rect.max.x - 12.0
        };
        let dot_c = Pos2::new(dot_x, rect.center().y);
        ui.painter()
            .circle_filled(dot_c, 5.2, Color32::from_rgba_unmultiplied(56, 189, 248, 60));
        ui.painter()
            .circle_filled(dot_c, 3.0, Color32::from_rgb(56, 189, 248));
    }
    resp.clicked()
}

fn pill_toggle(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: &str,
    accent: Color32,
    text_col: Color32,
    is_rtl: bool,
) -> bool {
    let is_light_ui = text_col.r() < 120;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    if resp.hovered() {
        let hover_fill = if is_light_ui {
            Color32::from_rgba_unmultiplied(15, 23, 42, 10)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 11)
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), hover_fill);
    }
    let mut changed = false;
    if resp.clicked() {
        *value = !*value;
        changed = true;
    }
    let t = ui.ctx().animate_bool_with_time(resp.id.with("pt_on"), *value, 0.16);

    let sw_rect = if is_rtl {
        Rect::from_center_size(Pos2::new(rect.min.x + 22.0, rect.center().y), Vec2::new(36.0, 20.0))
    } else {
        Rect::from_center_size(Pos2::new(rect.max.x - 22.0, rect.center().y), Vec2::new(36.0, 20.0))
    };

    if t > 0.02 {
        ui.painter().rect_filled(
            sw_rect.expand(1.8),
            CornerRadius::same(12),
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), (42.0 * t) as u8),
        );
    }
    let off_col = if is_light_ui { [152.0_f32, 166.0, 186.0, 190.0] } else { [34.0, 44.0, 62.0, 210.0] };
    let on_col = [accent.r() as f32, accent.g() as f32, accent.b() as f32, 228.0];
    let track_fill = Color32::from_rgba_unmultiplied(
        (off_col[0] + (on_col[0] - off_col[0]) * t).round() as u8,
        (off_col[1] + (on_col[1] - off_col[1]) * t).round() as u8,
        (off_col[2] + (on_col[2] - off_col[2]) * t).round() as u8,
        (off_col[3] + (on_col[3] - off_col[3]) * t).round() as u8,
    );
    let track_stroke = if *value {
        Color32::from_rgba_unmultiplied(255, 255, 255, 62)
    } else if is_light_ui {
        Color32::from_rgba_unmultiplied(15, 23, 42, 28)
    } else {
        Color32::from_rgba_unmultiplied(180, 202, 238, 34)
    };
    ui.painter()
        .rect_filled(sw_rect, CornerRadius::same(10), track_fill);
    ui.painter().rect_stroke(
        sw_rect,
        CornerRadius::same(10),
        Stroke::new(0.8_f32, track_stroke),
        StrokeKind::Inside,
    );
    let knob_x = (sw_rect.min.x + 10.0) + ((sw_rect.max.x - 10.0) - (sw_rect.min.x + 10.0)) * t;
    let kc = Pos2::new(knob_x, sw_rect.center().y);
    ui.painter().circle_filled(
        Pos2::new(kc.x, kc.y + 1.0),
        7.0,
        Color32::from_rgba_unmultiplied(0, 0, 0, 68),
    );
    ui.painter().circle_filled(kc, 7.0, Color32::from_rgb(244, 247, 252));
    ui.painter().circle_filled(
        Pos2::new(kc.x - 1.6, kc.y - 1.8),
        1.9,
        Color32::from_rgba_unmultiplied(255, 255, 255, 235),
    );

    let (lbl_pos, lbl_align) = if is_rtl {
        (Pos2::new(rect.max.x - 6.0, rect.center().y), Align2::RIGHT_CENTER)
    } else {
        (Pos2::new(rect.min.x + 6.0, rect.center().y), Align2::LEFT_CENTER)
    };
    ui.painter()
        .text(lbl_pos, lbl_align, label, FontId::proportional(11.3), text_col);
    changed
}

fn dock_edge_card(
    ui: &mut egui::Ui,
    label: &str,
    edge: DockEdge,
    active: bool,
    accent: Color32,
    width: f32,
    is_light: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 54.0), Sense::click());
    let (fill, border) = if is_light {
        if active {
            (
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 30),
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 210),
            )
        } else if resp.hovered() {
            (
                Color32::from_rgba_unmultiplied(154, 168, 190, 190),
                Color32::from_rgba_unmultiplied(15, 23, 42, 48),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(166, 180, 200, 156),
                Color32::from_rgba_unmultiplied(15, 23, 42, 28),
            )
        }
    } else if active {
        (
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36),
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 196),
        )
    } else if resp.hovered() {
        (
            Color32::from_rgba_unmultiplied(38, 48, 68, 196),
            Color32::from_rgba_unmultiplied(190, 212, 245, 56),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(22, 29, 43, 178),
            Color32::from_rgba_unmultiplied(180, 202, 238, 28),
        )
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(if active { 1.3_f32 } else { 0.8_f32 }, border),
        StrokeKind::Inside,
    );

    let mon = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.min.y + 20.0),
        Vec2::new(40.0, 24.0),
    );
    ui.painter().rect_filled(
        mon,
        CornerRadius::same(4),
        if is_light {
            Color32::from_rgba_unmultiplied(15, 23, 42, 16)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, 72)
        },
    );
    let mon_stroke = if is_light {
        Color32::from_rgba_unmultiplied(15, 23, 42, 95)
    } else {
        Color32::from_rgba_unmultiplied(220, 232, 255, 95)
    };
    ui.painter().rect_stroke(
        mon,
        CornerRadius::same(4),
        Stroke::new(0.9_f32, mon_stroke),
        StrokeKind::Inside,
    );
    let bar_col = if active {
        accent
    } else if is_light {
        Color32::from_rgba_unmultiplied(71, 85, 105, 180)
    } else {
        Color32::from_rgba_unmultiplied(210, 224, 248, 160)
    };
    let bar = match edge {
        DockEdge::Bottom => Rect::from_center_size(
            Pos2::new(mon.center().x, mon.max.y - 4.0),
            Vec2::new(22.0, 3.2),
        ),
        DockEdge::Left => Rect::from_center_size(
            Pos2::new(mon.min.x + 4.0, mon.center().y),
            Vec2::new(3.2, 14.0),
        ),
        DockEdge::Right => Rect::from_center_size(
            Pos2::new(mon.max.x - 4.0, mon.center().y),
            Vec2::new(3.2, 14.0),
        ),
    };
    ui.painter().rect_filled(bar, CornerRadius::same(2), bar_col);

    let lbl_col = if is_light {
        if active {
            accent
        } else {
            Color32::from_rgb(51, 65, 85)
        }
    } else if active {
        Color32::WHITE
    } else {
        Color32::from_rgb(190, 206, 234)
    };
    ui.painter().text(
        Pos2::new(rect.center().x, rect.max.y - 10.5),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.4),
        lbl_col,
    );
    resp.clicked()
}

fn draw_mini_glass_preview(
    ui: &mut egui::Ui,
    cfg: &crate::storage::AppConfig,
    time: f32,
    theme_label: &str,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
    let is_frost = cfg.glass_theme == GlassTheme::Frost;
    let a = (82.0 + cfg.glass_tint * 138.0).clamp(72.0, 226.0) as u8;
    if cfg.glass_theme.is_flowing() {
        let (c1, c2, c3) = match cfg.glass_theme {
            GlassTheme::Aurora => ([0.14_f32, 0.88, 0.78], [0.36, 0.56, 1.00], [0.82, 0.38, 0.98]),
            GlassTheme::Nebula => ([0.58, 0.24, 0.98], [0.94, 0.30, 0.70], [0.24, 0.62, 1.00]),
            GlassTheme::Sunset => ([1.00, 0.48, 0.26], [0.96, 0.28, 0.52], [0.58, 0.26, 0.86]),
            GlassTheme::Oceanic => ([0.06, 0.66, 0.92], [0.14, 0.86, 0.74], [0.20, 0.38, 0.90]),
            _ => ([0.98, 0.54, 0.74], [0.74, 0.56, 0.98], [1.00, 0.70, 0.62]),
        };
        let segs = 28usize;
        let seg_w = rect.width() / segs as f32;
        for i in 0..segs {
            let u = i as f32 / (segs - 1) as f32;
            let ph = u * 3.8 + time * 0.95;
            let w1 = 0.5 + 0.5 * ph.sin();
            let w2 = 0.5 + 0.5 * (ph + 2.094).sin();
            let w3 = 0.5 + 0.5 * (ph + 4.188).sin();
            let s = (w1 + w2 + w3).max(0.001);
            let col = Color32::from_rgba_unmultiplied(
                (((c1[0] * w1 + c2[0] * w2 + c3[0] * w3) / s).clamp(0.0, 1.0) * 255.0) as u8,
                (((c1[1] * w1 + c2[1] * w2 + c3[1] * w3) / s).clamp(0.0, 1.0) * 255.0) as u8,
                (((c1[2] * w1 + c2[2] * w2 + c3[2] * w3) / s).clamp(0.0, 1.0) * 255.0) as u8,
                a,
            );
            let cr = if i == 0 {
                CornerRadius { nw: 12, sw: 12, ne: 0, se: 0 }
            } else if i == segs - 1 {
                CornerRadius { nw: 0, sw: 0, ne: 12, se: 12 }
            } else {
                CornerRadius::ZERO
            };
            let sr = Rect::from_min_max(
                Pos2::new(rect.left() + i as f32 * seg_w, rect.top()),
                Pos2::new((rect.left() + (i + 1) as f32 * seg_w + 0.6).min(rect.right()), rect.bottom()),
            );
            ui.painter().rect_filled(sr, cr, col);
        }
        // Darken center subtly so the label pops crisply over flowing colors
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(12),
            Color32::from_rgba_unmultiplied(10, 14, 24, 96),
        );
    } else {
        let rgb = cfg.glass_theme.rgb(cfg.glass_custom_hue);
        let fill = Color32::from_rgba_unmultiplied(
            (rgb[0] * 255.0) as u8,
            (rgb[1] * 255.0) as u8,
            (rgb[2] * 255.0) as u8,
            a,
        );
        ui.painter().rect_filled(rect, CornerRadius::same(12), fill);
    }
    let rim_col = if is_frost {
        Color32::from_rgba_unmultiplied(15, 23, 42, 46)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, (64.0 + cfg.glass_frost * 90.0) as u8)
    };
    let txt_col = if is_frost {
        Color32::from_rgb(15, 23, 42)
    } else {
        Color32::WHITE
    };
    ui.painter().line_segment(
        [
            Pos2::new(rect.left() + 14.0, rect.top() + 1.0),
            Pos2::new(rect.right() - 14.0, rect.top() + 1.0),
        ],
        Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(220, 232, 248, if is_frost { 96 } else { 115 })),
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(0.9_f32, rim_col),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        format!(
            "{theme_label}  •  Tint {:.0}%  •  Frost {:.0}%",
            cfg.glass_tint * 100.0,
            cfg.glass_frost * 100.0
        ),
        FontId::proportional(10.6),
        txt_col,
    );
}
