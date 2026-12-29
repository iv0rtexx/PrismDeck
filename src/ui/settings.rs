//! Modern Two-Column Liquid Glass Settings Panel
//! - Slim icon sidebar (Left in LTR, mirrored to Right in Arabic RTL)
//! - Instant cross-category Search bar with clear (`x`) button
//! - 5 Category Tabs: Appearance, Performance & Display, Controls & Input, Data & Integrations, About & Stats
//! - Grouped frosted Glass Cards, theme-tinted Pill Toggle Switches, Visual Dock Edge Monitor Selector,
//!   and compact live Liquid Glass Preview strip.

use crate::app::{PrismDeckApp, SettingsTab};
use crate::gamepad::ControllerFamily;
use crate::i18n::{tr, Language};
use crate::storage::{
    format_playtime, save_config, save_sgdb_key, CaptureBackend, DockEdge, EntryCategory,
    GlassPreset, GlassTheme, HotkeyConfig, SortOrder, DEFAULT_GAMEPAD_SUMMON_MASK,
};
use crate::ui::helpers::{ease_out_cubic, egui_key_to_vk, truncate_str};
use crate::ui::menus::{
    align_label, color_swatch_dot, glass_divider, menu_row, side_chip, GlassMenuStyle,
};
use crate::win_utils::{
    apply_stream_visibility, focus_window, open_data_folder, open_releases_page,
    rebind_global_hotkey, rebind_quick_resume_hotkey, register_uri_protocol, set_autostart_enabled,
    set_suppress_hotkey_in_fullscreen, unregister_uri_protocol,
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
            // High-contrast crisp white typography over live translucent Liquid Glass
            style.text = Color32::from_rgb(245, 247, 250); // #F5F7FA
            style.title_accent = Color32::from_rgba_unmultiplied(255, 255, 255, 184); // 0.72
            style.muted = Color32::from_rgba_unmultiplied(255, 255, 255, 148); // 0.58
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

        // Compact width & height proportional to the Dock (no empty dark void)
        let total_w = match self.dock_edge {
            DockEdge::Bottom => (vp_w - 36.0).clamp(420.0, 504.0),
            DockEdge::Left | DockEdge::Right => (vp_w - 110.0).clamp(320.0, 430.0),
        };
        let sidebar_w = if total_w >= 450.0 { 164.0 } else { 132.0 };
        let content_w = (total_w - sidebar_w - 18.0).max(170.0);
        let max_body_h = match self.dock_edge {
            DockEdge::Bottom => (base_anchor.y - 44.0).clamp(210.0, 308.0),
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

                // Reserve slot underneath all Settings widgets for the GLSL 330 Liquid Glass SDF shader
                let bg_idx = ui.painter().add(egui::Shape::Noop);

                let frame_resp = Frame::NONE
                    .inner_margin(Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(total_w);

                        // Minimal Clean Header: PrismDeck + version pill + close (x)
                        self.draw_settings_top_bar(ui, ctx, lang, is_rtl, &style, &mut act);
                        glass_divider(ui);

                        // Two-column body (Sidebar left in LTR, mirrored to right in Arabic RTL)
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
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

                // Render the real GLSL 330 Liquid Glass SDF shader on the exact fitted panel_rect
                let panel_rect = frame_resp.response.rect;
                let cb = self.build_glass_pill_callback(
                    panel_rect,
                    24.0,
                    eased * self.opacity,
                    local_ptr,
                );
                ui.painter().set(bg_idx, egui::Shape::Callback(cb));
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
                self.dock_menu_collections_mode = false;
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
        _is_rtl: bool,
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
                        egui::RichText::new("v1.3")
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
            });
        });
    }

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
        // Soft translucent glass pill Search Bar with vector clear (`x`) button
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
            (SettingsTab::Performance, "Performance", "الأداء والشاشة"),
            (SettingsTab::Controls, "Controls", "التحكم"),
            (SettingsTab::Data, "Data & Sync", "البيانات والتكامل"),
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
            ui.add_space(2.0);
        }

        ui.add_space(10.0);
        glass_divider(ui);
        if menu_row(
            ui,
            lang,
            &tr(lang, "Quit PrismDeck", "إغلاق PrismDeck"),
            "",
            Color32::from_rgb(248, 113, 113),
        ) {
            self.pending_quit = true;
            act.clicked_inside = true;
            act.instant_close = true;
            act.keep_open = false;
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
        max_h: f32,
        recording_pad: bool,
        act: &mut PanelActions,
    ) {
        let q = self.settings_search.trim().to_ascii_lowercase();

        egui::ScrollArea::vertical()
            .max_height(max_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if !q.is_empty() {
                    self.draw_settings_search_results(
                        ui, ctx, lang, is_rtl, style, accent_col, &q, act,
                    );
                    return;
                }

                match self.settings_tab {
                    SettingsTab::Appearance => {
                        self.draw_tab_appearance(ui, ctx, lang, is_rtl, style, accent_col, act);
                    }
                    SettingsTab::Performance => {
                        self.draw_tab_performance(ui, ctx, lang, is_rtl, style, accent_col, act);
                    }
                    SettingsTab::Controls => {
                        self.draw_tab_controls(
                            ui, ctx, lang, is_rtl, style, accent_col, recording_pad, act,
                        );
                    }
                    SettingsTab::Data => {
                        self.draw_tab_data(ui, ctx, lang, is_rtl, style, accent_col, act);
                    }
                    SettingsTab::About => {
                        self.draw_tab_about(ui, ctx, lang, is_rtl, style, act);
                    }
                }
            });
    }

    // ========================================================================
    // TAB 1: APPEARANCE
    // ========================================================================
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
        // Compact Live Liquid Glass Preview Strip
        draw_mini_glass_preview(
            ui,
            &self.config,
            self.app_start.elapsed().as_secs_f32(),
            &self.config.glass_theme.label_for(lang),
        );
        ui.add_space(5.0);

        glass_card(ui, style, &tr(lang, "Glass Theme & Finish", "لون وملمس الزجاج"), is_rtl, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for &theme in &[
                    GlassTheme::Adaptive,
                    GlassTheme::Aurora,
                    GlassTheme::Prism,
                    GlassTheme::Violet,
                    GlassTheme::Rose,
                    GlassTheme::Emerald,
                    GlassTheme::Amber,
                    GlassTheme::Frost,
                    GlassTheme::Custom,
                ] {
                    let active = self.config.glass_theme == theme;
                    if color_swatch_dot(ui, lang, theme, self.config.glass_custom_hue, active) {
                        act.new_theme = Some(theme);
                        act.clicked_inside = true;
                    }
                }
            });
            ui.add_space(5.0);

            let mut changed = false;
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    &format!("Custom Hue: {:.0}°", self.config.glass_custom_hue),
                    &format!("درجة اللون: {:.0}°", self.config.glass_custom_hue),
                ))
                .size(10.2)
                .color(style.muted),
            );
            if ui
                .add(
                    egui::Slider::new(&mut self.config.glass_custom_hue, 0.0..=360.0)
                        .show_value(false),
                )
                .changed()
            {
                self.config.glass_theme = GlassTheme::Custom;
                if self.config.glass_tint < 0.28 {
                    self.config.glass_tint = 0.45;
                }
                changed = true;
                act.clicked_inside = true;
            }

            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    &format!("Color Tint: {:.0}%", self.config.glass_tint * 100.0),
                    &format!("قوة التلوين: {:.0}%", self.config.glass_tint * 100.0),
                ))
                .size(10.2)
                .color(style.muted),
            );
            if ui
                .add(egui::Slider::new(&mut self.config.glass_tint, 0.0..=0.85).show_value(false))
                .changed()
            {
                changed = true;
                act.clicked_inside = true;
            }

            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    &format!("Blur Frost: {:.0}%", self.config.glass_frost * 100.0),
                    &format!("تمويه الضباب: {:.0}%", self.config.glass_frost * 100.0),
                ))
                .size(10.2)
                .color(style.muted),
            );
            if ui
                .add(egui::Slider::new(&mut self.config.glass_frost, 0.15..=1.0).show_value(false))
                .changed()
            {
                changed = true;
                act.clicked_inside = true;
            }

            if changed {
                let _ = save_config(&self.config);
                ctx.request_repaint();
            }

            ui.add_space(4.0);
            let mut rim_val = self.config.audio_reactive_rim;
            if pill_toggle(
                ui,
                &mut rim_val,
                &tr(lang, "Audio-Reactive Glass Rim", "حافة زجاجية متفاعلة مع الصوت"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.audio_reactive_rim = rim_val;
                if let Ok(mut s) = self.shared.lock() {
                    s.audio_reactive_rim = rim_val;
                    if !rim_val {
                        s.audio_peak = 0.0;
                    }
                }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }

            ui.add_space(3.0);
            ui.horizontal(|ui| {
                if side_chip(ui, &tr(lang, "Reset Glass", "استعادة الافتراضي"), false, 108.0) {
                    self.config.glass_theme = GlassTheme::Adaptive;
                    self.config.glass_custom_hue = 205.0;
                    self.config.glass_tint = 0.34;
                    self.config.glass_frost = 0.78;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
                if side_chip(ui, &tr(lang, "Copy Preset JSON", "نسخ JSON"), false, 114.0) {
                    let preset = GlassPreset {
                        name: "Current".to_string(),
                        theme: self.config.glass_theme,
                        custom_hue: self.config.glass_custom_hue,
                        tint: self.config.glass_tint,
                        frost: self.config.glass_frost,
                    };
                    if let Ok(js) = serde_json::to_string(&preset) {
                        ctx.copy_text(js);
                        self.toast = Some((
                            tr(lang, "Glass preset copied", "تم نسخ إعداد الزجاج"),
                            Instant::now(),
                        ));
                    }
                    act.clicked_inside = true;
                }
            });
        });

        ui.add_space(5.0);
        glass_card(ui, style, &tr(lang, "Glass Presets", "الإعدادات المحفوظة"), is_rtl, |ui| {
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 56.0).max(100.0);
                let (te, _) = glass_text_input(
                    ui,
                    &mut self.new_preset_buf,
                    &tr(lang, "Preset name...", "اسم الإعداد..."),
                    w,
                    style.text,
                    style.muted,
                    false,
                    false,
                );
                if te.clicked() {
                    act.clicked_inside = true;
                }
                if side_chip(ui, &tr(lang, "Save", "حفظ"), false, 48.0) {
                    let pname = self.new_preset_buf.trim().to_string();
                    let final_name = if pname.is_empty() {
                        format!("Preset {}", self.config.glass_presets.len() + 1)
                    } else {
                        pname
                    };
                    self.config
                        .glass_presets
                        .retain(|p| !p.name.eq_ignore_ascii_case(&final_name));
                    self.config.glass_presets.push(GlassPreset {
                        name: final_name,
                        theme: self.config.glass_theme,
                        custom_hue: self.config.glass_custom_hue,
                        tint: self.config.glass_tint,
                        frost: self.config.glass_frost,
                    });
                    self.new_preset_buf.clear();
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                }
            });
            let mut load_p: Option<GlassPreset> = None;
            let mut del_p: Option<String> = None;
            if !self.config.glass_presets.is_empty() {
                ui.add_space(3.0);
                for p in &self.config.glass_presets {
                    ui.horizontal(|ui| {
                        let cw = (ui.available_width() - 28.0).max(90.0);
                        if side_chip(ui, &truncate_str(&p.name, 20), false, cw) {
                            load_p = Some(p.clone());
                            act.clicked_inside = true;
                        }
                        if ui.small_button("×").clicked() {
                            del_p = Some(p.name.clone());
                            act.clicked_inside = true;
                        }
                    });
                }
            }
            if let Some(lp) = load_p {
                self.config.glass_theme = lp.theme;
                self.config.glass_custom_hue = lp.custom_hue;
                self.config.glass_tint = lp.tint;
                self.config.glass_frost = lp.frost;
                let _ = save_config(&self.config);
                ctx.request_repaint();
            }
            if let Some(dp) = del_p {
                self.config.glass_presets.retain(|p| p.name != dp);
                let _ = save_config(&self.config);
                ctx.request_repaint();
            }
        });

        ui.add_space(5.0);
        glass_card(ui, style, &tr(lang, "Dock Position & Language", "موضع الشريط واللغة"), is_rtl, |ui| {
            // Visual Monitor-Frame Dock Edge Selector
            ui.horizontal(|ui| {
                let cw = ((ui.available_width() - 12.0) / 3.0).max(66.0);
                if dock_edge_card(
                    ui,
                    &tr(lang, "Left", "يسار"),
                    DockEdge::Left,
                    self.dock_edge == DockEdge::Left,
                    accent_col,
                    cw,
                ) {
                    act.switch_edge = Some(DockEdge::Left);
                    act.clicked_inside = true;
                    act.instant_close = true;
                    act.keep_open = false;
                }
                if dock_edge_card(
                    ui,
                    &tr(lang, "Bottom", "أسفل"),
                    DockEdge::Bottom,
                    self.dock_edge == DockEdge::Bottom,
                    accent_col,
                    cw,
                ) {
                    act.switch_edge = Some(DockEdge::Bottom);
                    act.clicked_inside = true;
                    act.instant_close = true;
                    act.keep_open = false;
                }
                if dock_edge_card(
                    ui,
                    &tr(lang, "Right", "يمين"),
                    DockEdge::Right,
                    self.dock_edge == DockEdge::Right,
                    accent_col,
                    cw,
                ) {
                    act.switch_edge = Some(DockEdge::Right);
                    act.clicked_inside = true;
                    act.instant_close = true;
                    act.keep_open = false;
                }
            });
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(tr(lang, "Language:", "اللغة:"))
                        .size(11.0)
                        .color(style.muted),
                );
                if side_chip(ui, "English", lang == Language::En, 74.0) {
                    self.config.language = Language::En;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
                if side_chip(ui, "عربي", lang == Language::Ar, 74.0) {
                    self.config.language = Language::Ar;
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
            });
        });
    }

    // ========================================================================
    // TAB 2: PERFORMANCE & DISPLAY
    // ========================================================================
    fn draw_tab_performance(
        &mut self,
        ui: &mut egui::Ui,
        _ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        act: &mut PanelActions,
    ) {
        glass_card(ui, style, &tr(lang, "System & Window", "النظام والنافذة"), is_rtl, |ui| {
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
                apply_stream_visibility(self.hwnd_raw.load(Ordering::Relaxed), stream_val);
                if let Ok(mut s) = self.shared.lock() {
                    s.show_in_streams = stream_val;
                }
                self.capture_backdrop_now();
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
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
            let mut sleep_val = self.config.prevent_sleep;
            if pill_toggle(
                ui,
                &mut sleep_val,
                &tr(lang, "Prevent Sleep (In-Game)", "منع السكون (أثناء اللعب)"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.prevent_sleep = sleep_val;
                if let Ok(mut s) = self.shared.lock() {
                    s.prevent_sleep = sleep_val;
                }
                crate::sys_auto::sync_prevent_sleep(
                    sleep_val && !self.running_ids_cache.is_empty(),
                );
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        });

        ui.add_space(5.0);
        glass_card(ui, style, &tr(lang, "Anti-Stutter & Fullscreen", "منع التقطيع وملء الشاشة"), is_rtl, |ui| {
            let mut fs_guard = self.config.fullscreen_guard;
            if pill_toggle(
                ui,
                &mut fs_guard,
                &tr(lang, "Fullscreen Guard (DND)", "حماية ملء الشاشة (DND)"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.fullscreen_guard = fs_guard;
                set_suppress_hotkey_in_fullscreen(
                    fs_guard && self.config.suppress_hotkey_in_fullscreen,
                );
                if let Ok(mut s) = self.shared.lock() {
                    s.fullscreen_guard = fs_guard;
                }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
            if self.config.fullscreen_guard {
                let mut sup_hk = self.config.suppress_hotkey_in_fullscreen;
                if pill_toggle(
                    ui,
                    &mut sup_hk,
                    &tr(lang, "Suppress Hotkey in Fullscreen", "تعطيل الاختصار في ملء الشاشة"),
                    accent_col,
                    style.muted,
                    is_rtl,
                ) {
                    self.config.suppress_hotkey_in_fullscreen = sup_hk;
                    set_suppress_hotkey_in_fullscreen(sup_hk);
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                }
            }
        });

        ui.add_space(5.0);
        glass_card(ui, style, &tr(lang, "Advanced Capture", "التقاط متقدم"), is_rtl, |ui| {
            if collapsible_row(
                ui,
                &tr(lang, "Capture Backend (BitBlt / WGC)", "محرك التقاط الخلفية (BitBlt / WGC)"),
                self.settings_adv_perf,
                style.text,
                is_rtl,
            ) {
                self.settings_adv_perf = !self.settings_adv_perf;
                act.clicked_inside = true;
            }
            if self.settings_adv_perf {
                ui.add_space(3.0);
                let hint = if self.config.show_in_streams {
                    tr(lang, "Stream-visible uses PrintWindow; turn off streams for live capture.", "الظهور بالبث يستخدم PrintWindow.")
                } else if self.config.capture_backend == CaptureBackend::Wgc {
                    tr(lang, "WGC (GPU) fixes black capture on hardware-accelerated windows.", "WGC يحل الشاشة السوداء للنوافذ المسرّعة.")
                } else {
                    tr(lang, "BitBlt (Default): lightweight 4fps cropped capture.", "BitBlt: التقاط خفيف 4fps.")
                };
                align_label(ui, is_rtl, egui::RichText::new(hint).size(9.5).color(style.muted));
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    let w = ((ui.available_width() - 6.0) / 2.0).max(90.0);
                    if side_chip(
                        ui,
                        &tr(lang, "BitBlt (Default)", "BitBlt (افتراضي)"),
                        self.config.capture_backend == CaptureBackend::BitBlt,
                        w,
                    ) {
                        self.config.capture_backend = CaptureBackend::BitBlt;
                        if let Ok(mut s) = self.shared.lock() {
                            s.capture_backend = CaptureBackend::BitBlt;
                        }
                        let _ = save_config(&self.config);
                        act.clicked_inside = true;
                    }
                    if side_chip(
                        ui,
                        "WGC (GPU)",
                        self.config.capture_backend == CaptureBackend::Wgc,
                        w,
                    ) {
                        self.config.capture_backend = CaptureBackend::Wgc;
                        if let Ok(mut s) = self.shared.lock() {
                            s.capture_backend = CaptureBackend::Wgc;
                        }
                        let _ = save_config(&self.config);
                        act.clicked_inside = true;
                    }
                });
            }
        });
    }

    // ========================================================================
    // TAB 3: CONTROLS & INPUT
    // ========================================================================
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
        glass_card(ui, style, &tr(lang, "Hotkeys & Gameplay Lock", "الاختصارات وقفل اللعب"), is_rtl, |ui| {
            if self.recording_hotkey {
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(tr(
                        lang,
                        "Press Ctrl/Alt/Shift + Key (Esc cancel)",
                        "اضغط Ctrl/Alt/Shift + مفتاح (Esc للإلغاء)",
                    ))
                    .size(10.5)
                    .color(Color32::from_rgb(250, 204, 21)),
                );
                let mut captured: Option<HotkeyConfig> = None;
                let mut cancel = false;
                ctx.input(|i| {
                    if i.key_pressed(egui::Key::Escape) {
                        cancel = true;
                    } else {
                        for ev in &i.events {
                            if let egui::Event::Key {
                                key,
                                pressed: true,
                                repeat: false,
                                modifiers,
                                ..
                            } = ev
                            {
                                if let Some(vk) = egui_key_to_vk(*key) {
                                    let is_fn = (0x70..=0x87).contains(&vk);
                                    if modifiers.ctrl || modifiers.alt || modifiers.shift || is_fn {
                                        captured = Some(HotkeyConfig {
                                            ctrl: modifiers.ctrl || modifiers.command,
                                            alt: modifiers.alt,
                                            shift: modifiers.shift,
                                            vk,
                                        });
                                    }
                                }
                            }
                        }
                    }
                });
                if cancel {
                    self.recording_hotkey = false;
                    act.clicked_inside = true;
                } else if let Some(new_hk) = captured {
                    self.config.hotkey = new_hk;
                    self.recording_hotkey = false;
                    rebind_global_hotkey(new_hk);
                    let _ = save_config(&self.config);
                    self.toast = Some((
                        format!("Hotkey set to {}", new_hk.display()),
                        Instant::now(),
                    ));
                    act.clicked_inside = true;
                }
            } else {
                let hk_label = tr(
                    lang,
                    &format!("Summon Hotkey: {}", self.config.hotkey.display()),
                    &format!("اختصار الاستدعاء: {}", self.config.hotkey.display()),
                );
                let hint_txt = if self.hotkey_warning {
                    tr(lang, "Busy!", "مستخدم!")
                } else {
                    tr(lang, "Rebind", "تغيير")
                };
                if menu_row(ui, lang, &hk_label, &hint_txt, style.text) {
                    self.recording_hotkey = true;
                    act.clicked_inside = true;
                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                    ctx.request_repaint();
                }
            }

            let mut qr_val = self.config.quick_resume_enabled;
            let qr_lbl = tr(
                lang,
                &format!("Quick-Resume ({})", self.config.quick_resume_hotkey.display()),
                &format!("استئناف سريع ({})", self.config.quick_resume_hotkey.display()),
            );
            if pill_toggle(ui, &mut qr_val, &qr_lbl, accent_col, style.text, is_rtl) {
                self.config.quick_resume_enabled = qr_val;
                rebind_quick_resume_hotkey(qr_val, self.config.quick_resume_hotkey);
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }

            let mut wkl_val = self.config.win_key_lock;
            if pill_toggle(
                ui,
                &mut wkl_val,
                &tr(lang, "Win-Key Lock (In-Game)", "قفل زر Windows (أثناء اللعب)"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.win_key_lock = wkl_val;
                if let Ok(mut s) = self.shared.lock() {
                    s.win_key_lock = wkl_val;
                }
                crate::sys_auto::sync_win_key_lock(wkl_val && !self.running_ids_cache.is_empty());
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        });

        ui.add_space(5.0);
        glass_card(ui, style, &tr(lang, "Controller / Gamepad", "يد التحكم"), is_rtl, |ui| {
            let fam = self
                .gamepad
                .connected_family
                .lock()
                .ok()
                .and_then(|g| *g);
            let display_fam = fam.unwrap_or(ControllerFamily::Xbox);
            let combo_txt = display_fam.format_combo(self.config.gamepad_summon_mask);
            if recording_pad {
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(tr(
                        lang,
                        "Hold 2+ buttons on controller & release (Esc cancel)",
                        "اضغط زرين+ في يد التحكم ثم اتركها",
                    ))
                    .size(10.0)
                    .color(Color32::from_rgb(250, 204, 21)),
                );
            } else {
                let lbl = tr(
                    lang,
                    &format!("Gamepad Combo: {combo_txt}"),
                    &format!("اختصار اليد: {combo_txt}"),
                );
                if menu_row(ui, lang, &lbl, &tr(lang, "Rebind", "تغيير"), style.text) {
                    self.gamepad.preview_combo.store(0, Ordering::Relaxed);
                    self.gamepad.recording_combo.store(true, Ordering::Relaxed);
                    act.clicked_inside = true;
                    ctx.request_repaint();
                }
                if self.config.gamepad_summon_mask != DEFAULT_GAMEPAD_SUMMON_MASK
                    && side_chip(ui, &tr(lang, "Reset Combo", "افتراضي"), false, 96.0)
                {
                    self.config.gamepad_summon_mask = DEFAULT_GAMEPAD_SUMMON_MASK;
                    self.gamepad
                        .summon_mask
                        .store(DEFAULT_GAMEPAD_SUMMON_MASK, Ordering::Relaxed);
                    let _ = save_config(&self.config);
                    act.clicked_inside = true;
                }
            }
            if let Some(f) = fam {
                align_label(
                    ui,
                    is_rtl,
                    egui::RichText::new(f.nav_hint(lang))
                        .size(9.5)
                        .color(style.muted),
                );
            }
        });

        ui.add_space(5.0);
        glass_card(ui, style, &tr(lang, "Sort Order & Collections", "الترتيب والمجموعات"), is_rtl, |ui| {
            ui.horizontal(|ui| {
                let w = ((ui.available_width() - 12.0) / 4.0).max(56.0);
                for (ord, en, ar) in [
                    (SortOrder::Custom, "Custom", "مخصص"),
                    (SortOrder::RecentlyPlayed, "Recent", "الأحدث"),
                    (SortOrder::MostPlayed, "Played", "الأكثر"),
                    (SortOrder::Alphabetical, "A-Z", "أ-ي"),
                ] {
                    if side_chip(ui, &tr(lang, en, ar), self.config.sort_order == ord, w) {
                        self.config.sort_order = ord;
                        let _ = save_config(&self.config);
                        act.clicked_inside = true;
                    }
                }
            });
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 56.0).max(100.0);
                let (te, _) = glass_text_input(
                    ui,
                    &mut self.new_collection_buf,
                    &tr(lang, "Add collection...", "إضافة مجموعة..."),
                    w,
                    style.text,
                    style.muted,
                    false,
                    false,
                );
                if te.clicked() {
                    act.clicked_inside = true;
                }
                if side_chip(ui, &tr(lang, "Add", "إضافة"), false, 48.0) {
                    let name = self.new_collection_buf.trim().to_string();
                    if !name.is_empty()
                        && !self
                            .config
                            .collections
                            .iter()
                            .any(|c| c.eq_ignore_ascii_case(&name))
                    {
                        self.config.collections.push(name);
                        let _ = save_config(&self.config);
                    }
                    self.new_collection_buf.clear();
                    act.clicked_inside = true;
                }
            });
            ui.add_space(3.0);
            let mut rm_col: Option<String> = None;
            ui.horizontal_wrapped(|ui| {
                for col in &self.config.collections {
                    if ui
                        .small_button(format!("{col} ×"))
                        .on_hover_text(tr(lang, "Remove collection", "حذف المجموعة"))
                        .clicked()
                    {
                        rm_col = Some(col.clone());
                        act.clicked_inside = true;
                    }
                }
            });
            if let Some(rm) = rm_col {
                self.config
                    .collections
                    .retain(|c| !c.eq_ignore_ascii_case(&rm));
                if self
                    .active_tag
                    .as_deref()
                    .map(|a| a.eq_ignore_ascii_case(&rm))
                    .unwrap_or(false)
                {
                    self.set_active_collection(None);
                } else {
                    let _ = save_config(&self.config);
                }
            }
            ui.add_space(4.0);
            if menu_row(
                ui,
                lang,
                &tr(lang, "Auto-Categorize Library", "تصنيف المكتبة تلقائياً"),
                &tr(lang, "Offline", "محلي"),
                style.scan_accent,
            ) {
                self.auto_categorize_library();
                act.clicked_inside = true;
            }
        });
    }

    // ========================================================================
    // TAB 4: DATA & INTEGRATIONS
    // ========================================================================
    fn draw_tab_data(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        act: &mut PanelActions,
    ) {
        glass_card(ui, style, &tr(lang, "Library & Backups", "المكتبة والنسخ الاحتياطي"), is_rtl, |ui| {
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
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                let w = ((ui.available_width() - 6.0) / 2.0).max(95.0);
                if side_chip(ui, &tr(lang, "Export Backup (.zip)", "تصدير نسخة (.zip)"), false, w) {
                    self.pending_export_backup = true;
                    act.clicked_inside = true;
                    act.instant_close = true;
                    act.keep_open = false;
                }
                if side_chip(ui, &tr(lang, "Import Backup (.zip)", "استيراد نسخة (.zip)"), false, w) {
                    self.pending_import_backup = true;
                    act.clicked_inside = true;
                    act.instant_close = true;
                    act.keep_open = false;
                }
            });
            ui.add_space(2.0);
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    "Per-game Auto Save-Game Backup (last 3 zips) is available in each game's Options.",
                    "النسخ التلقائي لملفات الحفظ (آخر 3 نسخ) متاح في خيارات كل لعبة.",
                ))
                .size(9.5)
                .color(style.muted),
            );
        });

        ui.add_space(5.0);
        glass_card(ui, style, &tr(lang, "Local Integrations", "التكامل المحلي"), is_rtl, |ui| {
            let mut rpc_val = self.config.discord_rpc_enabled;
            if pill_toggle(
                ui,
                &mut rpc_val,
                &tr(lang, "Discord Rich Presence (Local IPC)", "حالة Discord (محلي IPC)"),
                accent_col,
                style.text,
                is_rtl,
            ) {
                self.config.discord_rpc_enabled = rpc_val;
                if let Ok(mut s) = self.shared.lock() {
                    s.discord_rpc_enabled = rpc_val;
                }
                if !rpc_val {
                    crate::discord_ipc::clear_activity_async();
                }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        });

        ui.add_space(5.0);
        glass_card(ui, style, &tr(lang, "Advanced (URI & SteamGridDB)", "متقدم (URI و SteamGridDB)"), is_rtl, |ui| {
            if collapsible_row(
                ui,
                &tr(lang, "URI Protocol & SteamGridDB Key", "بروتوكول URI ومفتاح SteamGridDB"),
                self.settings_adv_data,
                style.text,
                is_rtl,
            ) {
                self.settings_adv_data = !self.settings_adv_data;
                act.clicked_inside = true;
            }
            if self.settings_adv_data {
                ui.add_space(3.0);
                let mut uri_val = self.uri_protocol_cached;
                if pill_toggle(
                    ui,
                    &mut uri_val,
                    &tr(lang, "Register prismdeck:// URI", "تسجيل بروتوكول prismdeck://"),
                    accent_col,
                    style.text,
                    is_rtl,
                ) {
                    let res = if uri_val {
                        register_uri_protocol()
                    } else {
                        unregister_uri_protocol()
                    };
                    if res.is_ok() {
                        self.uri_protocol_cached = uri_val;
                        self.toast = Some((
                            if uri_val {
                                tr(lang, "Registered prismdeck:// URI", "تم تسجيل بروتوكول prismdeck://")
                            } else {
                                tr(lang, "Unregistered prismdeck:// URI", "تم إلغاء تسجيل prismdeck://")
                            },
                            Instant::now(),
                        ));
                    }
                    act.clicked_inside = true;
                }
                ui.add_space(4.0);
                let key_status = if self.config.steamgriddb_api_key.trim().is_empty() {
                    tr(lang, "SteamGridDB Key (Offline / Not Set)", "مفتاح SteamGridDB (معطّل)")
                } else {
                    tr(lang, "SteamGridDB Key (DPAPI Encrypted)", "مفتاح SteamGridDB (محفوظ ومشفّر)")
                };
                align_label(ui, is_rtl, egui::RichText::new(key_status).size(10.0).color(style.muted));
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 104.0).max(90.0);
                    let (te, _) = glass_text_input(
                        ui,
                        &mut self.sgdb_key_buf,
                        "API Key...",
                        w,
                        style.text,
                        style.muted,
                        true,
                        false,
                    );
                    if te.clicked() {
                        act.clicked_inside = true;
                    }
                    if side_chip(ui, &tr(lang, "Save", "حفظ"), false, 46.0) {
                        let k = self.sgdb_key_buf.trim().to_string();
                        if !k.is_empty() {
                            self.config.steamgriddb_api_key = k.clone();
                            let _ = save_sgdb_key(&k);
                            self.sgdb_key_buf.clear();
                            self.toast = Some((
                                tr(lang, "SteamGridDB key saved (DPAPI)", "تم حفظ المفتاح (DPAPI)"),
                                Instant::now(),
                            ));
                        }
                        act.clicked_inside = true;
                        ctx.request_repaint();
                    }
                    if side_chip(ui, &tr(lang, "Clear", "مسح"), false, 46.0) {
                        self.config.steamgriddb_api_key.clear();
                        let _ = save_sgdb_key("");
                        self.sgdb_key_buf.clear();
                        self.toast = Some((
                            tr(lang, "SteamGridDB key cleared", "تم مسح المفتاح"),
                            Instant::now(),
                        ));
                        act.clicked_inside = true;
                    }
                });
            }
        });
    }

    // ========================================================================
    // TAB 5: ABOUT & STATS
    // ========================================================================
    fn draw_tab_about(
        &mut self,
        ui: &mut egui::Ui,
        _ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        act: &mut PanelActions,
    ) {
        let games_count = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game)
            .count();
        let launchers_count = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Launcher)
            .count();
        let total_secs: u64 = self.config.entries.iter().map(|e| e.total_play_secs).sum();

        glass_card(ui, style, &tr(lang, "PrismDeck Overview", "نظرة عامة على PrismDeck"), is_rtl, |ui| {
            align_label(
                ui,
                is_rtl,
                egui::RichText::new("PrismDeck v1.3.0-beta.8")
                    .strong()
                    .size(12.5)
                    .color(style.title_accent),
            );
            align_label(
                ui,
                is_rtl,
                egui::RichText::new(tr(
                    lang,
                    &format!(
                        "{games_count} games  |  {launchers_count} launchers  |  {} total",
                        format_playtime(total_secs)
                    ),
                    &format!(
                        "{games_count} لعبة  |  {launchers_count} مشغّل  |  {} إجمالي",
                        format_playtime(total_secs)
                    ),
                ))
                .size(10.8)
                .color(style.muted),
            );
            ui.add_space(4.0);
            if menu_row(
                ui,
                lang,
                &tr(lang, "Open Playtime Dashboard (Heatmap)", "فتح لوحة وقت اللعب (30 يوماً)"),
                "30d",
                style.title_accent,
            ) {
                self.playtime_dashboard_open = true;
                act.clicked_inside = true;
                act.instant_close = true;
                act.keep_open = false;
            }
            if menu_row(
                ui,
                lang,
                &tr(lang, "Open Data Folder", "فتح مجلد البيانات"),
                "",
                style.text,
            ) {
                open_data_folder();
                act.clicked_inside = true;
                act.keep_open = false;
            }
            if menu_row(
                ui,
                lang,
                &tr(lang, "Check for Updates (GitHub)", "التحقق من التحديثات"),
                "",
                style.text,
            ) {
                open_releases_page();
                act.clicked_inside = true;
                act.keep_open = false;
            }
        });
    }

    // ========================================================================
    // INSTANT CROSS-CATEGORY SEARCH
    // ========================================================================
    #[allow(clippy::too_many_arguments)]
    fn draw_settings_search_results(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        lang: Language,
        is_rtl: bool,
        style: &GlassMenuStyle,
        accent_col: Color32,
        q: &str,
        act: &mut PanelActions,
    ) {
        let mut hits = 0usize;
        let matches = |en: &str, ar: &str, kw: &str| {
            en.to_ascii_lowercase().contains(q)
                || ar.to_ascii_lowercase().contains(q)
                || kw.contains(q)
        };

        if matches("Start with Windows", "التشغيل مع Windows", "autostart boot startup") {
            hits += 1;
            let mut v = self.autostart_cached;
            if pill_toggle(ui, &mut v, &tr(lang, "Start with Windows", "التشغيل مع Windows"), accent_col, style.text, is_rtl) {
                if set_autostart_enabled(v).is_ok() { self.autostart_cached = v; }
                act.clicked_inside = true;
            }
        }
        if matches("Appear in Live Streams", "الظهور في البث المباشر", "obs stream capture") {
            hits += 1;
            let mut v = self.config.show_in_streams;
            if pill_toggle(ui, &mut v, &tr(lang, "Appear in Live Streams", "الظهور في البث المباشر"), accent_col, style.text, is_rtl) {
                self.config.show_in_streams = v;
                apply_stream_visibility(self.hwnd_raw.load(Ordering::Relaxed), v);
                if let Ok(mut s) = self.shared.lock() { s.show_in_streams = v; }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        }
        if matches("Fullscreen Guard", "حماية ملء الشاشة", "dnd stutter fullscreen") {
            hits += 1;
            let mut v = self.config.fullscreen_guard;
            if pill_toggle(ui, &mut v, &tr(lang, "Fullscreen Guard (DND)", "حماية ملء الشاشة (DND)"), accent_col, style.text, is_rtl) {
                self.config.fullscreen_guard = v;
                if let Ok(mut s) = self.shared.lock() { s.fullscreen_guard = v; }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        }
        if matches("Smart Multi-Monitor Summon", "استدعاء ذكي", "monitor cursor display") {
            hits += 1;
            let mut v = self.config.smart_monitor_summon;
            if pill_toggle(ui, &mut v, &tr(lang, "Smart Multi-Monitor Summon", "استدعاء ذكي على شاشة المؤشر"), accent_col, style.text, is_rtl) {
                self.config.smart_monitor_summon = v;
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        }
        if matches("Win-Key Lock", "قفل زر Windows", "winkey keyboard lock") {
            hits += 1;
            let mut v = self.config.win_key_lock;
            if pill_toggle(ui, &mut v, &tr(lang, "Win-Key Lock (In-Game)", "قفل زر Windows (أثناء اللعب)"), accent_col, style.text, is_rtl) {
                self.config.win_key_lock = v;
                if let Ok(mut s) = self.shared.lock() { s.win_key_lock = v; }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        }
        if matches("Prevent Sleep", "منع السكون", "sleep display idle controller") {
            hits += 1;
            let mut v = self.config.prevent_sleep;
            if pill_toggle(ui, &mut v, &tr(lang, "Prevent Sleep (In-Game)", "منع السكون (أثناء اللعب)"), accent_col, style.text, is_rtl) {
                self.config.prevent_sleep = v;
                if let Ok(mut s) = self.shared.lock() { s.prevent_sleep = v; }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        }
        if matches("Audio-Reactive Glass Rim", "حافة زجاجية متفاعلة", "audio rim pulse glow") {
            hits += 1;
            let mut v = self.config.audio_reactive_rim;
            if pill_toggle(ui, &mut v, &tr(lang, "Audio-Reactive Glass Rim", "حافة زجاجية متفاعلة مع الصوت"), accent_col, style.text, is_rtl) {
                self.config.audio_reactive_rim = v;
                if let Ok(mut s) = self.shared.lock() { s.audio_reactive_rim = v; }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        }
        if matches("Auto-Detect New Games", "اكتشاف الألعاب الجديدة", "detect scan manifest steam epic") {
            hits += 1;
            let mut v = self.config.auto_detect_games;
            if pill_toggle(ui, &mut v, &tr(lang, "Auto-Detect New Games", "اكتشاف الألعاب الجديدة تلقائياً"), accent_col, style.text, is_rtl) {
                self.config.auto_detect_games = v;
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        }
        if matches("Discord Rich Presence", "حالة Discord", "discord rpc ipc") {
            hits += 1;
            let mut v = self.config.discord_rpc_enabled;
            if pill_toggle(ui, &mut v, &tr(lang, "Discord Rich Presence (Local IPC)", "حالة Discord (محلي IPC)"), accent_col, style.text, is_rtl) {
                self.config.discord_rpc_enabled = v;
                if let Ok(mut s) = self.shared.lock() { s.discord_rpc_enabled = v; }
                if !v { crate::discord_ipc::clear_activity_async(); }
                let _ = save_config(&self.config);
                act.clicked_inside = true;
            }
        }
        if matches("Playtime Dashboard", "لوحة وقت اللعب", "heatmap stats top") {
            hits += 1;
            if menu_row(ui, lang, &tr(lang, "Open Playtime Dashboard", "فتح لوحة وقت اللعب"), "30d", style.title_accent) {
                self.playtime_dashboard_open = true;
                act.clicked_inside = true;
                act.instant_close = true;
                act.keep_open = false;
            }
        }
        if matches("Export Backup", "تصدير نسخة", "backup zip import") {
            hits += 1;
            if menu_row(ui, lang, &tr(lang, "Export Backup (.zip)", "تصدير نسخة (.zip)"), "", style.text) {
                self.pending_export_backup = true;
                act.clicked_inside = true;
                act.instant_close = true;
                act.keep_open = false;
            }
        }
        if matches("Glass Theme Hue Tint Frost", "لون الزجاج", "theme color preset blur") {
            hits += 1;
            if menu_row(ui, lang, &tr(lang, "Go to Appearance -> Glass Theme", "الانتقال إلى المظهر"), ">", style.title_accent) {
                self.settings_tab = SettingsTab::Appearance;
                self.settings_search.clear();
                act.clicked_inside = true;
                ctx.request_repaint();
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

// ============================================================================
// Reusable Modern Liquid Glass UI Primitives
// ============================================================================

fn draw_vertical_glass_divider(ui: &mut egui::Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, height.max(160.0)), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(255, 255, 255, 32),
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
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 15))
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 36),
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

/// Translucent glass pill text input (replaces dark opaque egui TextEdit rectangles).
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
    Frame::new()
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 20))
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
                    let col = if cresp.hovered() { Color32::WHITE } else { muted_col };
                    let s = Stroke::new(1.4_f32, col);
                    ui.painter().line_segment([Pos2::new(c.x - 3.2, c.y - 3.2), Pos2::new(c.x + 3.2, c.y + 3.2)], s);
                    ui.painter().line_segment([Pos2::new(c.x + 3.2, c.y - 3.2), Pos2::new(c.x - 3.2, c.y + 3.2)], s);
                    if cresp.clicked() {
                        buf.clear();
                        cleared = true;
                    }
                }
            });
        });
    (te_resp.expect("glass_text_input always creates TextEdit"), cleared)
}

