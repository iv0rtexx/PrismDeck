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
    apply_stream_visibility, focus_window, open_data_folder, open_releases_page,
    rebind_global_hotkey, set_autostart_enabled,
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
            style.text = Color32::from_rgb(245, 247, 250);
            style.title_accent = Color32::from_rgba_unmultiplied(255, 255, 255, 184);
            style.muted = Color32::from_rgba_unmultiplied(255, 255, 255, 148);
        }

        let accent_rgb_f = self.config.glass_theme.rgb(self.config.glass_custom_hue);
        let accent_col = if self.config.glass_theme == GlassTheme::Adaptive {
            Color32::from_rgb(56, 189, 248)
        } else {
            Color32::from_rgb(
                (accent_rgb_f[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (accent_rgb_f[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (accent_rgb_f[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            )
        };

        let total_w = match self.dock_edge {
            DockEdge::Bottom => (vp_w - 36.0).clamp(420.0, 504.0),
            DockEdge::Left | DockEdge::Right => (vp_w - 110.0).clamp(320.0, 430.0),
        };
        let sidebar_w = if total_w >= 450.0 { 160.0 } else { 128.0 };
        let content_w = (total_w - sidebar_w - 18.0).max(170.0);
        let max_body_h = match self.dock_edge {
            DockEdge::Bottom => (base_anchor.y - 44.0).clamp(210.0, 310.0),
            DockEdge::Left | DockEdge::Right => (vp_h - 80.0).clamp(240.0, 370.0),
        };
        let local_ptr = ctx.input(|i| i.pointer.hover_pos());

        let area_resp = egui::Area::new(egui::Id::new("prismdeck_dock_menu"))
            .pivot(pivot)
            .fixed_pos(anchor)
            .constrain_to(constrain)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.multiply_opacity(eased);
                ui.visuals_mut().override_text_color = Some(style.text);
                ui.visuals_mut().widgets.inactive.fg_stroke.color = style.text;
                ui.visuals_mut().widgets.hovered.fg_stroke.color = Color32::WHITE;
                ui.visuals_mut().widgets.active.fg_stroke.color = Color32::WHITE;

                let bg_idx = ui.painter().add(egui::Shape::Noop);
                let is_frost = self.config.glass_theme == GlassTheme::Frost;
                let panel_veil = if is_frost {
                    Color32::from_rgba_unmultiplied(245, 248, 255, 130)
                } else {
                    Color32::from_rgba_unmultiplied(12, 16, 26, 118)
                };
                let panel_rim = if is_frost {
                    Color32::from_rgba_unmultiplied(15, 23, 42, 34)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 36)
                };

                let frame_resp = Frame::new()
                    .fill(panel_veil)
                    .stroke(Stroke::new(1.0_f32, panel_rim))
                    .corner_radius(CornerRadius::same(20))
                    .inner_margin(Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        ui.set_width(total_w);

                        self.draw_settings_top_bar(ui, ctx, lang, &style, &mut act);
                        glass_divider(ui);

                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if is_rtl {
                                ui.vertical(|ui| {
                                    ui.set_width(content_w);
                                    self.draw_settings_content(
                                        ui, ctx, lang, is_rtl, &style, accent_col, max_body_h,
                                        recording_pad, &mut act,
                                    );
                                });
                                draw_vertical_glass_divider(ui, 212.0_f32.min(max_body_h));
                                ui.vertical(|ui| {
                                    ui.set_width(sidebar_w);
                                    self.draw_settings_sidebar(
                                        ui, ctx, lang, is_rtl, &style, accent_col, &mut act,
                                    );
                                });
                            } else {
                                ui.vertical(|ui| {
                                    ui.set_width(sidebar_w);
                                    self.draw_settings_sidebar(
                                        ui, ctx, lang, is_rtl, &style, accent_col, &mut act,
                                    );
                                });
                                draw_vertical_glass_divider(ui, 212.0_f32.min(max_body_h));
                                ui.vertical(|ui| {
                                    ui.set_width(content_w);
                                    self.draw_settings_content(
                                        ui, ctx, lang, is_rtl, &style, accent_col, max_body_h,
                                        recording_pad, &mut act,
                                    );
                                });
                            }
                        });
                    });

                let panel_rect = frame_resp.response.rect;
                let has_shader = self
                    .glass_renderer
                    .lock()
                    .map(|g| g.is_some())
                    .unwrap_or(false);
                if has_shader {
                    let cb = self.build_glass_pill_callback(
                        panel_rect,
                        20.0,
                        eased * self.opacity,
                        local_ptr,
                    );
                    ui.painter().set(bg_idx, egui::Shape::Callback(cb));
                } else {
                    ui.painter().set(
                        bg_idx,
                        egui::Shape::rect_filled(
                            panel_rect,
                            CornerRadius::same(24),
                            Color32::from_rgba_unmultiplied(16, 20, 34, (220.0 * eased) as u8),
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
        ctx: &Context,
        lang: Language,
        style: &GlassMenuStyle,
        act: &mut PanelActions,
    ) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                egui::RichText::new("PrismDeck")
                    .strong()
                    .size(14.0)
                    .color(style.text),
            );
            Frame::new()
                .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 20))
                .stroke(Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 36),
                ))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .size(9.5)
                            .color(style.title_accent),
                    );
                });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if draw_close_icon_btn(ui, style.text) {
                    act.clicked_inside = true;
                    act.keep_open = false;
                }
                let det_n = self.pending_detected_games.len();
                if det_n > 0
                    && side_chip(
                        ui,
                        &tr(lang, &format!("+{det_n} New"), &format!("+{det_n} جديد")),
                        true,
                        60.0,
                    )
                {
                    self.open_detected_games_picker(ctx);
                    act.clicked_inside = true;
                    act.instant_close = true;
                    act.keep_open = false;
                }
                let broken_n = self.broken_entry_ids.len();
                if broken_n > 0 {
                    Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(248, 113, 113, 42))
                        .stroke(Stroke::new(
                            1.0_f32,
                            Color32::from_rgba_unmultiplied(248, 113, 113, 150),
                        ))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(tr(
                                    lang,
                                    &format!("{broken_n} Missing"),
                                    &format!("{broken_n} مفقودة"),
                                ))
                                .size(9.5)
                                .color(Color32::from_rgb(254, 202, 202)),
                            );
                        });
                }
            });
        });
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
        let (te, cleared) = glass_text_input(
            ui,
            &mut self.settings_search,
            &tr(lang, "Search settings...", "بحث في الإعدادات..."),
            ui.available_width(),
            style.text,
            style.muted,
            false,
            true,
        );
        if te.clicked() || te.changed() || cleared {
            act.clicked_inside = true;
        }
        ui.add_space(6.0);

        let tabs = [
            (SettingsTab::Appearance, "Appearance", "المظهر"),
            (SettingsTab::Display, "Display", "الشاشة"),
            (SettingsTab::Controls, "Controls", "التحكم"),
            (SettingsTab::Library, "Library", "المكتبة"),
            (SettingsTab::About, "About & Stats", "حول والإحصائيات"),
        ];

        for (tab, en, ar) in tabs {
            let active = self.settings_search.trim().is_empty() && self.settings_tab == tab;
            if sidebar_tab_btn(
                ui,
                tab,
                &tr(lang, en, ar),
                active,
                accent_col,
                style.text,
                style.muted,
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
        act: &mut PanelActions,
    ) {
        egui::ScrollArea::vertical()
            .id_salt("settings_body_scroll")
            .max_height(max_body_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let q = self.settings_search.trim().to_ascii_lowercase();
                ui.add_space(3.0);
                if !q.is_empty() {
                    self.draw_settings_search_results(
                        ui, ctx, &q, lang, is_rtl, style, accent_col, recording_pad, act,
                    );
                    ui.add_space(12.0);
                    return;
                }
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
                    SettingsTab::About => {
                        self.draw_tab_about(ui, ctx, lang, is_rtl, style, act);
                    }
                }
                ui.add_space(12.0);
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
        let cur_label = self.config.glass_theme.label_for(lang);
        let elapsed = self.app_start.elapsed().as_secs_f32();
        glass_card(ui, style, &tr(lang, "Liquid Glass Theme", "سمة الزجاج السائل"), is_rtl, |ui| {
            draw_mini_glass_preview(ui, &self.config, elapsed, &cur_label);
            ui.add_space(6.0);

            let presets = [
                GlassTheme::Adaptive,
                GlassTheme::Aurora,
                GlassTheme::Prism,
                GlassTheme::Violet,
                GlassTheme::Rose,
                GlassTheme::Emerald,
                GlassTheme::Amber,
                GlassTheme::Frost,
            ];
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for preset in presets {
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

            let mut op = self.config.appearance.glass_opacity;
            let op_txt = format!("{:.0}%", op * 100.0);
            if glass_slider(
                ui,
                &mut op,
                0.35..=1.0,
                &tr(lang, "Opacity", "الشفافية"),
                &op_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                self.config.appearance.glass_opacity = op;
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }

            let mut rim_glow = self.config.appearance.rim_glow_intensity;
            let rim_glow_txt = format!("{rim_glow:.2}");
            if glass_slider(
                ui,
                &mut rim_glow,
                0.0..=2.0,
                &tr(lang, "Rim Glow", "توهّج الحافة"),
                &rim_glow_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                self.config.appearance.rim_glow_intensity = rim_glow;
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }

            let mut rim_bw = self.config.appearance.rim_border_thickness;
            let rim_bw_txt = format!("{rim_bw:.1} px");
            if glass_slider(
                ui,
                &mut rim_bw,
                0.0..=3.0,
                &tr(lang, "Border Width", "سُمك الإطار"),
                &rim_bw_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                self.config.appearance.rim_border_thickness = rim_bw;
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }

            let mut shadow = self.config.appearance.shadow_strength;
            let shadow_txt = format!("{shadow:.2}");
            if glass_slider(
                ui,
                &mut shadow,
                0.0..=2.0,
                &tr(lang, "Shadow", "الظل"),
                &shadow_txt,
                accent_col,
                style.text,
                is_rtl,
                false,
            ) {
                self.config.appearance.shadow_strength = shadow;
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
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
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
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
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                } else if te2.clicked() {
                    act.clicked_inside = true;
                }
            });
        });

        ui.add_space(6.0);
        glass_card(
            ui,
            style,
            &tr(lang, "Scroll & Switch Animation", "حركة التمرير والتبديل"),
            is_rtl,
            |ui| {
                let gap = 5.0;
                let chip_w = ((ui.available_width() - gap) * 0.5).max(74.0);
                for pair in ScrollAnimStyle::ALL.chunks(2) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        let w = if pair.len() == 1 { ui.available_width() } else { chip_w };
                        for &st in pair {
                            if side_chip(
                                ui,
                                &st.label(lang),
                                self.config.appearance.scroll_anim == st,
                                w,
                            ) {
                                self.config.appearance.scroll_anim = st;
                                let _ = save_config(&self.config);
                                act.clicked_inside = true;
                                ctx.request_repaint();
                            }
                        }
                    });
                    ui.add_space(3.0);
                }
            },
        );

        ui.add_space(6.0);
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
        glass_card(ui, style, &tr(lang, "Accent & Typography", "اللون المميّز والنصوص"), is_rtl, |ui| {
            let half_w = ((ui.available_width() - 6.0) * 0.5).max(80.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (te1, c1) = glass_hex_input(
                    ui,
                    &mut self.config.appearance.accent_hex,
                    &tr(lang, "Accent #RRGGBB", "تمييز #RRGGBB"),
                    half_w,
                    style.text,
                    style.muted,
                    accent_col,
                );
                if te1.changed() || c1 {
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                } else if te1.clicked() {
                    act.clicked_inside = true;
                }
                let (te2, c2) = glass_hex_input(
                    ui,
                    &mut self.config.appearance.label_color_hex,
                    &tr(lang, "Label #RRGGBB", "نص #RRGGBB"),
                    half_w,
                    style.text,
                    style.muted,
                    Color32::from_rgb(245, 247, 250),
                );
                if te2.changed() || c2 {
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                } else if te2.clicked() {
                    act.clicked_inside = true;
                }
            });
            ui.add_space(4.0);
            let mut changed = false;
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
            ui.add_space(4.0);
            if side_chip(
                ui,
                &tr(lang, "Reset Appearance to Defaults", "استعادة المظهر الافتراضي"),
                false,
                ui.available_width(),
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
                ) {
                    act.switch_edge = Some(DockEdge::Right);
                    act.clicked_inside = true;
                }
            });
            ui.add_space(5.0);
            let btn_w = ui.available_width();
            if side_chip(ui, &tr(lang, "Center Dock", "توسيط الشريط"), false, btn_w) {
                self.center_dock(ctx);
                act.clicked_inside = true;
            }
        });

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "Glass Presets", "الإعدادات المحفوظة"), is_rtl, |ui| {
            let input_w = (ui.available_width() - 62.0).max(90.0);
            ui.horizontal(|ui| {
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
                        let bw = (ui.available_width() - 28.0).max(80.0);
                        if side_chip(ui, &p.name, false, bw) {
                            apply_idx = Some(i);
                            act.clicked_inside = true;
                        }
                        if side_chip(ui, "x", false, 22.0) {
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
        glass_card(ui, style, &tr(lang, "Visibility & Startup", "الظهور والتشغيل"), is_rtl, |ui| {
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
                if let Ok(mut s) = self.shared.lock() {
                    s.auto_hide_edge = auto_hide;
                }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
            let mut dwm_glass = self.config.native_dwm_backdrop;
            if pill_toggle(
                ui,
                &mut dwm_glass,
                &tr(
                    lang,
                    "Real-Time Native Glass (DWM Acrylic)",
                    "زجاج فوري أصلي (DWM Acrylic)",
                ),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.native_dwm_backdrop = dwm_glass;
                crate::win_utils::apply_native_dwm_backdrop(
                    self.hwnd_raw.load(Ordering::Relaxed),
                    dwm_glass,
                );
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
            if self.config.auto_hide_edge {
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(tr(
                        lang,
                        "Hover the anchored screen edge to reveal (10 Hz check, ~0% GPU while hidden).",
                        "مرّر المؤشر عند حافة الشاشة لإظهار الشريط (فحص خفيف 10Hz، ~0% GPU عند الإخفاء).",
                    ))
                    .size(9.3)
                    .color(style.muted),
                );
            }
        });

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "Game Sort Order", "ترتيب الألعاب"), is_rtl, |ui| {
            let gap = 5.0;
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
                ui.add_space(3.0);
            }
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    "Tip: Press Tab / Ctrl+1..9 on the dock to switch collections.",
                    "تلميح: اضغط Tab أو Ctrl+1..9 للتبديل بين التصنيفات.",
                ))
                .size(9.5)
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
                if side_chip(ui, "العربية", lang == Language::Ar, w) {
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
            ui.add_space(4.0);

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
                if side_chip(ui, &tr(lang, "Default", "افتراضي"), false, w) {
                    let def = HotkeyConfig::default();
                    self.config.hotkey = def;
                    rebind_global_hotkey(def);
                    self.recording_hotkey = false;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                }
            });
        });

        ui.add_space(6.0);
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
            align_label(ui, is_rtl, egui::RichText::new(status_txt).size(10.5).color(style.muted));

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
            ui.add_space(4.0);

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
                if side_chip(ui, &tr(lang, "Default", "افتراضي"), false, w) {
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
                    .size(9.5)
                    .color(style.muted),
            );
        });

        ui.add_space(6.0);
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
                    .size(9.5)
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
        glass_card(ui, style, &tr(lang, "Games & Scanner", "الألعاب والفحص"), is_rtl, |ui| {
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
            ui.add_space(5.0);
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
                if side_chip(ui, &tr(lang, "Scan PC", "فحص الجهاز"), false, w) {
                    self.run_library_scan(ctx);
                    act.clicked_inside = true;
                    act.instant_close = true;
                    act.keep_open = false;
                }
            });
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if side_chip(ui, &tr(lang, "+ Folder", "+ مجلد"), false, w) {
                    self.pending_browse_folder = true;
                    act.clicked_inside = true;
                    act.instant_close = true;
                    act.keep_open = false;
                }
                if side_chip(ui, &tr(lang, "Auto-Tag", "تصنيف تلقائي"), false, w) {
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
                            tr(lang, "Path or URL invalid / already pinned", "المسار أو الرابط غير صالح أو مثبّت مسبقاً")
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
                if side_chip(ui, &tr(lang, "+ Separator", "+ فاصل"), false, 82.0) {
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
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if side_chip(ui, &tr(lang, "Check Paths", "فحص المسارات"), false, w) {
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
                if side_chip(ui, &tr(lang, "Import Nexus...", "استيراد Nexus..."), false, w) {
                    self.run_nexus_import(ctx);
                    act.clicked_inside = true;
                    act.instant_close = true;
                    act.keep_open = false;
                }
            });
        });

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "SteamGridDB (Opt-In)", "SteamGridDB (اختياري)"), is_rtl, |ui| {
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
                    if side_chip(ui, &tr(lang, "Clear", "مسح"), false, w) {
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
                .size(9.5)
                .color(style.muted),
            );
        });

        ui.add_space(5.0);
        glass_card(ui, style, &tr(lang, "Discord Rich Presence", "حالة Discord"), is_rtl, |ui| {
            let mut rpc = self.config.discord_rpc_enabled;
            if pill_toggle(
                ui,
                &mut rpc,
                &tr(lang, "Discord Rich Presence (Local IPC)", "حالة Discord (محلي IPC)"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.discord_rpc_enabled = rpc;
                if let Ok(mut s) = self.shared.lock() {
                    s.discord_rpc_enabled = rpc;
                }
                if !rpc {
                    crate::discord_ipc::clear_activity_async();
                }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    "100% local Named Pipe to desktop Discord. Zero internet calls.",
                    "اتصال محلي 100% مع Discord دون أي اتصال بالإنترنت.",
                ))
                .size(9.5)
                .color(style.muted),
            );
            ui.add_space(5.0);
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    "Discord Application ID",
                    "معرّف تطبيق Discord",
                ))
                .size(10.2)
                .color(style.title_accent),
            );
            let id_valid = crate::discord_ipc::validate_discord_app_id(&self.discord_app_id_buf).is_ok();
            let (te_id, _) = glass_text_input(
                ui,
                &mut self.discord_app_id_buf,
                crate::discord_ipc::DEFAULT_DISCORD_CLIENT_ID,
                ui.available_width(),
                style.text,
                style.muted,
                false,
                false,
            );
            if te_id.clicked() || te_id.changed() {
                act.clicked_inside = true;
            }
            if !id_valid {
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(tr(
                        lang,
                        "Enter a 17-20 digit numeric Discord Snowflake ID.",
                        "أدخل معرّف Discord رقمياً مكوّناً من 17 إلى 20 رقماً.",
                    ))
                    .size(9.2)
                    .color(Color32::from_rgb(248, 113, 113)),
                );
            }
            ui.add_space(4.0);
            let id_gap = 6.0;
            let id_w = ((ui.available_width() - id_gap) * 0.5).max(66.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = id_gap;
                if side_chip(ui, &tr(lang, "Save ID", "حفظ المعرّف"), id_valid, id_w) && id_valid {
                    if let Ok(clean) = crate::discord_ipc::validate_discord_app_id(&self.discord_app_id_buf) {
                        self.discord_app_id_buf = clean.clone();
                        self.config.discord_client_id = clean.clone();
                        let _ = save_config(&self.config);
                        crate::discord_ipc::set_client_id_async(clean);
                        self.toast = Some((
                            tr(lang, "Discord App ID updated", "تم تحديث معرّف تطبيق Discord"),
                            Instant::now(),
                        ));
                    }
                    act.clicked_inside = true;
                }
                if side_chip(ui, &tr(lang, "Reset to Default", "استعادة الافتراضي"), false, id_w) {
                    let def = crate::discord_ipc::DEFAULT_DISCORD_CLIENT_ID.to_string();
                    self.discord_app_id_buf = def.clone();
                    self.config.discord_client_id = def.clone();
                    let _ = save_config(&self.config);
                    crate::discord_ipc::set_client_id_async(def);
                    self.toast = Some((
                        tr(lang, "Discord App ID reset to default", "تمت استعادة معرّف Discord الافتراضي"),
                        Instant::now(),
                    ));
                    act.clicked_inside = true;
                }
            });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_about(
        &mut self,
        ui: &mut egui::Ui,
        _ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        act: &mut PanelActions,
    ) {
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
        let total_secs: u64 = self.config.entries.iter().map(|e| e.total_play_secs).sum();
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
                .size(10.5)
                .color(style.muted),
            );
            ui.add_space(5.0);
            let dash_w = ui.available_width();
            if side_chip(
                ui,
                &tr(lang, "Open Playtime Dashboard", "فتح لوحة وقت اللعب"),
                true,
                dash_w,
            ) {
                self.playtime_dashboard_open = true;
                act.clicked_inside = true;
                act.instant_close = true;
                act.keep_open = false;
            }
        });

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "Actions", "إجراءات"), is_rtl, |ui| {
            let gap = 6.0;
            let w = ((ui.available_width() - gap) * 0.5).max(70.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if side_chip(ui, &tr(lang, "Data Folder", "مجلد البيانات"), false, w) {
                    open_data_folder();
                    act.clicked_inside = true;
                }
                if side_chip(ui, &tr(lang, "Check Updates", "التحقق من التحديث"), false, w) {
                    open_releases_page();
                    act.clicked_inside = true;
                }
            });
            ui.add_space(5.0);
            let full_w = ui.available_width();
            if side_chip(ui, &tr(lang, "Quit PrismDeck", "إغلاق PrismDeck"), false, full_w) {
                self.pending_quit = true;
                act.clicked_inside = true;
                act.instant_close = true;
                act.keep_open = false;
            }
        });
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

        if matches("Appear in Live Streams", "البث المباشر", "obs stream capture") {
            hits += 1;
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
        }
        if matches("Start with Windows", "التشغيل مع Windows", "autostart boot startup") {
            hits += 1;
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
        }
        if matches("Liquid Glass Theme Tint Frost Hue", "سمة الزجاج اللون الصبغة", "color aurora cyan rose") {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Appearance", "فتح المظهر"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::Appearance;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
        }
        if matches("Global Hotkey Toggle Hold Time Reorder Drag", "الاختصار العام مدة الضغط سحب ترتيب", "alt g keyboard move icon") {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Controls", "فتح التحكم"), false, ui.available_width()) {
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
                tr(lang, "Open Controls", "فتح التحكم")
            };
            if side_chip(ui, &lbl, recording_pad, ui.available_width()) {
                self.settings_tab = SettingsTab::Controls;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
        }
        if matches("Language Arabic English", "اللغة العربية", "rtl") {
            hits += 1;
            if side_chip(
                ui,
                if lang == Language::En { "Switch to العربية" } else { "Switch to English" },
                false,
                ui.available_width(),
            ) {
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
        if matches("Scan PC Auto-Tag Check Paths SteamGridDB", "فحص الجهاز تصنيف", "library key api") {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Library", "فتح المكتبة"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::Library;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
        }
        if matches("Discord Rich Presence IPC", "حالة ديسكورد Discord", "rpc status") {
            hits += 1;
            let mut rpc = self.config.discord_rpc_enabled;
            if pill_toggle(
                ui,
                &mut rpc,
                &tr(lang, "Discord Rich Presence (Local IPC)", "حالة Discord (محلي IPC)"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.discord_rpc_enabled = rpc;
                if let Ok(mut s) = self.shared.lock() {
                    s.discord_rpc_enabled = rpc;
                }
                if !rpc {
                    crate::discord_ipc::clear_activity_async();
                }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        }
        if matches("Data Folder Updates Quit", "مجلد البيانات التحديث إغلاق", "about stats version") {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open About & Stats", "فتح حول"), false, ui.available_width()) {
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

fn draw_vertical_glass_divider(ui: &mut egui::Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, height.max(80.0)), Sense::hover());
    ui.painter().line_segment(
        [rect.center_top(), rect.center_bottom()],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 32)),
    );
}

fn glass_card(
    ui: &mut egui::Ui,
    style: &GlassMenuStyle,
    title: &str,
    is_rtl: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    Frame::new()
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 16))
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 30),
        ))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(title)
                    .strong()
                    .size(10.5)
                    .color(style.title_accent),
            );
            ui.add_space(4.0);
            add_contents(ui);
        });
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
    let frame_resp = Frame::new()
        .fill(Color32::from_rgba_unmultiplied(15, 18, 28, 154))
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 36),
        ))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width((width - 16.0).max(60.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let has_clear = show_clear && !buf.is_empty();
                let inner_w = (ui.available_width() - if has_clear { 18.0 } else { 0.0 }).max(44.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(buf)
                        .frame(false)
                        .password(password)
                        .text_color(text_col)
                        .hint_text(egui::RichText::new(hint).color(muted_col))
                        .desired_width(inner_w),
                );
                te_resp = Some(resp);
                if has_clear {
                    let (cr, cresp) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::click());
                    let c = cr.center();
                    let col = if cresp.hovered() {
                        Color32::WHITE
                    } else {
                        muted_col
                    };
                    let s = Stroke::new(1.4_f32, col);
                    ui.painter().line_segment(
                        [Pos2::new(c.x - 3.2, c.y - 3.2), Pos2::new(c.x + 3.2, c.y + 3.2)],
                        s,
                    );
                    ui.painter().line_segment(
                        [Pos2::new(c.x + 3.2, c.y - 3.2), Pos2::new(c.x - 3.2, c.y + 3.2)],
                        s,
                    );
                    if cresp.clicked() {
                        buf.clear();
                        cleared = true;
                    }
                }
            });
        });
    (te_resp.unwrap_or(frame_resp.response), cleared)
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

    let frame_resp = Frame::new()
        .fill(Color32::from_rgba_unmultiplied(15, 18, 28, 154))
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 36),
        ))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(7, 4))
        .show(ui, |ui| {
            ui.set_width((width - 14.0).max(60.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (sr, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                ui.painter().circle_filled(sr.center(), 5.0, swatch_col);
                ui.painter().circle_stroke(
                    sr.center(),
                    5.0,
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 140)),
                );
                let has_clear = !buf.is_empty();
                let inner_w = (ui.available_width() - if has_clear { 16.0 } else { 0.0 }).max(36.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(buf)
                        .frame(false)
                        .text_color(text_col)
                        .hint_text(egui::RichText::new(hint).color(muted_col))
                        .desired_width(inner_w),
                );
                te_resp = Some(resp);
                if has_clear {
                    let (cr, cresp) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::click());
                    let c = cr.center();
                    let col = if cresp.hovered() { Color32::WHITE } else { muted_col };
                    let s = Stroke::new(1.35_f32, col);
                    ui.painter().line_segment([Pos2::new(c.x - 2.8, c.y - 2.8), Pos2::new(c.x + 2.8, c.y + 2.8)], s);
                    ui.painter().line_segment([Pos2::new(c.x + 2.8, c.y - 2.8), Pos2::new(c.x - 2.8, c.y + 2.8)], s);
                    if cresp.clicked() {
                        buf.clear();
                        cleared = true;
                    }
                }
            });
        });
    (te_resp.unwrap_or(frame_resp.response), cleared)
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

    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());

    // 1. Header row: Label + Value Pill
    let header_y = row_rect.min.y + 8.5;
    let pill_w = (value_text.chars().count() as f32 * 6.0 + 12.0).clamp(38.0, 62.0);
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
        .text(lbl_pos, lbl_align, label, FontId::proportional(11.0), text_col);

    let pill_rect = Rect::from_center_size(Pos2::new(pill_cx, header_y), Vec2::new(pill_w, 16.0));
    let pill_resp = ui.interact(pill_rect, ui.id().with(("gsl_val", label)), Sense::drag());
    if pill_resp.dragged() {
        let dx = pill_resp.drag_delta().x;
        if dx.abs() > 0.01 {
            *value = (*value + (dx / 120.0) * span).clamp(min, max);
            changed = true;
        }
    }
    let pill_fill = if pill_resp.hovered() || pill_resp.dragged() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 34)
    } else {
        Color32::from_rgba_unmultiplied(15, 18, 28, 145)
    };
    ui.painter().rect_filled(pill_rect, CornerRadius::same(6), pill_fill);
    ui.painter().rect_stroke(
        pill_rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 34)),
        StrokeKind::Inside,
    );
    ui.painter().text(
        pill_rect.center(),
        Align2::CENTER_CENTER,
        value_text,
        FontId::monospace(9.8),
        Color32::from_rgba_unmultiplied(245, 247, 255, 232),
    );

    // 2. Track & Thumb interaction
    let track_y = row_rect.min.y + 25.0;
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
        ui.painter().rect_filled(
            rail_rect,
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(255, 255, 255, 36),
        );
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

