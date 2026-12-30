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
                let hover_fg = if style.is_light {
                    Color32::from_rgb(15, 23, 42)
                } else {
                    Color32::WHITE
                };
                ui.visuals_mut().widgets.hovered.fg_stroke.color = hover_fg;
                ui.visuals_mut().widgets.active.fg_stroke.color = hover_fg;

                let bg_idx = ui.painter().add(egui::Shape::Noop);
                let is_frost = self.config.glass_theme == GlassTheme::Frost;
                let panel_veil = if is_frost {
                    // Strong frosted daylight scrim (~92%) keeps text sharp over busy windows
                    // while letting the GLSL specular rim and soft glass tint breathe cleanly.
                    Color32::from_rgba_unmultiplied(241, 245, 251, 236)
                } else {
                    // Strong frosted obsidian scrim (~84%) prevents webpage/editor text bleed
                    // through the Settings panel without altering the dock pill shader.
                    Color32::from_rgba_unmultiplied(11, 15, 25, 214)
                };
                let panel_rim = if is_frost {
                    Color32::from_rgba_unmultiplied(15, 23, 42, 54)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 42)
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
                                    ui.set_max_width(content_w);
                                    self.draw_settings_content(
                                        ui, ctx, lang, is_rtl, &style, accent_col, max_body_h,
                                        recording_pad, &mut act,
                                    );
                                });
                                draw_vertical_glass_divider(ui, 212.0_f32.min(max_body_h));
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
                                draw_vertical_glass_divider(ui, 212.0_f32.min(max_body_h));
                                ui.vertical(|ui| {
                                    ui.set_width(content_w);
                                    ui.set_max_width(content_w);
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
        _ctx: &Context,
        _lang: Language,
        style: &GlassMenuStyle,
        act: &mut PanelActions,
    ) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            ui.label(
                egui::RichText::new("PrismDeck")
                    .strong()
                    .size(14.0)
                    .color(style.text),
            );
            let badge_fill = if style.is_light {
                Color32::from_rgba_unmultiplied(15, 23, 42, 14)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 18)
            };
            let badge_stroke = if style.is_light {
                Color32::from_rgba_unmultiplied(15, 23, 42, 34)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 34)
            };
            Frame::new()
                .fill(badge_fill)
                .stroke(Stroke::new(1.0_f32, badge_stroke))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .size(9.5)
                            .color(style.muted),
                    );
                });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if draw_close_icon_btn(ui, style.text, style.is_light) {
                    act.clicked_inside = true;
                    act.keep_open = false;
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
        act: &mut PanelActions,
    ) {
        let scroll_salt = (
            "settings_body_scroll",
            self.settings_tab as u8,
            !self.settings_search.trim().is_empty(),
        );
        egui::ScrollArea::vertical()
            .id_salt(scroll_salt)
            .max_width(ui.available_width())
            .max_height(max_body_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let inner_w = ui.available_width();
                ui.set_width(inner_w);
                ui.set_max_width(inner_w);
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
        // ── SECTION 1: THEMES ────────────────────────────────────────────────
        section_header(ui, style, &tr(lang, "THEMES", "السمات"), is_rtl, true);

        glass_card(
            ui,
            style,
            &tr(lang, "Curated Themes", "السمات المصمّمة"),
            is_rtl,
            |ui| {
                let gap = 6.0;
                let half_w = ((ui.available_width() - gap) * 0.5).max(74.0);
                let themes = crate::theme_pack::builtin_themes();
                for pair in themes.chunks(2) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        let w = if pair.len() == 1 {
                            ui.available_width()
                        } else {
                            half_w
                        };
                        for theme in pair {
                            let is_active = self.config.glass_theme == theme.glass_theme
                                && self
                                    .config
                                    .appearance
                                    .glass_tint_hex
                                    .eq_ignore_ascii_case(&theme.appearance.glass_tint_hex)
                                && self
                                    .config
                                    .appearance
                                    .accent_hex
                                    .eq_ignore_ascii_case(&theme.appearance.accent_hex);
                            if side_chip(ui, &theme.name, is_active, w) {
                                self.apply_theme_file(theme, ctx);
                                act.clicked_inside = true;
                            }
                        }
                    });
                    ui.add_space(4.0);
                }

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

        // ── SECTION 2: GLASS & COLOR ─────────────────────────────────────────
        section_header(ui, style, &tr(lang, "GLASS & COLOR", "الزجاج واللون"), is_rtl, false);

        let cur_label = self.config.glass_theme.label_for(lang);
        let elapsed = self.app_start.elapsed().as_secs_f32();
        glass_card(ui, style, &tr(lang, "Glass Style", "نمط الزجاج"), is_rtl, |ui| {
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

        ui.add_space(6.0);
        glass_card(ui, style, &tr(lang, "Sound Cues", "أصوات التفاعل"), is_rtl, |ui| {
            let mut snd_on = self.config.sounds.enabled;
            if pill_toggle(
                ui,
                &mut snd_on,
                &tr(lang, "Enable Subtle Sound Cues", "تفعيل أصوات التفاعل الخفيفة"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.sounds.enabled = snd_on;
                let _ = save_config(&self.config);
                if snd_on {
                    crate::sound_cues::play_cue_if_enabled(
                        &self.config.sounds,
                        crate::sound_cues::SoundCue::Open,
                    );
                }
                act.clicked_inside = true;
                ctx.request_repaint();
            }
            if self.config.sounds.enabled {
                ui.add_space(3.0);
                let mut vol = self.config.sounds.volume;
                let vol_txt = format!("{:.0}%", vol * 100.0);
                if glass_slider(
                    ui,
                    &mut vol,
                    0.0..=1.0,
                    &tr(lang, "Volume", "مستوى الصوت"),
                    &vol_txt,
                    accent_col,
                    style.text,
                    is_rtl,
                    false,
                ) {
                    self.config.sounds.volume = vol.clamp(0.0, 1.0);
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
                ui.add_space(4.0);
                let gap = 6.0;
                let third_w = ((ui.available_width() - gap * 2.0) / 3.0).max(58.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for pack in crate::sound_cues::SoundPack::ALL {
                        let active = self.config.sounds.pack == pack;
                        if side_chip(ui, &pack.label(lang), active, third_w) {
                            self.config.sounds.pack = pack;
                            let _ = save_config(&self.config);
                            crate::sound_cues::play_cue_if_enabled(
                                &self.config.sounds,
                                crate::sound_cues::SoundCue::Launch,
                            );
                            act.clicked_inside = true;
                            ctx.request_repaint();
                        }
                    }
                });
            }
        });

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
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(tr(
                                lang,
                                "Uses some GPU while visible; auto-hides to 0% during games or heavy GPU load.",
                                "يستخدم بعض طاقة المعالج الرسومي أثناء الظهور، ويختفي تلقائياً (0%) مع الألعاب أو الحمل العالي.",
                            ))
                            .size(10.0)
                            .color(style.muted),
                        );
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
                    let hint_en = if d_ms == 0 {
                        "Touch the anchored screen edge to reveal immediately (~0% GPU while hidden).".to_string()
                    } else {
                        format!("Hold cursor at the anchored screen edge for {d_ms} ms to reveal (~0% GPU while hidden).")
                    };
                    let hint_ar = if d_ms == 0 {
                        "لامس حافة الشاشة لإظهار الشريط فوراً (~0% GPU عند الإخفاء).".to_string()
                    } else {
                        format!("ثبّت المؤشر عند حافة الشاشة لمدة {d_ms} مللي ثانية لإظهار الشريط (~0% GPU عند الإخفاء).")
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

            let mut dwm_glass = self.config.native_dwm_backdrop;
            if pill_toggle(
                ui,
                &mut dwm_glass,
                &tr(lang, "Acrylic Frosted Glass", "زجاج أكريليك مصقول"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.native_dwm_backdrop = dwm_glass;
                // Keep OS HWND backdrop cleared so Acrylic renders strictly inside the SDF pill.
                crate::win_utils::apply_native_dwm_backdrop(
                    self.hwnd_raw.load(Ordering::Relaxed),
                    false,
                );
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }
            if self.config.native_dwm_backdrop {
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(tr(
                        lang,
                        "Smooth Fluent acrylic blur clipped cleanly to the rounded pill.",
                        "تمويه أكريليك ناعم مقصوص بدقة على حدود الشريط الدائري.",
                    ))
                    .size(9.1)
                    .color(style.muted),
                );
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

        ui.add_space(6.0);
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
                .size(9.1)
                .color(style.muted),
            );
            ui.add_space(5.0);
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(lang, "Discord Application ID", "معرّف تطبيق Discord"))
                    .size(10.2)
                    .color(style.title_accent),
            );
            let id_valid =
                crate::discord_ipc::validate_discord_app_id(&self.discord_app_id_buf).is_ok();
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
                    .size(9.1)
                    .color(Color32::from_rgb(248, 113, 113)),
                );
            }
            ui.add_space(4.0);
            let id_gap = 6.0;
            let id_w = ((ui.available_width() - id_gap) * 0.5).max(66.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = id_gap;
                if side_chip(ui, &tr(lang, "Save ID", "حفظ المعرّف"), id_valid, id_w) && id_valid {
                    if let Ok(clean) =
                        crate::discord_ipc::validate_discord_app_id(&self.discord_app_id_buf)
                    {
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
                if secondary_chip(
                    ui,
                    &tr(lang, "Reset to Default", "استعادة الافتراضي"),
                    id_w,
                    style.is_light,
                ) {
                    let def = crate::discord_ipc::DEFAULT_DISCORD_CLIENT_ID.to_string();
                    self.discord_app_id_buf = def.clone();
                    self.config.discord_client_id = def.clone();
                    let _ = save_config(&self.config);
                    crate::discord_ipc::set_client_id_async(def);
                    self.toast = Some((
                        tr(
                            lang,
                            "Discord App ID reset to default",
                            "تمت استعادة معرّف Discord الافتراضي",
                        ),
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
        // ── SECTION 1: STATS ─────────────────────────────────────────────────
        section_header(ui, style, &tr(lang, "STATS", "الإحصائيات"), is_rtl, true);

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
            ui.add_space(6.0);
            let gap = 6.0;
            let w = ((ui.available_width() - gap) * 0.5).max(70.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if secondary_chip(ui, &tr(lang, "Data Folder", "مجلد البيانات"), w, style.is_light) {
                    open_data_folder();
                    act.clicked_inside = true;
                }
                if secondary_chip(
                    ui,
                    &tr(lang, "Check Updates", "التحقق من التحديث"),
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
            "Curated Themes Liquid Glass Tint Frost Hue Opacity Rim Border Shadow Presets Import Export",
            "سمات مصممة الزجاج اللون الصبغة الضبابية الشفافية الظل استيراد تصدير",
            "color aurora cyan rose obsidian alabaster cyber nordic daylight hex accent label icon size hover",
        ) {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Appearance → Themes & Glass", "فتح المظهر ← السمات والزجاج"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::Appearance;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
        }
        if matches(
            "Scroll Switch Animation Sound Cues Volume Pack",
            "حركة التمرير التبديل أصوات التفاعل مستوى الصوت",
            "glide bounce wave magnify carousel snap chime click audio",
        ) {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Appearance → Motion & Audio", "فتح المظهر ← الحركة والصوت"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::Appearance;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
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
        }
        if matches("Ambient Edge Auto-Hide Delay", "إخفاء تلقائي الحافة تأخير", "autohide reveal ms") {
            hits += 1;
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
        }
        if matches("Acrylic Frosted Glass Backdrop", "زجاج أكريليك مصقول", "dwm blur fluent") {
            hits += 1;
            let mut dwm_glass = self.config.native_dwm_backdrop;
            if pill_toggle(
                ui,
                &mut dwm_glass,
                &tr(lang, "Acrylic Frosted Glass", "زجاج أكريليك مصقول"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.native_dwm_backdrop = dwm_glass;
                crate::win_utils::apply_native_dwm_backdrop(
                    self.hwnd_raw.load(Ordering::Relaxed),
                    false,
                );
                let _ = save_config(&self.config);
                act.clicked_inside = true;
                ctx.request_repaint();
            }
        }
        if matches("Auto Game Mode Eco Glass Fullscreen", "وضع اللعب الزجاج الاقتصادي ملء الشاشة", "fps gpu performance") {
            hits += 1;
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
        }
        if matches("Glass Tiles Clock Date CPU RAM GPU Network Sort Order", "بلاطات الزجاج الساعة المعالج الذاكرة الرسوميات الشبكة الترتيب", "widget telemetry") {
            hits += 1;
            if side_chip(ui, &tr(lang, "Open Display → Tiles & Order", "فتح الشاشة ← البلاطات والترتيب"), false, ui.available_width()) {
                self.settings_tab = SettingsTab::Display;
                self.settings_search.clear();
                act.clicked_inside = true;
            }
        }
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
        if matches("Smart Multi-Monitor Summon", "شاشة المؤشر", "display screen monitor") {
            hits += 1;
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
        if matches("Discord Rich Presence IPC Application ID", "حالة ديسكورد Discord معرف", "rpc status") {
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
        if matches("Data Folder Updates Quit Playtime Dashboard Stats", "مجلد البيانات التحديث إغلاق وقت اللعب إحصائيات", "about version") {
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

fn draw_vertical_glass_divider(ui: &mut egui::Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, height.max(80.0)), Sense::hover());
    let is_light_ui = ui
        .visuals()
        .override_text_color
        .map(|c| c.r() < 120)
        .unwrap_or(false);
    let col = if is_light_ui {
        Color32::from_rgba_unmultiplied(15, 23, 42, 34)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 32)
    };
    ui.painter()
        .line_segment([rect.center_top(), rect.center_bottom()], Stroke::new(1.0_f32, col));
}

/// Small, muted, uppercase section header creating clear visual hierarchy between card groups.
fn section_header(
    ui: &mut egui::Ui,
    style: &GlassMenuStyle,
    title: &str,
    is_rtl: bool,
    first: bool,
) {
    ui.add_space(if first { 2.0 } else { 12.0 });
    let col = if style.is_light {
        Color32::from_rgba_unmultiplied(71, 85, 105, 220)
    } else {
        Color32::from_rgba_unmultiplied(166, 182, 210, 196)
    };
    align_label(
        ui,
        is_rtl,
        egui::RichText::new(title).strong().size(9.2).color(col),
    );
    ui.add_space(4.0);
}

/// Visually quieter secondary action button (Import/Export, Reset, Data Folder, etc.)
/// so primary controls and toggles stand out clearly.
fn secondary_chip(ui: &mut egui::Ui, label: &str, width: f32, is_light: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::click());
    let (fill, stroke_col, txt_col) = if is_light {
        if resp.hovered() {
            (
                Color32::from_rgba_unmultiplied(15, 23, 42, 22),
                Color32::from_rgba_unmultiplied(15, 23, 42, 54),
                Color32::from_rgb(15, 23, 42),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(15, 23, 42, 8),
                Color32::from_rgba_unmultiplied(15, 23, 42, 32),
                Color32::from_rgb(71, 85, 105),
            )
        }
    } else if resp.hovered() {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            Color32::from_rgba_unmultiplied(255, 255, 255, 58),
            Color32::from_rgb(240, 245, 252),
        )
    } else {
        (
            Color32::TRANSPARENT,
            Color32::from_rgba_unmultiplied(255, 255, 255, 28),
            Color32::from_rgba_unmultiplied(190, 204, 226, 196),
        )
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, stroke_col),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.4),
        txt_col,
    );
    resp.clicked()
}

/// Quiet destructive action button (Quit PrismDeck, Delete Active Profile).
fn danger_chip(ui: &mut egui::Ui, label: &str, width: f32, is_light: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::click());
    let (fill, stroke_col, txt_col) = if is_light {
        if resp.hovered() {
            (
                Color32::from_rgba_unmultiplied(220, 38, 38, 26),
                Color32::from_rgba_unmultiplied(220, 38, 38, 120),
                Color32::from_rgb(185, 28, 28),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(220, 38, 38, 10),
                Color32::from_rgba_unmultiplied(220, 38, 38, 52),
                Color32::from_rgb(185, 28, 28),
            )
        }
    } else if resp.hovered() {
        (
            Color32::from_rgba_unmultiplied(239, 68, 68, 42),
            Color32::from_rgba_unmultiplied(248, 113, 113, 140),
            Color32::from_rgb(254, 226, 226),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(239, 68, 68, 16),
            Color32::from_rgba_unmultiplied(248, 113, 113, 62),
            Color32::from_rgb(252, 165, 165),
        )
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, stroke_col),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.4),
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
    let (card_fill, card_stroke) = if style.is_light {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 172),
            Color32::from_rgba_unmultiplied(15, 23, 42, 30),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 13),
            Color32::from_rgba_unmultiplied(255, 255, 255, 26),
        )
    };
    Frame::new()
        .fill(card_fill)
        .stroke(Stroke::new(1.0_f32, card_stroke))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(title)
                    .strong()
                    .size(11.2)
                    .color(style.text),
            );
            ui.add_space(5.0);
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
    let is_light_ui = text_col.r() < 120;
    let (bg_fill, bg_stroke) = if is_light_ui {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 185),
            Color32::from_rgba_unmultiplied(15, 23, 42, 48),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(15, 18, 28, 154),
            Color32::from_rgba_unmultiplied(255, 255, 255, 36),
        )
    };
    let frame_resp = Frame::new()
        .fill(bg_fill)
        .stroke(Stroke::new(1.0_f32, bg_stroke))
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
    let is_light_ui = text_col.r() < 120;
    let (bg_fill, bg_stroke) = if is_light_ui {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 185),
            Color32::from_rgba_unmultiplied(15, 23, 42, 48),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(15, 18, 28, 154),
            Color32::from_rgba_unmultiplied(255, 255, 255, 36),
        )
    };

    let frame_resp = Frame::new()
        .fill(bg_fill)
        .stroke(Stroke::new(1.0_f32, bg_stroke))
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

    let is_light_ui = text_col.r() < 120;
    let pill_rect = Rect::from_center_size(Pos2::new(pill_cx, header_y), Vec2::new(pill_w, 16.0));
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
                Color32::from_rgba_unmultiplied(15, 23, 42, 22)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 12)
            },
            Color32::from_rgba_unmultiplied(15, 23, 42, 34),
            Color32::from_rgb(15, 23, 42),
        )
    } else {
        (
            if pill_resp.hovered() || pill_resp.dragged() {
                Color32::from_rgba_unmultiplied(255, 255, 255, 34)
            } else {
                Color32::from_rgba_unmultiplied(15, 18, 28, 155)
            },
            Color32::from_rgba_unmultiplied(255, 255, 255, 34),
            Color32::from_rgba_unmultiplied(245, 247, 255, 232),
        )
    };
    ui.painter().rect_filled(pill_rect, CornerRadius::same(6), pill_fill);
    ui.painter().rect_stroke(
        pill_rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, pill_stroke),
        StrokeKind::Inside,
    );
    ui.painter().text(
        pill_rect.center(),
        Align2::CENTER_CENTER,
        value_text,
        FontId::monospace(9.8),
        pill_txt,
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
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let (fill, border, icon_col) = if is_light {
        (
            if resp.hovered() {
                Color32::from_rgba_unmultiplied(15, 23, 42, 26)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 12)
            },
            Color32::from_rgba_unmultiplied(15, 23, 42, 36),
            if resp.hovered() {
                Color32::from_rgb(15, 23, 42)
            } else {
                text_col
            },
        )
    } else {
        (
            if resp.hovered() {
                Color32::from_rgba_unmultiplied(255, 255, 255, 38)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 16)
            },
            Color32::from_rgba_unmultiplied(255, 255, 255, 38),
            if resp.hovered() {
                Color32::WHITE
            } else {
                text_col
            },
        )
    };
    ui.painter().circle_filled(rect.center(), 10.5, fill);
    ui.painter()
        .circle_stroke(rect.center(), 10.5, Stroke::new(1.0_f32, border));
    let c = rect.center();
    let d = 3.6;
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
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
    if resp.hovered() {
        let hover_fill = if is_light {
            Color32::from_rgba_unmultiplied(15, 23, 42, 14)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 16)
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), hover_fill);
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
    accent: Color32,
    text_col: Color32,
    muted_col: Color32,
    is_light: bool,
    is_rtl: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    let (fill, stroke, col) = if is_light {
        if active {
            (
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 230),
                Some(Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 255)),
                Color32::WHITE,
            )
        } else if resp.hovered() {
            (
                Color32::from_rgba_unmultiplied(15, 23, 42, 16),
                None,
                text_col,
            )
        } else {
            (Color32::TRANSPARENT, None, muted_col)
        }
    } else if active {
        (
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 64),
            Some(Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 175)),
            Color32::WHITE,
        )
    } else if resp.hovered() {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            None,
            text_col,
        )
    } else {
        (Color32::TRANSPARENT, None, muted_col)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    if let Some(sc) = stroke {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, sc),
            StrokeKind::Inside,
        );
    }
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
    let is_light_ui = text_col.r() < 120;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
    if resp.hovered() {
        let hover_fill = if is_light_ui {
            Color32::from_rgba_unmultiplied(15, 23, 42, 12)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 14)
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), hover_fill);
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
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 220)
    } else if is_light_ui {
        Color32::from_rgba_unmultiplied(15, 23, 42, 46)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 36)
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
    is_light: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 46.0), Sense::click());
    let (fill, border) = if is_light {
        if active {
            (
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 32),
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 220),
            )
        } else if resp.hovered() {
            (
                Color32::from_rgba_unmultiplied(15, 23, 42, 16),
                Color32::from_rgba_unmultiplied(15, 23, 42, 54),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(255, 255, 255, 196),
                Color32::from_rgba_unmultiplied(15, 23, 42, 36),
            )
        }
    } else if active {
        (
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 44),
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 200),
        )
    } else if resp.hovered() {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 24),
            Color32::from_rgba_unmultiplied(255, 255, 255, 52),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            Color32::from_rgba_unmultiplied(255, 255, 255, 32),
        )
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    let mon = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.min.y + 17.0),
        Vec2::new(34.0, 20.0),
    );
    let mon_stroke = if is_light {
        Color32::from_rgba_unmultiplied(15, 23, 42, 110)
    } else {
        Color32::from_rgba_unmultiplied(220, 232, 255, 110)
    };
    ui.painter().rect_stroke(
        mon,
        CornerRadius::same(3),
        Stroke::new(1.0_f32, mon_stroke),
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
        Pos2::new(rect.center().x, rect.max.y - 9.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.0),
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
    let is_frost = cfg.glass_theme == GlassTheme::Frost;
    let rim_col = if is_frost {
        Color32::from_rgba_unmultiplied(15, 23, 42, 48)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, (70.0 + cfg.glass_frost * 100.0) as u8)
    };
    let txt_col = if is_frost {
        Color32::from_rgb(15, 23, 42)
    } else {
        Color32::WHITE
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, rim_col),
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
        txt_col,
    );
}