/// Crisp vector-drawn circular close (`x`) button (never relies on font glyphs).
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
    let stroke = Stroke::new(1.5_f32, if resp.hovered() { Color32::WHITE } else { text_col });
    ui.painter().line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], stroke);
    ui.painter().line_segment([Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)], stroke);
    resp.clicked()
}

/// Collapsible section row with crisp vector chevron (`>` / `v`).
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
        (Pos2::new(rect.max.x - 6.0, rect.center().y), Align2::RIGHT_CENTER, rect.min.x + 12.0)
    } else {
        (Pos2::new(rect.min.x + 6.0, rect.center().y), Align2::LEFT_CENTER, rect.max.x - 12.0)
    };
    ui.painter().text(lbl_pos, lbl_align, label, FontId::proportional(11.0), text_col);
    let cy = rect.center().y;
    let st = Stroke::new(1.5_f32, text_col);
    if open {
        ui.painter().line_segment([Pos2::new(chev_x - 3.5, cy - 1.5), Pos2::new(chev_x, cy + 2.2)], st);
        ui.painter().line_segment([Pos2::new(chev_x, cy + 2.2), Pos2::new(chev_x + 3.5, cy - 1.5)], st);
    } else if is_rtl {
        ui.painter().line_segment([Pos2::new(chev_x + 2.0, cy - 3.5), Pos2::new(chev_x - 2.0, cy)], st);
        ui.painter().line_segment([Pos2::new(chev_x - 2.0, cy), Pos2::new(chev_x + 2.0, cy + 3.5)], st);
    } else {
        ui.painter().line_segment([Pos2::new(chev_x - 2.0, cy - 3.5), Pos2::new(chev_x + 2.0, cy)], st);
        ui.painter().line_segment([Pos2::new(chev_x + 2.0, cy), Pos2::new(chev_x - 2.0, cy + 3.5)], st);
    }
    resp.clicked()
}