fn draw_close_icon_btn(ui: &mut egui::Ui, text_col: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let fill = if resp.hovered() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 38)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 16)
    };
    ui.painter().circle_filled(rect.center(), 10.5, fill);
    ui.painter().circle_stroke(
        rect.center(),
        10.5,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
    );
    let c = rect.center();
    let d = 3.6;
    let stroke = Stroke::new(
        1.5_f32,
        if resp.hovered() {
            Color32::WHITE
        } else {
            text_col
        },
    );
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
    is_rtl: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(7),
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
        );
    }
    let (lbl_pos, lbl_align, chev_x) = if is_rtl {
        (
            Pos2::new(rect.max.x - 6.0, rect.center().y),
            Align2::RIGHT_CENTER,
            rect.min.x + 12.0,
        )
    } else {
        (
            Pos2::new(rect.min.x + 6.0, rect.center().y),
            Align2::LEFT_CENTER,
            rect.max.x - 12.0,
        )
    };
    ui.painter()
        .text(lbl_pos, lbl_align, label, FontId::proportional(11.0), text_col);
    let cy = rect.center().y;
    let st = Stroke::new(1.5_f32, text_col);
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

fn draw_sidebar_vector_icon(painter: &egui::Painter, c: Pos2, tab: SettingsTab, col: Color32) {
    let st = Stroke::new(1.45_f32, col);
    match tab {
        SettingsTab::Appearance => {
            let pts = [
                Pos2::new(c.x, c.y - 5.5),
                Pos2::new(c.x + 5.2, c.y),
                Pos2::new(c.x, c.y + 5.5),
                Pos2::new(c.x - 5.2, c.y),
            ];
            painter.line_segment([pts[0], pts[1]], st);
            painter.line_segment([pts[1], pts[2]], st);
            painter.line_segment([pts[2], pts[3]], st);
            painter.line_segment([pts[3], pts[0]], st);
            painter.circle_filled(c, 1.3, col);
        }
        SettingsTab::Display => {
            let screen = Rect::from_center_size(Pos2::new(c.x, c.y - 1.2), Vec2::new(11.0, 7.6));
            painter.rect_stroke(screen, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(c.x - 3.2, c.y + 4.8), Pos2::new(c.x + 3.2, c.y + 4.8)],
                st,
            );
        }
        SettingsTab::Controls => {
            let body = Rect::from_center_size(c, Vec2::new(11.6, 7.6));
            painter.rect_stroke(body, CornerRadius::same(3), st, StrokeKind::Middle);
            painter.line_segment([Pos2::new(c.x - 3.8, c.y), Pos2::new(c.x - 1.2, c.y)], st);
            painter.line_segment(
                [Pos2::new(c.x - 2.5, c.y - 1.3), Pos2::new(c.x - 2.5, c.y + 1.3)],
                st,
            );
            painter.circle_filled(Pos2::new(c.x + 2.3, c.y - 1.0), 1.0, col);
            painter.circle_filled(Pos2::new(c.x + 3.7, c.y + 1.0), 1.0, col);
        }
        SettingsTab::Library => {
            let top = Rect::from_center_size(Pos2::new(c.x, c.y - 3.2), Vec2::new(10.0, 3.6));
            painter.rect_stroke(top, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(c.x - 5.0, c.y + 0.6), Pos2::new(c.x + 5.0, c.y + 0.6)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x - 4.4, c.y + 4.2), Pos2::new(c.x + 4.4, c.y + 4.2)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x - 5.0, c.y - 1.4), Pos2::new(c.x - 5.0, c.y + 3.6)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x + 5.0, c.y - 1.4), Pos2::new(c.x + 5.0, c.y + 3.6)],
                st,
            );
        }
        SettingsTab::About => {
            painter.circle_stroke(c, 5.4, st);
            painter.circle_filled(Pos2::new(c.x, c.y - 2.2), 1.0, col);
            painter.line_segment([Pos2::new(c.x, c.y - 0.2), Pos2::new(c.x, c.y + 3.0)], st);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sidebar_tab_btn(
    ui: &mut egui::Ui,
    tab: SettingsTab,
    label: &str,
    active: bool,
    accent: Color32,
    text_col: Color32,
    muted_col: Color32,
    is_rtl: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    let fill = if active {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 58)
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 20)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
    if active {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 165),
            ),
            StrokeKind::Inside,
        );
    }
    let col = if active {
        Color32::WHITE
    } else if resp.hovered() {
        text_col
    } else {
        muted_col
    };
    let (icon_center, text_pos, align) = if is_rtl {
        (
            Pos2::new(rect.max.x - 15.0, rect.center().y),
            Pos2::new(rect.max.x - 28.0, rect.center().y),
            Align2::RIGHT_CENTER,
        )
    } else {
        (
            Pos2::new(rect.min.x + 15.0, rect.center().y),
            Pos2::new(rect.min.x + 28.0, rect.center().y),
            Align2::LEFT_CENTER,
        )
    };
    draw_sidebar_vector_icon(ui.painter(), icon_center, tab, col);
    ui.painter()
        .text(text_pos, align, label, FontId::proportional(11.3), col);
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
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 23.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(7),
            Color32::from_rgba_unmultiplied(255, 255, 255, 14),
        );
    }
    let mut changed = false;
    if resp.clicked() {
        *value = !*value;
        changed = true;
    }

    let sw_rect = if is_rtl {
        Rect::from_center_size(Pos2::new(rect.min.x + 18.0, rect.center().y), Vec2::new(30.0, 16.0))
    } else {
        Rect::from_center_size(Pos2::new(rect.max.x - 18.0, rect.center().y), Vec2::new(30.0, 16.0))
    };

    let track_fill = if *value {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 210)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 34)
    };
    ui.painter()
        .rect_filled(sw_rect, CornerRadius::same(8), track_fill);
    let knob_x = if *value {
        sw_rect.max.x - 8.0
    } else {
        sw_rect.min.x + 8.0
    };
    ui.painter()
        .circle_filled(Pos2::new(knob_x, sw_rect.center().y), 5.8, Color32::WHITE);

    let (lbl_pos, lbl_align) = if is_rtl {
        (Pos2::new(rect.max.x - 6.0, rect.center().y), Align2::RIGHT_CENTER)
    } else {
        (Pos2::new(rect.min.x + 6.0, rect.center().y), Align2::LEFT_CENTER)
    };
    ui.painter()
        .text(lbl_pos, lbl_align, label, FontId::proportional(11.0), text_col);
    changed
}