/// Custom vector-drawn sidebar icons using `egui::Painter` stroke paths (zero missing-glyph boxes).
fn draw_sidebar_vector_icon(painter: &egui::Painter, c: Pos2, tab: SettingsTab, col: Color32) {
    let st = Stroke::new(1.45_f32, col);
    match tab {
        SettingsTab::Appearance => {
            // Faceted prism diamond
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
        SettingsTab::Performance => {
            // Crisp lightning bolt
            let p0 = Pos2::new(c.x + 1.2, c.y - 5.8);
            let p1 = Pos2::new(c.x - 3.2, c.y + 0.4);
            let p2 = Pos2::new(c.x + 0.6, c.y + 0.4);
            let p3 = Pos2::new(c.x - 1.2, c.y + 5.8);
            painter.line_segment([p0, p1], st);
            painter.line_segment([p1, p2], st);
            painter.line_segment([p2, p3], st);
        }
        SettingsTab::Controls => {
            // Mini gamepad outline + D-pad + buttons
            let body = Rect::from_center_size(c, Vec2::new(11.6, 7.6));
            painter.rect_stroke(body, CornerRadius::same(3), st, StrokeKind::Middle);
            painter.line_segment([Pos2::new(c.x - 3.8, c.y), Pos2::new(c.x - 1.2, c.y)], st);
            painter.line_segment([Pos2::new(c.x - 2.5, c.y - 1.3), Pos2::new(c.x - 2.5, c.y + 1.3)], st);
            painter.circle_filled(Pos2::new(c.x + 2.3, c.y - 1.0), 1.0, col);
            painter.circle_filled(Pos2::new(c.x + 3.7, c.y + 1.0), 1.0, col);
        }
        SettingsTab::Data => {
            // Stacked database / layers
            let top = Rect::from_center_size(Pos2::new(c.x, c.y - 3.2), Vec2::new(10.0, 3.6));
            painter.rect_stroke(top, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.line_segment([Pos2::new(c.x - 5.0, c.y + 0.6), Pos2::new(c.x + 5.0, c.y + 0.6)], st);
            painter.line_segment([Pos2::new(c.x - 4.4, c.y + 4.2), Pos2::new(c.x + 4.4, c.y + 4.2)], st);
            painter.line_segment([Pos2::new(c.x - 5.0, c.y - 1.4), Pos2::new(c.x - 5.0, c.y + 3.6)], st);
            painter.line_segment([Pos2::new(c.x + 5.0, c.y - 1.4), Pos2::new(c.x + 5.0, c.y + 3.6)], st);
        }
        SettingsTab::About => {
            // Clean circle with 'i'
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

/// Smooth theme-tinted Pill Toggle Switch (replaces plain checkboxes).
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

    let sw_w = 30.0_f32;
    let sw_h = 16.0_f32;
    let sw_rect = if is_rtl {
        Rect::from_center_size(Pos2::new(rect.min.x + 18.0, rect.center().y), Vec2::new(sw_w, sw_h))
    } else {
        Rect::from_center_size(Pos2::new(rect.max.x - 18.0, rect.center().y), Vec2::new(sw_w, sw_h))
    };

    let track_fill = if *value {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 210)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 34)
    };
    ui.painter().rect_filled(sw_rect, CornerRadius::same(8), track_fill);
    let knob_x = if *value { sw_rect.max.x - 8.0 } else { sw_rect.min.x + 8.0 };
    ui.painter().circle_filled(Pos2::new(knob_x, sw_rect.center().y), 5.8, Color32::WHITE);

    let (lbl_pos, lbl_align) = if is_rtl {
        (Pos2::new(rect.max.x - 6.0, rect.center().y), Align2::RIGHT_CENTER)
    } else {
        (Pos2::new(rect.min.x + 6.0, rect.center().y), Align2::LEFT_CENTER)
    };
    ui.painter().text(lbl_pos, lbl_align, label, FontId::proportional(11.0), text_col);
    changed
}

/// Visual mini monitor-frame card showing the Dock anchored on Left / Bottom / Right.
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
    ui.painter().rect_stroke(rect, CornerRadius::same(9), Stroke::new(1.0_f32, border), StrokeKind::Inside);

    // Mini monitor frame inside the card
    let mon = Rect::from_center_size(Pos2::new(rect.center().x, rect.min.y + 17.0), Vec2::new(34.0, 20.0));
    ui.painter().rect_stroke(
        mon,
        CornerRadius::same(3),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(220, 232, 255, 110)),
        StrokeKind::Inside,
    );
    let bar_col = if active { accent } else { Color32::from_rgba_unmultiplied(210, 224, 248, 160) };
    let bar = match edge {
        DockEdge::Bottom => Rect::from_center_size(Pos2::new(mon.center().x, mon.max.y - 3.5), Vec2::new(18.0, 3.0)),
        DockEdge::Left => Rect::from_center_size(Pos2::new(mon.min.x + 3.5, mon.center().y), Vec2::new(3.0, 12.0)),
        DockEdge::Right => Rect::from_center_size(Pos2::new(mon.max.x - 3.5, mon.center().y), Vec2::new(3.0, 12.0)),
    };
    ui.painter().rect_filled(bar, CornerRadius::same(2), bar_col);

    ui.painter().text(
        Pos2::new(rect.center().x, rect.max.y - 9.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.0),
        if active { Color32::WHITE } else { Color32::from_rgb(190, 206, 234) },
    );
    resp.clicked()
}

/// Compact mini Liquid Glass live preview strip at the top of Appearance.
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
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, (70.0 + cfg.glass_frost * 100.0) as u8)),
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