fn dock_edge_card(
    ui: &mut egui::Ui,
    label: &str,
    edge: DockEdge,
    active: bool,
    accent: Color32,
    width: f32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 46.0), Sense::click());
    let fill = if active {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 44)
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 24)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 10)
    };
    let border = if active {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 200)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 36)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(9), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    let mon = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.min.y + 17.0),
        Vec2::new(34.0, 20.0),
    );
    ui.painter().rect_stroke(
        mon,
        CornerRadius::same(3),
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(220, 232, 255, 110),
        ),
        StrokeKind::Inside,
    );
    let bar_col = if active {
        accent
    } else {
        Color32::from_rgba_unmultiplied(210, 224, 248, 160)
    };
    let bar = match edge {
        DockEdge::Bottom => Rect::from_center_size(
            Pos2::new(mon.center().x, mon.max.y - 3.5),
            Vec2::new(18.0, 3.0),
        ),
        DockEdge::Left => Rect::from_center_size(
            Pos2::new(mon.min.x + 3.5, mon.center().y),
            Vec2::new(3.0, 12.0),
        ),
        DockEdge::Right => Rect::from_center_size(
            Pos2::new(mon.max.x - 3.5, mon.center().y),
            Vec2::new(3.0, 12.0),
        ),
    };
    ui.painter().rect_filled(bar, CornerRadius::same(2), bar_col);

    ui.painter().text(
        Pos2::new(rect.center().x, rect.max.y - 9.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.0),
        if active {
            Color32::WHITE
        } else {
            Color32::from_rgb(190, 206, 234)
        },
    );
    resp.clicked()
}

fn draw_mini_glass_preview(
    ui: &mut egui::Ui,
    cfg: &crate::storage::AppConfig,
    time: f32,
    theme_label: &str,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
    let rgb = if cfg.glass_theme == GlassTheme::Aurora {
        let p = time * 0.7;
        [
            (p.sin() * 0.35 + 0.55).clamp(0.0, 1.0),
            ((p + 2.1).sin() * 0.32 + 0.62).clamp(0.0, 1.0),
            ((p + 4.2).sin() * 0.32 + 0.68).clamp(0.0, 1.0),
        ]
    } else {
        cfg.glass_theme.rgb(cfg.glass_custom_hue)
    };
    let a = (70.0 + cfg.glass_tint * 145.0).clamp(60.0, 225.0) as u8;
    let fill = Color32::from_rgba_unmultiplied(
        (rgb[0] * 255.0) as u8,
        (rgb[1] * 255.0) as u8,
        (rgb[2] * 255.0) as u8,
        a,
    );
    ui.painter().rect_filled(rect, CornerRadius::same(14), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(
                255,
                255,
                255,
                (70.0 + cfg.glass_frost * 100.0) as u8,
            ),
        ),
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
        FontId::proportional(10.2),
        Color32::WHITE,
    );
}
