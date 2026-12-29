use crate::app::{MenuMode, PrismDeckApp};
use crate::cover_art;
use crate::gamepad::ControllerFamily;
use crate::i18n::{tr, Language};
use crate::icons;
use crate::storage::{
    format_playtime, guess_companion_launcher, remove_cached_icon, save_config, save_sgdb_key,
    AppConfig, CaptureBackend, DockEdge, EntryCategory, GlassTheme, HotkeyConfig, SortOrder,
    DEFAULT_GAMEPAD_SUMMON_MASK,
};
use crate::ui::helpers::{ease_out_cubic, egui_key_to_vk, is_vertical_edge, truncate_str};
use crate::win_utils::{
    apply_stream_visibility, browse_folder, browse_game_file, browse_icon_file, focus_window,
    force_kill_by_exe_name, list_audio_output_devices, open_data_folder, open_folder_path,
    open_install_folder, open_path_or_file, open_releases_page, rebind_global_hotkey,
    rebind_quick_resume_hotkey, register_uri_protocol, set_autostart_enabled,
    set_suppress_hotkey_in_fullscreen, unregister_uri_protocol,
};
use egui::{
    Align2, Color32, Context, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

impl PrismDeckApp {
    pub(crate) fn menu_anchor(&self, slot: Pos2) -> (Align2, Pos2) {
        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        match self.dock_edge {
            DockEdge::Bottom => {
                let pad_x = 150.0_f32.min(vp_w * 0.45);
                (
                    Align2::CENTER_BOTTOM,
                    Pos2::new(
                        slot.x.clamp(pad_x, vp_w - pad_x),
                        (pill.min.y - 10.0).clamp(24.0, vp_h - 24.0),
                    ),
                )
            }
            DockEdge::Left => {
                let pad_y = 240.0_f32.min(vp_h * 0.45);
                (
                    Align2::LEFT_CENTER,
                    Pos2::new(pill.max.x + 10.0, slot.y.clamp(pad_y, vp_h - pad_y)),
                )
            }
            DockEdge::Right => {
                let pad_y = 240.0_f32.min(vp_h * 0.45);
                (
                    Align2::RIGHT_CENTER,
                    Pos2::new(pill.min.x - 10.0, slot.y.clamp(pad_y, vp_h - pad_y)),
                )
            }
        }
    }

    pub(crate) fn menu_slide_offset(&self, t: f32) -> Vec2 {
        let dist = (1.0 - t) * 14.0;
        match self.dock_edge {
            DockEdge::Bottom => Vec2::new(0.0, dist),
            DockEdge::Left => Vec2::new(-dist, 0.0),
            DockEdge::Right => Vec2::new(dist, 0.0),
        }
    }

    pub(crate) fn glass_menu_style(&self) -> GlassMenuStyle {
        let time = self.app_start.elapsed().as_secs_f32();
        GlassMenuStyle::from_config(&self.config, time)
    }

    pub(crate) fn draw_dock_menu(&mut self, ctx: &Context) {
        self.draw_settings_panel(ctx);
    }

    #[allow(dead_code)]
    fn _legacy_draw_dock_menu(&mut self, ctx: &Context) {
        let Some(pos) = self.dock_menu_pos else {
            return;
        };
        let just_opened = self.dock_menu_just_opened;
        self.dock_menu_just_opened = false;

        let mut keep_open = !self.dock_menu_closing;
        let mut instant_close = false;
        let mut menu_btn_clicked = false;
        let mut switch_edge: Option<DockEdge> = None;
        let mut new_theme: Option<GlassTheme> = None;

        let lang = self.config.language;
        let is_rtl = lang.is_rtl();
        let eased = ease_out_cubic(self.dock_menu_anim.clamp(0.0, 1.0));
        let (pivot, base_anchor) = self.menu_anchor(pos);
        let anchor = base_anchor + self.menu_slide_offset(eased);
        let (vp_w, vp_h) = self.vp_size();
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));
        let style = self.glass_menu_style();
        let max_scroll_h = match self.dock_edge {
            DockEdge::Bottom => (base_anchor.y - 28.0).max(200.0),
            DockEdge::Left | DockEdge::Right => (vp_h - 48.0).max(220.0),
        };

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
        let last_played_entry = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game && e.last_played_unix.is_some())
            .max_by_key(|e| e.last_played_unix.unwrap_or(0))
            .map(|e| (e.id.clone(), e.title.clone()));

        let connected_family = self
            .gamepad
            .connected_family
            .lock()
            .ok()
            .and_then(|g| *g);
        let recording_pad = self.gamepad.recording_combo.load(Ordering::Relaxed);
        let preview_mask = self.gamepad.preview_combo.load(Ordering::Relaxed);

        let area_id = if self.dock_menu_glass_mode {
            "prismdeck_dock_menu_glass"
        } else if self.dock_menu_sgdb_mode {
            "prismdeck_dock_menu_sgdb"
        } else {
            "prismdeck_dock_menu_main"
        };
        let area_resp = egui::Area::new(egui::Id::new(area_id))
            .pivot(pivot)
            .fixed_pos(anchor)
            .default_size(Vec2::new(290.0, max_scroll_h + 24.0))
            .constrain_to(constrain)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.multiply_opacity(eased);
                ui.spacing_mut().item_spacing.y = 1.5;
                let frame_resp = Frame::new()
                    .fill(style.fill)
                    .stroke(Stroke::new(1.0_f32, style.border))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::same(10))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 1,
                        color: style.halo,
                    })
                    .show(ui, |ui| {
                        ui.set_width(268.0);
                        paint_glass_menu_sheen(ui, style.sheen);

                        egui::ScrollArea::vertical()
                            .id_salt(area_id)
                            .max_height(max_scroll_h)
                            .auto_shrink([false, true])
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .show(ui, |ui| {
                                if self.dock_menu_collections_mode {
                                    if menu_row(ui, lang, &tr(lang, "< Back", "رجوع >"), "", style.muted) {
                                        self.dock_menu_collections_mode = false;
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    glass_divider(ui);
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Collections / Tabs",
                                            "المجموعات / التبويبات",
                                        ))
                                        .strong()
                                        .size(12.5)
                                        .color(style.text),
                                    );
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Switch with Tab or Ctrl+1..9",
                                            "التبديل عبر Tab أو Ctrl+1..9",
                                        ))
                                        .size(9.5)
                                        .color(style.muted),
                                    );
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_collection_buf)
                                                .hint_text(tr(lang, "New collection...", "مجموعة جديدة..."))
                                                .desired_width(172.0),
                                        );
                                        if side_chip(ui, &tr(lang, "Add", "إضافة"), false, 52.0)
                                            || (ui.input(|i| i.key_pressed(egui::Key::Enter))
                                                && !self.new_collection_buf.trim().is_empty())
                                        {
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
                                            menu_btn_clicked = true;
                                            ctx.request_repaint();
                                        }
                                    });
                                    glass_divider(ui);
                                    let mut remove_col: Option<String> = None;
                                    for col in &self.config.collections {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(col)
                                                    .size(11.5)
                                                    .color(style.text),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button(
                                                            egui::RichText::new("x")
                                                                .color(Color32::from_rgb(248, 113, 113)),
                                                        )
                                                        .clicked()
                                                    {
                                                        remove_col = Some(col.clone());
                                                        menu_btn_clicked = true;
                                                    }
                                                },
                                            );
                                        });
                                    }
                                        if let Some(rm) = remove_col {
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
                                            ctx.request_repaint();
                                        }
                                    glass_divider(ui);
                                    if menu_row(
                                        ui,
                                        lang,
                                        &tr(lang, "Auto-Categorize Library", "تصنيف المكتبة تلقائياً"),
                                        &tr(lang, "Offline", "محلي"),
                                        style.scan_accent,
                                    ) {
                                        self.auto_categorize_library();
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    return;
                                }

                                if self.dock_menu_sgdb_mode {
                                    if menu_row(ui, lang, &tr(lang, "< Back", "رجوع >"), "", style.muted) {
                                        self.dock_menu_sgdb_mode = false;
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    glass_divider(ui);
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(tr(
                                            lang,
                                            "SteamGridDB Cover Art (Opt-in)",
                                            "أغلفة SteamGridDB (اختياري)",
                                        ))
                                        .strong()
                                        .size(12.0)
                                        .color(style.text),
                                    );
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Offline until you click Fetch Art on a game.",
                                            "بدون اتصال حتى تضغط جلب الغلاف للعبة.",
                                        ))
                                        .size(9.8)
                                        .color(style.muted),
                                    );
                                    ui.add_space(4.0);
                                    let key_set = !self.config.steamgriddb_api_key.trim().is_empty();
                                    let status_txt = if key_set {
                                        tr(
                                            lang,
                                            "Status: Set (encrypted locally)",
                                            "الحالة: محفوظ (مشفّر محلياً)",
                                        )
                                    } else {
                                        tr(lang, "Status: Not set", "الحالة: غير مضبوط")
                                    };
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(status_txt).size(10.0).color(
                                            if key_set {
                                                Color32::from_rgb(110, 231, 183)
                                            } else {
                                                style.muted
                                            },
                                        ),
                                    );
                                    ui.add_space(3.0);
                                    let hint = if key_set {
                                        tr(lang, "Enter new key to replace", "أدخل مفتاحاً جديداً للاستبدال")
                                    } else {
                                        tr(
                                            lang,
                                            "API Key from steamgriddb.com",
                                            "مفتاح API من steamgriddb.com",
                                        )
                                    };
                                    let te = ui.add(
                                        egui::TextEdit::singleline(&mut self.sgdb_key_buf)
                                            .password(true)
                                            .hint_text(hint)
                                            .desired_width(246.0),
                                    );
                                    if te.has_focus() {
                                        menu_btn_clicked = true;
                                    }
                                    ui.add_space(2.0);
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Stored encrypted on this PC only - never share it.",
                                            "يُحفظ مشفّراً على هذا الجهاز فقط - لا تشاركه.",
                                        ))
                                        .size(9.2)
                                        .color(style.muted),
                                    );
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        if side_chip(ui, &tr(lang, "Save Key", "حفظ"), false, 122.0) {
                                            let trimmed = self.sgdb_key_buf.trim().to_string();
                                            match save_sgdb_key(&trimmed) {
                                                Ok(()) => {
                                                    self.config.steamgriddb_api_key = trimmed;
                                                    self.sgdb_key_buf.clear();
                                                    let _ = save_config(&self.config);
                                                    self.toast = Some((
                                                        tr(
                                                            lang,
                                                            "SteamGridDB key saved (DPAPI)",
                                                            "تم حفظ المفتاح (مشفّر)",
                                                        ),
                                                        Instant::now(),
                                                    ));
                                                    self.dock_menu_sgdb_mode = false;
                                                }
                                                Err(e) => {
                                                    self.toast = Some((
                                                        tr(
                                                            lang,
                                                            &format!("Key save failed: {e}"),
                                                            &format!("فشل حفظ المفتاح: {e}"),
                                                        ),
                                                        Instant::now(),
                                                    ));
                                                }
                                            }
                                            menu_btn_clicked = true;
                                        }
                                        if side_chip(ui, &tr(lang, "Clear", "مسح"), false, 120.0) {
                                            let _ = save_sgdb_key("");
                                            self.sgdb_key_buf.clear();
                                            self.config.steamgriddb_api_key.clear();
                                            let _ = save_config(&self.config);
                                            self.toast = Some((
                                                tr(lang, "SteamGridDB key cleared", "تم مسح المفتاح"),
                                                Instant::now(),
                                            ));
                                            menu_btn_clicked = true;
                                        }
                                    });
                                    return;
                                }
                                if self.dock_menu_glass_mode {
                                    if menu_row(ui, lang, &tr(lang, "< Back", "رجوع >"), "", style.muted) {
                                        self.dock_menu_glass_mode = false;
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    glass_divider(ui);
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Glass Color & Style",
                                            "لون الزجاج والنمط",
                                        ))
                                        .strong()
                                        .size(12.5)
                                        .color(style.text),
                                    );
                                    ui.add_space(4.0);

                                    for chunk in GlassTheme::ALL.chunks(3) {
                                        ui.horizontal(|ui| {
                                            for &theme in chunk {
                                                let active = self.config.glass_theme == theme;
                                                if theme_chip(
                                                    ui,
                                                    lang,
                                                    theme,
                                                    self.config.glass_custom_hue,
                                                    active,
                                                    82.0,
                                                ) {
                                                    new_theme = Some(theme);
                                                    menu_btn_clicked = true;
                                                }
                                            }
                                        });
                                    }

                                    glass_divider(ui);
                                    let mut changed = false;

                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(tr(
                                            lang,
                                            &format!("Custom Hue: {:.0} deg", self.config.glass_custom_hue),
                                            &format!("درجة اللون: {:.0}°", self.config.glass_custom_hue),
                                        ))
                                        .size(10.5)
                                        .color(style.muted),
                                    );
                                    if ui
                                        .add(
                                            egui::Slider::new(
                                                &mut self.config.glass_custom_hue,
                                                0.0..=360.0,
                                            )
                                            .show_value(false),
                                        )
                                        .changed()
                                    {
                                        self.config.glass_theme = GlassTheme::Custom;
                                        if self.config.glass_tint < 0.28 {
                                            self.config.glass_tint = 0.45;
                                        }
                                        changed = true;
                                        menu_btn_clicked = true;
                                    }

                                    ui.add_space(3.0);
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(tr(
                                            lang,
                                            &format!("Color Tint: {:.0}%", self.config.glass_tint * 100.0),
                                            &format!("شدّة اللون: {:.0}%", self.config.glass_tint * 100.0),
                                        ))
                                        .size(10.5)
                                        .color(style.muted),
                                    );
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut self.config.glass_tint, 0.0..=0.85)
                                                .show_value(false),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                        menu_btn_clicked = true;
                                    }

                                    ui.add_space(3.0);
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(tr(
                                            lang,
                                            &format!("Blur Frost: {:.0}%", self.config.glass_frost * 100.0),
                                            &format!("تمويه الضباب: {:.0}%", self.config.glass_frost * 100.0),
                                        ))
                                        .size(10.5)
                                        .color(style.muted),
                                    );
                                    if ui
                                        .add(
                                            egui::Slider::new(
                                                &mut self.config.glass_frost,
                                                0.15..=1.0,
                                            )
                                            .show_value(false),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                        menu_btn_clicked = true;
                                    }

                                    if changed {
                                        let _ = save_config(&self.config);
                                        ctx.request_repaint();
                                    }

                                    glass_divider(ui);
                                    let mut rim_val = self.config.audio_reactive_rim;
                                    if ui
                                        .checkbox(
                                            &mut rim_val,
                                            egui::RichText::new(tr(
                                                lang,
                                                "Audio-Reactive Glass Rim",
                                                "حافة زجاجية متفاعلة مع الصوت",
                                            ))
                                            .size(11.0)
                                            .color(style.text),
                                        )
                                        .changed()
                                    {
                                        self.config.audio_reactive_rim = rim_val;
                                        if let Ok(mut s) = self.shared.lock() {
                                            s.audio_reactive_rim = rim_val;
                                            if !rim_val {
                                                s.audio_peak = 0.0;
                                            }
                                        }
                                        let _ = save_config(&self.config);
                                        menu_btn_clicked = true;
                                    }

                                    glass_divider(ui);
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(tr(lang, "Glass Presets", "إعدادات الزجاج المحفوظة"))
                                            .size(10.5)
                                            .color(style.muted),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_preset_buf)
                                                .hint_text(tr(lang, "Preset name...", "اسم الإعداد..."))
                                                .desired_width(134.0),
                                        );
                                        if side_chip(ui, &tr(lang, "Save", "حفظ"), false, 46.0) {
                                            let pname = self.new_preset_buf.trim().to_string();
                                            let final_name = if pname.is_empty() {
                                                format!("Preset {}", self.config.glass_presets.len() + 1)
                                            } else {
                                                pname
                                            };
                                            self.config
                                                .glass_presets
                                                .retain(|p| !p.name.eq_ignore_ascii_case(&final_name));
                                            self.config.glass_presets.push(crate::storage::GlassPreset {
                                                name: final_name,
                                                theme: self.config.glass_theme,
                                                custom_hue: self.config.glass_custom_hue,
                                                tint: self.config.glass_tint,
                                                frost: self.config.glass_frost,
                                            });
                                            self.new_preset_buf.clear();
                                            let _ = save_config(&self.config);
                                            menu_btn_clicked = true;
                                        }
                                        if side_chip(ui, &tr(lang, "Copy", "نسخ"), false, 46.0) {
                                            let preset = crate::storage::GlassPreset {
                                                name: "Current".to_string(),
                                                theme: self.config.glass_theme,
                                                custom_hue: self.config.glass_custom_hue,
                                                tint: self.config.glass_tint,
                                                frost: self.config.glass_frost,
                                            };
                                            if let Ok(js) = serde_json::to_string(&preset) {
                                                ctx.copy_text(js);
                                                self.toast = Some((
                                                    tr(lang, "Glass preset JSON copied", "تم نسخ إعداد الزجاج"),
                                                    Instant::now(),
                                                ));
                                            }
                                            menu_btn_clicked = true;
                                        }
                                    });
                                    let mut load_preset: Option<crate::storage::GlassPreset> = None;
                                    let mut del_preset: Option<String> = None;
                                    for p in &self.config.glass_presets {
                                        ui.horizontal(|ui| {
                                            if side_chip(ui, &truncate_str(&p.name, 18), false, 194.0) {
                                                load_preset = Some(p.clone());
                                                menu_btn_clicked = true;
                                            }
                                            if ui.small_button("x").clicked() {
                                                del_preset = Some(p.name.clone());
                                                menu_btn_clicked = true;
                                            }
                                        });
                                    }
                                    if let Some(lp) = load_preset {
                                        self.config.glass_theme = lp.theme;
                                        self.config.glass_custom_hue = lp.custom_hue;
                                        self.config.glass_tint = lp.tint;
                                        self.config.glass_frost = lp.frost;
                                        let _ = save_config(&self.config);
                                        ctx.request_repaint();
                                    }
                                    if let Some(dp) = del_preset {
                                        self.config.glass_presets.retain(|p| p.name != dp);
                                        let _ = save_config(&self.config);
                                        ctx.request_repaint();
                                    }

                                    glass_divider(ui);
                                    if menu_row(
                                        ui,
                                        lang,
                                        &tr(lang, "Reset Glass", "إعادة ضبط الزجاج"),
                                        &tr(lang, "Default", "افتراضي"),
                                        style.text,
                                    ) {
                                        self.config.glass_theme = GlassTheme::Adaptive;
                                        self.config.glass_custom_hue = 205.0;
                                        self.config.glass_tint = 0.34;
                                        self.config.glass_frost = 0.78;
                                        let _ = save_config(&self.config);
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    return;
                                }

                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("PrismDeck")
                                            .strong()
                                            .size(13.0)
                                            .color(style.title_accent),
                                    );
                                    ui.label(
                                        egui::RichText::new("BETA")
                                            .strong()
                                            .size(9.0)
                                            .color(Color32::from_rgb(250, 204, 21)),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "v{} | {}g / {}l / {}",
                                                    env!("CARGO_PKG_VERSION"),
                                                    games_count,
                                                    launchers_count,
                                                    format_playtime(total_secs)
                                                ))
                                                .size(9.5)
                                                .color(style.muted),
                                            );
                                        },
                                    );
                                });
                                glass_divider(ui);

                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Add Game / Launcher...", "إضافة لعبة أو مشغّل..."),
                                    "",
                                    style.text,
                                ) {
                                    self.pending_browse = true;
                                    menu_btn_clicked = true;
                                    instant_close = true;
                                    keep_open = false;
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Scan PC for Games...", "فحص الجهاز بحثاً عن الألعاب..."),
                                    &tr(lang, "All", "الكل"),
                                    style.scan_accent,
                                ) {
                                    self.run_library_scan(ctx);
                                    menu_btn_clicked = true;
                                    instant_close = true;
                                    keep_open = false;
                                }
                                if let Some((last_id, last_title)) = last_played_entry {
                                    if menu_row(
                                        ui,
                                        lang,
                                        &format!(
                                            "{} {}",
                                            tr(lang, "Resume", "متابعة"),
                                            truncate_str(&last_title, 18)
                                        ),
                                        &tr(lang, "Last", "آخر"),
                                        style.title_accent,
                                    ) {
                                        self.launch_game(&last_id, self.current_pill_rect().center());
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                }
                                if games_count >= 2
                                    && menu_row(
                                        ui,
                                        lang,
                                        &tr(lang, "Surprise Me", "اختيار عشوائي"),
                                        &tr(lang, "Spin", "تدوير"),
                                        style.text,
                                    )
                                {
                                    self.start_roulette();
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }

                                glass_divider(ui);
                                ui.horizontal(|ui| {
                                    let left_txt = if is_rtl {
                                        self.config.glass_theme.label_for(lang)
                                    } else {
                                        tr(lang, "Glass Color", "لون الزجاج")
                                    };
                                    let right_txt = if is_rtl {
                                        tr(lang, "Glass Color", "لون الزجاج")
                                    } else {
                                        self.config.glass_theme.label_for(lang)
                                    };
                                    ui.label(
                                        egui::RichText::new(left_txt)
                                            .size(10.0)
                                            .color(if is_rtl { style.text } else { style.muted }),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(right_txt).size(10.0).color(
                                                    if is_rtl { style.muted } else { style.text },
                                                ),
                                            );
                                        },
                                    );
                                });
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.5;
                                    for &theme in &[
                                        GlassTheme::Adaptive,
                                        GlassTheme::Aurora,
                                        GlassTheme::Prism,
                                        GlassTheme::Violet,
                                        GlassTheme::Rose,
                                        GlassTheme::Emerald,
                                        GlassTheme::Amber,
                                        GlassTheme::Frost,
                                    ] {
                                        let active = self.config.glass_theme == theme;
                                        if color_swatch_dot(
                                            ui,
                                            lang,
                                            theme,
                                            self.config.glass_custom_hue,
                                            active,
                                        ) {
                                            new_theme = Some(theme);
                                            menu_btn_clicked = true;
                                        }
                                    }
                                });
                                let glass_chev = if is_rtl { "<" } else { ">" };
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Glass Style & Blur...", "لون الزجاج والتمويه..."),
                                    glass_chev,
                                    style.text,
                                ) {
                                    self.dock_menu_glass_mode = true;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                let sgdb_hint = if self.config.steamgriddb_api_key.trim().is_empty() {
                                    tr(lang, "Off", "معطّل")
                                } else {
                                    tr(lang, "On", "مفعّل")
                                };
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "SteamGridDB Key...", "مفتاح SteamGridDB..."),
                                    &sgdb_hint,
                                    style.text,
                                ) {
                                    self.sgdb_key_buf.clear();
                                    self.dock_menu_sgdb_mode = true;
                                    menu_btn_clicked = true;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    ctx.request_repaint();
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Manage Collections...", "إدارة المجموعات..."),
                                    ">",
                                    style.text,
                                ) {
                                    self.dock_menu_collections_mode = true;
                                    menu_btn_clicked = true;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    ctx.request_repaint();
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Playtime Dashboard...", "لوحة وقت اللعب..."),
                                    "30d",
                                    style.title_accent,
                                ) {
                                    self.playtime_dashboard_open = true;
                                    menu_btn_clicked = true;
                                    instant_close = true;
                                    keep_open = false;
                                }

                                ui.add_space(2.0);
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(lang, "Sort Order", "ترتيب الألعاب"))
                                        .size(10.0)
                                        .color(style.muted),
                                );
                                ui.horizontal(|ui| {
                                    let w = 61.0;
                                    for (ord, en, ar) in [
                                        (SortOrder::Custom, "Custom", "مخصص"),
                                        (SortOrder::RecentlyPlayed, "Recent", "الأحدث"),
                                        (SortOrder::MostPlayed, "Played", "الأكثر"),
                                        (SortOrder::Alphabetical, "A-Z", "أ-ي"),
                                    ] {
                                        if side_chip(ui, &tr(lang, en, ar), self.config.sort_order == ord, w) {
                                            self.config.sort_order = ord;
                                            let _ = save_config(&self.config);
                                            menu_btn_clicked = true;
                                        }
                                    }
                                });

                                glass_divider(ui);
                                ui.horizontal(|ui| {
                                    let w = 83.0;
                                    if side_chip(
                                        ui,
                                        &tr(lang, "Left", "يسار"),
                                        self.dock_edge == DockEdge::Left,
                                        w,
                                    ) {
                                        switch_edge = Some(DockEdge::Left);
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                    if side_chip(
                                        ui,
                                        &tr(lang, "Bottom", "أسفل"),
                                        self.dock_edge == DockEdge::Bottom,
                                        w,
                                    ) {
                                        switch_edge = Some(DockEdge::Bottom);
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                    if side_chip(
                                        ui,
                                        &tr(lang, "Right", "يمين"),
                                        self.dock_edge == DockEdge::Right,
                                        w,
                                    ) {
                                        switch_edge = Some(DockEdge::Right);
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                });

                                glass_divider(ui);
                                let mut autostart_val = self.autostart_cached;
                                if ui
                                    .checkbox(
                                        &mut autostart_val,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Start with Windows",
                                            "التشغيل مع Windows",
                                        ))
                                        .color(style.text),
                                    )
                                    .changed()
                                {
                                    if set_autostart_enabled(autostart_val).is_ok() {
                                        self.autostart_cached = autostart_val;
                                    }
                                    menu_btn_clicked = true;
                                }
                                let mut stream_val = self.config.show_in_streams;
                                if ui
                                    .checkbox(
                                        &mut stream_val,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Appear in Live Streams",
                                            "الظهور في البث المباشر",
                                        ))
                                        .color(style.text),
                                    )
                                    .changed()
                                {
                                    self.config.show_in_streams = stream_val;
                                    apply_stream_visibility(
                                        self.hwnd_raw.load(Ordering::Relaxed),
                                        stream_val,
                                    );
                                    if let Ok(mut s) = self.shared.lock() {
                                        s.show_in_streams = stream_val;
                                    }
                                    self.capture_backdrop_now();
                                    let _ = save_config(&self.config);
                                    menu_btn_clicked = true;
                                }
                                let blur_hint = if self.config.show_in_streams {
                                    tr(
                                        lang,
                                        "Live tab blur: PrintWindow (off = live capture)",
                                        "تمويه النوافذ: PrintWindow (إيقاف = مباشر)",
                                    )
                                } else if self.config.capture_backend == CaptureBackend::Wgc {
                                    tr(
                                        lang,
                                        "Live tab blur: WGC GPU (hidden from streams)",
                                        "تمويه النوافذ: WGC GPU (مخفي عن البث)",
                                    )
                                } else {
                                    tr(
                                        lang,
                                        "Live tab blur: 4fps BitBlt (hidden from streams)",
                                        "تمويه النوافذ: BitBlt 4fps (مخفي عن البث)",
                                    )
                                };
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(blur_hint).size(9.5).color(style.muted),
                                );
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    let w = 124.0;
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
                                        menu_btn_clicked = true;
                                    }
                                    if side_chip(
                                        ui,
                                        &tr(lang, "WGC (GPU)", "WGC (GPU)"),
                                        self.config.capture_backend == CaptureBackend::Wgc,
                                        w,
                                    ) {
                                        self.config.capture_backend = CaptureBackend::Wgc;
                                        if let Ok(mut s) = self.shared.lock() {
                                            s.capture_backend = CaptureBackend::Wgc;
                                        }
                                        let _ = save_config(&self.config);
                                        menu_btn_clicked = true;
                                    }
                                });
                                let mut fs_guard = self.config.fullscreen_guard;
                                if ui
                                    .checkbox(
                                        &mut fs_guard,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Fullscreen Guard (DND)",
                                            "حماية ملء الشاشة (DND)",
                                        ))
                                        .color(style.text),
                                    )
                                    .changed()
                                {
                                    self.config.fullscreen_guard = fs_guard;
                                    set_suppress_hotkey_in_fullscreen(
                                        fs_guard && self.config.suppress_hotkey_in_fullscreen,
                                    );
                                    if let Ok(mut s) = self.shared.lock() {
                                        s.fullscreen_guard = fs_guard;
                                    }
                                    let _ = save_config(&self.config);
                                    menu_btn_clicked = true;
                                }
                                if self.config.fullscreen_guard {
                                    let mut sup_hk = self.config.suppress_hotkey_in_fullscreen;
                                    if ui
                                        .checkbox(
                                            &mut sup_hk,
                                            egui::RichText::new(tr(
                                                lang,
                                                "  Suppress Hotkey in Fullscreen",
                                                "  تعطيل الاختصار في ملء الشاشة",
                                            ))
                                            .size(10.6)
                                            .color(style.muted),
                                        )
                                        .changed()
                                    {
                                        self.config.suppress_hotkey_in_fullscreen = sup_hk;
                                        set_suppress_hotkey_in_fullscreen(sup_hk);
                                        let _ = save_config(&self.config);
                                        menu_btn_clicked = true;
                                    }
                                }
                                let mut wkl_val = self.config.win_key_lock;
                                if ui
                                    .checkbox(
                                        &mut wkl_val,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Win-Key Lock (In-Game)",
                                            "قفل زر Windows (أثناء اللعب)",
                                        ))
                                        .color(style.text),
                                    )
                                    .changed()
                                {
                                    self.config.win_key_lock = wkl_val;
                                    if let Ok(mut s) = self.shared.lock() {
                                        s.win_key_lock = wkl_val;
                                    }
                                    crate::sys_auto::sync_win_key_lock(
                                        wkl_val && !self.running_ids_cache.is_empty(),
                                    );
                                    let _ = save_config(&self.config);
                                    menu_btn_clicked = true;
                                }
                                let mut sleep_val = self.config.prevent_sleep;
                                if ui
                                    .checkbox(
                                        &mut sleep_val,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Prevent Sleep (In-Game)",
                                            "منع السكون (أثناء اللعب)",
                                        ))
                                        .color(style.text),
                                    )
                                    .changed()
                                {
                                    self.config.prevent_sleep = sleep_val;
                                    if let Ok(mut s) = self.shared.lock() {
                                        s.prevent_sleep = sleep_val;
                                    }
                                    crate::sys_auto::sync_prevent_sleep(
                                        sleep_val && !self.running_ids_cache.is_empty(),
                                    );
                                    let _ = save_config(&self.config);
                                    menu_btn_clicked = true;
                                }
                                let mut qr_val = self.config.quick_resume_enabled;
                                let qr_label = tr(
                                    lang,
                                    &format!("Quick-Resume ({})", self.config.quick_resume_hotkey.display()),
                                    &format!("استئناف سريع ({})", self.config.quick_resume_hotkey.display()),
                                );
                                if ui
                                    .checkbox(&mut qr_val, egui::RichText::new(qr_label).color(style.text))
                                    .changed()
                                {
                                    self.config.quick_resume_enabled = qr_val;
                                    rebind_quick_resume_hotkey(qr_val, self.config.quick_resume_hotkey);
                                    let _ = save_config(&self.config);
                                    menu_btn_clicked = true;
                                }
                                let mut smart_mon = self.config.smart_monitor_summon;
                                if ui
                                    .checkbox(
                                        &mut smart_mon,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Smart Multi-Monitor Summon",
                                            "استدعاء ذكي على شاشة المؤشر",
                                        ))
                                        .color(style.text),
                                    )
                                    .changed()
                                {
                                    self.config.smart_monitor_summon = smart_mon;
                                    let _ = save_config(&self.config);
                                    menu_btn_clicked = true;
                                }
                                let mut rpc_val = self.config.discord_rpc_enabled;
                                if ui
                                    .checkbox(
                                        &mut rpc_val,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Discord Rich Presence (Local IPC)",
                                            "حالة Discord (محلي IPC)",
                                        ))
                                        .color(style.text),
                                    )
                                    .changed()
                                {
                                    self.config.discord_rpc_enabled = rpc_val;
                                    if let Ok(mut s) = self.shared.lock() {
                                        s.discord_rpc_enabled = rpc_val;
                                    }
                                    if !rpc_val {
                                        crate::discord_ipc::clear_activity_async();
                                    }
                                    let _ = save_config(&self.config);
                                    menu_btn_clicked = true;
                                }
                                let mut uri_val = self.uri_protocol_cached;
                                if ui
                                    .checkbox(
                                        &mut uri_val,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Register prismdeck:// URI",
                                            "تسجيل بروتوكول prismdeck://",
                                        ))
                                        .color(style.text),
                                    )
                                    .changed()
                                {
                                    let res = if uri_val {
                                        register_uri_protocol()
                                    } else {
                                        unregister_uri_protocol()
                                    };
                                    match res {
                                        Ok(()) => {
                                            self.uri_protocol_cached = uri_val;
                                            self.toast = Some((
                                                if uri_val {
                                                    tr(lang, "Registered prismdeck:// protocol", "تم تسجيل بروتوكول prismdeck://")
                                                } else {
                                                    tr(lang, "Unregistered prismdeck:// protocol", "تم إلغاء تسجيل prismdeck://")
                                                },
                                                Instant::now(),
                                            ));
                                        }
                                        Err(e) => {
                                            self.toast = Some((format!("URI reg failed: {e}"), Instant::now()));
                                        }
                                    }
                                    menu_btn_clicked = true;
                                }

                                // Customizable Global Hotkey Recorder
                                if self.recording_hotkey {
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Press Ctrl/Alt/Shift + Key (Esc cancel)",
                                            "اضغط Ctrl/Alt/Shift + مفتاح (Esc للإلغاء)",
                                        ))
                                        .size(10.2)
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
                                                        if modifiers.ctrl
                                                            || modifiers.alt
                                                            || modifiers.shift
                                                            || is_fn
                                                        {
                                                            captured = Some(HotkeyConfig {
                                                                ctrl: modifiers.ctrl
                                                                    || modifiers.command,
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
                                        menu_btn_clicked = true;
                                    } else if let Some(new_hk) = captured {
                                        self.config.hotkey = new_hk;
                                        self.recording_hotkey = false;
                                        rebind_global_hotkey(new_hk);
                                        let _ = save_config(&self.config);
                                        self.toast = Some((
                                            tr(
                                                lang,
                                                &format!("Hotkey set to {}", new_hk.display()),
                                                &format!("تم تعيين الاختصار: {}", new_hk.display()),
                                            ),
                                            Instant::now(),
                                        ));
                                        menu_btn_clicked = true;
                                    }
                                } else {
                                    let hk_label = tr(
                                        lang,
                                        &format!("Hotkey: {}", self.config.hotkey.display()),
                                        &format!("الاختصار: {}", self.config.hotkey.display()),
                                    );
                                    let hint_txt = if self.hotkey_warning {
                                        tr(lang, "Busy!", "مشغول!")
                                    } else {
                                        tr(lang, "Rebind", "تغيير")
                                    };
                                    let hk_col = if self.hotkey_warning {
                                        Color32::from_rgb(248, 113, 113)
                                    } else {
                                        style.text
                                    };
                                    if menu_row(ui, lang, &hk_label, &hint_txt, hk_col) {
                                        self.recording_hotkey = true;
                                        self.gamepad.recording_combo.store(false, Ordering::Relaxed);
                                        menu_btn_clicked = true;
                                        focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                        ctx.request_repaint();
                                    }
                                }

                                // Multi-Controller Family Readout & Remappable Summon Combo
                                let disp_family = connected_family.unwrap_or(ControllerFamily::Xbox);
                                if recording_pad {
                                    let hold_txt = if preview_mask != 0 {
                                        tr(
                                            lang,
                                            &format!("Holding: {} (release)", disp_family.format_combo(preview_mask)),
                                            &format!("مضغوط: {} (أفلت للحفظ)", disp_family.format_combo(preview_mask)),
                                        )
                                    } else {
                                        tr(
                                            lang,
                                            "Hold 2+ pad buttons, release (Esc cancel)",
                                            "اضغط زِرّين أو أكثر باليد ثم أفلت (Esc)",
                                        )
                                    };
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(hold_txt)
                                            .size(9.8)
                                            .color(Color32::from_rgb(250, 204, 21)),
                                    );
                                    ui.horizontal(|ui| {
                                        if side_chip(ui, &tr(lang, "Cancel", "إلغاء"), false, 122.0) {
                                            self.gamepad
                                                .recording_combo
                                                .store(false, Ordering::Relaxed);
                                            self.gamepad.preview_combo.store(0, Ordering::Relaxed);
                                            menu_btn_clicked = true;
                                        }
                                        if side_chip(ui, &tr(lang, "Default", "افتراضي"), false, 120.0) {
                                            self.config.gamepad_summon_mask =
                                                DEFAULT_GAMEPAD_SUMMON_MASK;
                                            self.gamepad.summon_mask.store(
                                                DEFAULT_GAMEPAD_SUMMON_MASK,
                                                Ordering::Relaxed,
                                            );
                                            self.gamepad
                                                .recording_combo
                                                .store(false, Ordering::Relaxed);
                                            self.gamepad.preview_combo.store(0, Ordering::Relaxed);
                                            let _ = save_config(&self.config);
                                            menu_btn_clicked = true;
                                        }
                                    });
                                } else {
                                    let combo_txt = disp_family
                                        .format_combo(self.config.gamepad_summon_mask);
                                    let pad_label = match connected_family {
                                        Some(fam) => format!(
                                            "{}: {combo_txt}",
                                            fam.display_name(lang)
                                        ),
                                        None => tr(
                                            lang,
                                            &format!("Pad: {combo_txt}"),
                                            &format!("اليد: {combo_txt}"),
                                        ),
                                    };
                                    let pad_hint = tr(lang, "Rebind", "تغيير");
                                    if menu_row(ui, lang, &pad_label, &pad_hint, style.text) {
                                        self.recording_hotkey = false;
                                        self.gamepad.preview_combo.store(0, Ordering::Relaxed);
                                        self.gamepad.recording_combo.store(true, Ordering::Relaxed);
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    if let Some(fam) = connected_family {
                                        align_label(
                                            ui,
                                            is_rtl,
                                            egui::RichText::new(fam.nav_hint(lang))
                                                .size(9.0)
                                                .color(style.muted),
                                        );
                                    }
                                }

                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    let w = 124.0;
                                    if side_chip(ui, &tr(lang, "Export Backup", "تصدير نسخة"), false, w) {
                                        self.pending_export_backup = true;
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                    if side_chip(ui, &tr(lang, "Import Backup", "استيراد نسخة"), false, w) {
                                        self.pending_import_backup = true;
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                });

                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    let w = 61.0;
                                    if side_chip(ui, &tr(lang, "Data", "ملفات"), false, w) {
                                        open_data_folder();
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if side_chip(ui, &tr(lang, "Updates", "تحديث"), false, w) {
                                        open_releases_page();
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if side_chip(ui, &self.config.language.label(), false, w) {
                                        self.config.language = self.config.language.toggle();
                                        let _ = save_config(&self.config);
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    if side_chip(ui, &tr(lang, "Hide", "إخفاء"), false, w) {
                                        self.set_open(false, ctx);
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                });

                                glass_divider(ui);
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Quit PrismDeck", "إغلاق PrismDeck"),
                                    "",
                                    Color32::from_rgb(248, 113, 113),
                                ) {
                                    self.pending_quit = true;
                                    menu_btn_clicked = true;
                                    instant_close = true;
                                    keep_open = false;
                                }
                                ui.add_space(2.0);
                            });
                    });
                let _ = frame_resp;
            });

        if let Some(theme) = new_theme {
            self.apply_glass_theme(theme, ctx);
        }
        if let Some(edge) = switch_edge {
            self.switch_dock_edge(ctx, edge, None);
        }
        if !self.dock_menu_closing && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.recording_hotkey {
                self.recording_hotkey = false;
            } else if recording_pad {
                self.gamepad.recording_combo.store(false, Ordering::Relaxed);
                self.gamepad.preview_combo.store(0, Ordering::Relaxed);
            } else if self.dock_menu_sgdb_mode {
                self.dock_menu_sgdb_mode = false;
            } else if self.dock_menu_collections_mode {
                self.dock_menu_collections_mode = false;
            } else if self.dock_menu_glass_mode {
                self.dock_menu_glass_mode = false;
            } else {
                keep_open = false;
            }
        }
        if !just_opened
            && !self.dock_menu_closing
            && !menu_btn_clicked
            && ctx.input(|i| i.pointer.primary_clicked() || i.pointer.secondary_clicked())
        {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !area_resp.response.rect.expand(4.0).contains(p) {
                    keep_open = false;
                }
            }
        }
        if !keep_open {
            if instant_close {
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

    pub(crate) fn draw_entry_menu(&mut self, ctx: &Context) {
        let Some(menu) = self.entry_menu.take() else {
            return;
        };
        let Some(idx) = self.config.entries.iter().position(|e| e.id == menu.entry_id) else {
            return;
        };

        let lang = self.config.language;
        let is_rtl = lang.is_rtl();
        let mut keep_open = !self.entry_menu_closing;
        let mut instant_close = false;
        let mut menu_btn_clicked = false;
        let mut menu = menu;
        let just_opened = menu.just_opened;
        menu.just_opened = false;

        let mut remove_id: Option<String> = None;
        let mut reorder_dir: Option<isize> = None;
        let mut dirty = false;

        let eased = ease_out_cubic(self.entry_menu_anim.clamp(0.0, 1.0));
        let (pivot, base_anchor) = self.menu_anchor(menu.pos);
        let anchor = base_anchor + self.menu_slide_offset(eased);
        let (vp_w, vp_h) = self.vp_size();
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));
        let style = self.glass_menu_style();
        let vertical = is_vertical_edge(self.dock_edge);

        let mut launch_now_id: Option<String> = None;
        let is_running = self.running_ids_cache.contains(&menu.entry_id);
        let hwnd_owner = self.hwnd_raw.load(Ordering::Relaxed);

        let area_resp = egui::Area::new(egui::Id::new("prismdeck_entry_menu"))
            .pivot(pivot)
            .fixed_pos(anchor)
            .constrain_to(constrain)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.multiply_opacity(eased);
                ui.spacing_mut().item_spacing.y = 1.5;
                Frame::new()
                    .fill(style.fill)
                    .stroke(Stroke::new(1.0_f32, style.border))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::same(10))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 1,
                        color: style.halo,
                    })
                    .show(ui, |ui| {
                        ui.set_width(232.0);
                        paint_glass_menu_sheen(ui, style.sheen);
                        let entry = &mut self.config.entries[idx];

                        match menu.mode {
                            MenuMode::Main => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(&entry.title)
                                        .strong()
                                        .size(13.0)
                                        .color(Color32::from_rgb(242, 246, 255)),
                                );
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        &format!(
                                            "{}  |  {} launches",
                                            format_playtime(entry.total_play_secs),
                                            entry.launch_count
                                        ),
                                        &format!(
                                            "{}  |  {} تشغيل",
                                            format_playtime(entry.total_play_secs),
                                            entry.launch_count
                                        ),
                                    ))
                                    .size(10.5)
                                    .color(Color32::from_rgb(142, 158, 190)),
                                );
                                glass_divider(ui);

                                if is_running {
                                    let kill_target = entry
                                        .tracked_process
                                        .clone()
                                        .or_else(|| entry.exe_name.clone());
                                    if let Some(exe) = kill_target {
                                        if menu_row(
                                            ui,
                                            lang,
                                            &tr(lang, "Force Kill", "إنهاء إجباري"),
                                            &tr(lang, "Running", "يعمل"),
                                            Color32::from_rgb(248, 113, 113),
                                        ) {
                                            let _ = force_kill_by_exe_name(&exe);
                                            menu_btn_clicked = true;
                                            keep_open = false;
                                        }
                                    }
                                } else if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Launch", "تشغيل"),
                                    &tr(lang, "Click", "نقر"),
                                    Color32::from_rgb(125, 211, 252),
                                ) {
                                    launch_now_id = Some(entry.id.clone());
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }

                                if self.broken_entry_ids.contains(&entry.id) {
                                    if menu_row(
                                        ui,
                                        lang,
                                        &tr(lang, "Relocate .exe...", "تحديد موقع .exe..."),
                                        "!",
                                        Color32::from_rgb(250, 204, 21),
                                    ) {
                                        if let Some(new_path) = browse_game_file(hwnd_owner) {
                                            let path_str = new_path.to_string_lossy().to_string();
                                            entry.target = path_str.clone();
                                            entry.is_uri = false;
                                            entry.working_dir = new_path
                                                .parent()
                                                .map(|p| p.to_string_lossy().to_string());
                                            entry.exe_name = new_path
                                                .file_name()
                                                .map(|n| n.to_string_lossy().to_ascii_lowercase());
                                            entry.icon_path = Some(path_str);
                                            let extracted = icons::extract_icon_fresh(entry);
                                            entry.accent_rgb = extracted.accent;
                                            let tex = icons::rgba_to_texture(
                                                ctx,
                                                &entry.id,
                                                &extracted.rgba,
                                            );
                                            self.textures.insert(entry.id.clone(), tex);
                                            self.broken_entry_ids.remove(&entry.id);
                                            dirty = true;
                                            self.toast = Some((
                                                tr(lang, "Relocated game executable", "تم تحديث مسار اللعبة"),
                                                Instant::now(),
                                            ));
                                        }
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                }
                                let pin_lbl = if entry.pinned {
                                    tr(lang, "Unpin from Front", "إلغاء التثبيت")
                                } else {
                                    tr(lang, "Pin to Front", "تثبيت في المقدمة")
                                };
                                if !entry.notes.trim().is_empty() {
                                    align_label(
                                        ui,
                                        is_rtl,
                                        egui::RichText::new(truncate_str(entry.notes.trim(), 34))
                                            .italics()
                                            .size(10.0)
                                            .color(Color32::from_rgb(167, 210, 245)),
                                    );
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &pin_lbl,
                                    if entry.pinned { "*" } else { "" },
                                    Color32::from_rgb(250, 204, 21),
                                ) {
                                    entry.pinned = !entry.pinned;
                                    dirty = true;
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Rename Icon...", "إعادة التسمية..."),
                                    "F2",
                                    Color32::from_rgb(230, 238, 252),
                                ) {
                                    menu.mode = MenuMode::Rename;
                                    menu.input_buf = entry.title.clone();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Open Install Folder", "فتح مجلد التثبيت"),
                                    "",
                                    Color32::from_rgb(210, 222, 242),
                                ) {
                                    if !open_install_folder(entry) {
                                        self.toast = Some((
                                            tr(
                                                lang,
                                                "Install folder not found",
                                                "لم يُعثر على مجلد التثبيت",
                                            ),
                                            Instant::now(),
                                        ));
                                    }
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                                if let Some(ref save_d) = entry.save_dir {
                                    if !save_d.trim().is_empty()
                                        && menu_row(
                                            ui,
                                            lang,
                                            &tr(lang, "Open Save Folder", "فتح مجلد الحفظ"),
                                            "",
                                            Color32::from_rgb(210, 222, 242),
                                        )
                                    {
                                        if !open_folder_path(save_d) {
                                            self.toast = Some((
                                                tr(
                                                    lang,
                                                    "Save folder not found",
                                                    "لم يُعثر على مجلد الحفظ",
                                                ),
                                                Instant::now(),
                                            ));
                                        }
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if !save_d.trim().is_empty()
                                        && menu_row(
                                            ui,
                                            lang,
                                            &tr(lang, "Backup Saves Now", "نسخ الحفظ الآن"),
                                            "ZIP",
                                            Color32::from_rgb(167, 243, 208),
                                        )
                                    {
                                        match crate::backup::backup_game_saves(&entry.id, save_d) {
                                            Ok(_) => {
                                                self.toast = Some((
                                                    tr(lang, "Save backup created (last 3 kept)", "تم نسخ ملفات الحفظ"),
                                                    Instant::now(),
                                                ));
                                            }
                                            Err(e) => {
                                                self.toast = Some((format!("Backup failed: {e}"), Instant::now()));
                                            }
                                        }
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                }
                                if let Some(ref cfg_d) = entry.config_dir {
                                    if !cfg_d.trim().is_empty()
                                        && menu_row(
                                            ui,
                                            lang,
                                            &tr(lang, "Open Config / Mods", "فتح الإعدادات / المودات"),
                                            "",
                                            Color32::from_rgb(210, 222, 242),
                                        )
                                    {
                                        if !open_path_or_file(cfg_d) {
                                            self.toast = Some((
                                                tr(lang, "Config / Mods path not found", "لم يُعثر على المسار"),
                                                Instant::now(),
                                            ));
                                        }
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                }
                                let opt_chev = if is_rtl { "<" } else { ">" };
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Options", "خيارات"),
                                    opt_chev,
                                    Color32::from_rgb(210, 222, 242),
                                ) {
                                    menu.mode = MenuMode::Options;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                glass_divider(ui);
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Remove", "إزالة"),
                                    "",
                                    Color32::from_rgb(248, 113, 113),
                                ) {
                                    remove_id = Some(entry.id.clone());
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                            }
                            MenuMode::Options => {
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "< Back", "رجوع >"),
                                    "",
                                    Color32::from_rgb(160, 178, 210),
                                ) {
                                    menu.mode = MenuMode::Main;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                glass_divider(ui);

                                let toggle_label = match entry.category {
                                    EntryCategory::Game => {
                                        tr(lang, "Move to Launchers", "نقل إلى المشغّلات")
                                    }
                                    EntryCategory::Launcher => {
                                        tr(lang, "Move to Games", "نقل إلى الألعاب")
                                    }
                                };
                                if menu_row(
                                    ui,
                                    lang,
                                    &toggle_label,
                                    "",
                                    Color32::from_rgb(230, 238, 252),
                                ) {
                                    entry.category = match entry.category {
                                        EntryCategory::Game => EntryCategory::Launcher,
                                        EntryCategory::Launcher => EntryCategory::Game,
                                    };
                                    dirty = true;
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Launch Arguments...", "معاملات التشغيل..."),
                                    "",
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditArgs;
                                    menu.input_buf = entry.args.clone();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Tracked Process (.exe)...", "تتبّع العملية (.exe)..."),
                                    "",
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditTrackedExe;
                                    menu.input_buf =
                                        entry.tracked_process.clone().unwrap_or_default();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Genre Tag...", "وسم التصنيف..."),
                                    "",
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditTag;
                                    menu.input_buf = entry.tag.clone().unwrap_or_default();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Save Folder...", "مجلد الحفظ..."),
                                    "",
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditSaveDir;
                                    menu.input_buf = entry.save_dir.clone().unwrap_or_default();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Config / Mods...", "الإعدادات / المودات..."),
                                    "",
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditConfigDir;
                                    menu.input_buf = entry.config_dir.clone().unwrap_or_default();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                let notes_hint = if entry.notes.trim().is_empty() { "" } else { "Set" };
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Quick Notes...", "ملاحظات سريعة..."),
                                    notes_hint,
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditNotes;
                                    menu.input_buf = entry.notes.clone();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                let off_txt = tr(lang, "Off", "معطّل");
                                let sweeper_hint = entry
                                    .auto_close_launcher
                                    .as_deref()
                                    .filter(|s| !s.trim().is_empty())
                                    .unwrap_or(&off_txt);
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Auto-close Launcher...", "إغلاق المشغّل تلقائياً..."),
                                    sweeper_hint,
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditSweeper;
                                    menu.input_buf = entry
                                        .auto_close_launcher
                                        .clone()
                                        .or_else(|| {
                                            guess_companion_launcher(entry).map(str::to_string)
                                        })
                                        .unwrap_or_default();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                let pre_hint = entry
                                    .pre_launch_cmd
                                    .as_deref()
                                    .filter(|s| !s.trim().is_empty())
                                    .map(|_| tr(lang, "Set", "مضبوط"))
                                    .unwrap_or_else(|| tr(lang, "Off", "معطّل"));
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Pre-Launch Command...", "أمر قبل التشغيل..."),
                                    &pre_hint,
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditPreLaunch;
                                    menu.input_buf = entry.pre_launch_cmd.clone().unwrap_or_default();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                let post_hint = entry
                                    .post_exit_cmd
                                    .as_deref()
                                    .filter(|s| !s.trim().is_empty())
                                    .map(|_| tr(lang, "Set", "مضبوط"))
                                    .unwrap_or_else(|| tr(lang, "Off", "معطّل"));
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Post-Exit Command...", "أمر بعد الإغلاق..."),
                                    &post_hint,
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditPostExit;
                                    menu.input_buf = entry.post_exit_cmd.clone().unwrap_or_default();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if ui
                                    .checkbox(
                                        &mut entry.auto_high_perf_power,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Auto High Perf Power Plan",
                                            "وضع الأداء العالي تلقائياً",
                                        ))
                                        .size(11.3)
                                        .color(Color32::from_rgb(220, 230, 246)),
                                    )
                                    .changed()
                                {
                                    dirty = true;
                                    menu_btn_clicked = true;
                                }
                                if ui
                                    .checkbox(
                                        &mut entry.enable_hdr,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Auto Windows HDR",
                                            "تفعيل HDR تلقائياً",
                                        ))
                                        .size(11.3)
                                        .color(Color32::from_rgb(220, 230, 246)),
                                    )
                                    .changed()
                                {
                                    dirty = true;
                                    menu_btn_clicked = true;
                                }
                                if !entry.is_uri {
                                    if ui
                                        .checkbox(
                                            &mut entry.disable_fso,
                                            egui::RichText::new(tr(
                                                lang,
                                                "Disable Fullscreen Opt. (FSO)",
                                                "تعطيل تحسينات ملء الشاشة",
                                            ))
                                            .size(11.3)
                                            .color(Color32::from_rgb(220, 230, 246)),
                                        )
                                        .changed()
                                    {
                                        let _ = crate::sys_auto::set_disable_fso_for_exe(
                                            &entry.target,
                                            entry.disable_fso,
                                        );
                                        dirty = true;
                                        menu_btn_clicked = true;
                                    }
                                }
                                let dm_hint = if entry.display_mode.is_some()
                                    || entry.cpu_affinity_mask.is_some()
                                {
                                    tr(lang, "Set", "مضبوط")
                                } else {
                                    tr(lang, "Off", "معطّل")
                                };
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Display & CPU Affinity...", "الشاشة وأنوية المعالج..."),
                                    &dm_hint,
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    let dm_str = entry
                                        .display_mode
                                        .map(|d| format!("{}x{}@{}", d.width, d.height, d.refresh_hz))
                                        .unwrap_or_default();
                                    let aff_str = entry
                                        .cpu_affinity_mask
                                        .map(|m| format!("0x{m:X}"))
                                        .unwrap_or_default();
                                    menu.input_buf = format!("{dm_str} | {aff_str}");
                                    menu.mode = MenuMode::EditDisplayAffinity;
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                let audio_hint = entry
                                    .audio_output_device_name
                                    .as_deref()
                                    .map(|n| truncate_str(n, 14))
                                    .unwrap_or_else(|| tr(lang, "Default", "افتراضي").to_string());
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Audio Output...", "مخرج الصوت..."),
                                    &audio_hint,
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    self.audio_devices_cache = list_audio_output_devices();
                                    menu.mode = MenuMode::EditAudioDevice;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                let comp_hint = entry
                                    .companion_app
                                    .as_deref()
                                    .filter(|s| !s.trim().is_empty())
                                    .map(|_| tr(lang, "Set", "مضبوط"))
                                    .unwrap_or_else(|| tr(lang, "Off", "معطّل"));
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Companion App...", "تطبيق مرافق..."),
                                    &comp_hint,
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditCompanionApp;
                                    menu.input_buf = entry.companion_app.clone().unwrap_or_default();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if ui
                                    .checkbox(
                                        &mut entry.focus_audio,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Focus Audio (Duck Others)",
                                            "تركيز الصوت (خفض البقية)",
                                        ))
                                        .size(11.3)
                                        .color(Color32::from_rgb(220, 230, 246)),
                                    )
                                    .changed()
                                {
                                    dirty = true;
                                    menu_btn_clicked = true;
                                }
                                if entry
                                    .save_dir
                                    .as_deref()
                                    .map(|s| !s.trim().is_empty())
                                    .unwrap_or(false)
                                {
                                    if ui
                                        .checkbox(
                                            &mut entry.auto_backup_saves,
                                            egui::RichText::new(tr(
                                                lang,
                                                "Auto-Backup Saves on Exit",
                                                "نسخ الحفظ تلقائياً عند الإغلاق",
                                            ))
                                            .size(11.3)
                                            .color(Color32::from_rgb(220, 230, 246)),
                                        )
                                        .changed()
                                    {
                                        dirty = true;
                                        menu_btn_clicked = true;
                                    }
                                }
                                ui.horizontal(|ui| {
                                    if side_chip(
                                        ui,
                                        &tr(lang, "Custom Icon...", "أيقونة..."),
                                        false,
                                        78.0,
                                    ) {
                                        if let Some(icon_file) = browse_icon_file(hwnd_owner) {
                                            if let Some(extracted) =
                                                icons::apply_custom_icon(&entry.id, &icon_file)
                                            {
                                                entry.accent_rgb = extracted.accent;
                                                let tex = icons::rgba_to_texture(
                                                    ctx,
                                                    &entry.id,
                                                    &extracted.rgba,
                                                );
                                                self.textures.insert(entry.id.clone(), tex);
                                                dirty = true;
                                                self.toast = Some((
                                                    tr(
                                                        lang,
                                                        &format!("Updated icon for {}", entry.title),
                                                        &format!("تم تحديث أيقونة {}", entry.title),
                                                    ),
                                                    Instant::now(),
                                                ));
                                            }
                                        }
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    if side_chip(ui, &tr(lang, "Fetch Art", "جلب غلاف"), false, 68.0) {
                                        let key = self.config.steamgriddb_api_key.clone();
                                        if key.trim().is_empty() {
                                            self.toast = Some((
                                                tr(
                                                    lang,
                                                    "Add SteamGridDB API key in Dock Menu first",
                                                    "أضف مفتاح SteamGridDB من القائمة أولاً",
                                                ),
                                                Instant::now(),
                                            ));
                                        } else {
                                            let eid = entry.id.clone();
                                            let title = entry.title.clone();
                                            let slot = Arc::clone(&self.cover_art_result);
                                            let ctx_bg = ctx.clone();
                                            self.toast = Some((
                                                tr(
                                                    lang,
                                                    &format!("Fetching art for {title}..."),
                                                    &format!("جارٍ جلب غلاف {title}..."),
                                                ),
                                                Instant::now(),
                                            ));
                                            std::thread::spawn(move || {
                                                let res = cover_art::fetch_cover_art(&title, &key);
                                                if let Ok(mut g) = slot.lock() {
                                                    *g = Some((eid, res));
                                                }
                                                ctx_bg.request_repaint();
                                            });
                                        }
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    if side_chip(ui, &tr(lang, "Reset", "إعادة"), false, 58.0) {
                                        let extracted = icons::extract_icon_fresh(entry);
                                        entry.accent_rgb = extracted.accent;
                                        let tex =
                                            icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
                                        self.textures.insert(entry.id.clone(), tex);
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                });
                                glass_divider(ui);
                                ui.horizontal(|ui| {
                                    if ui
                                        .checkbox(
                                            &mut entry.run_as_admin,
                                            tr(lang, "Admin", "مسؤول"),
                                        )
                                        .changed()
                                    {
                                        dirty = true;
                                        menu_btn_clicked = true;
                                    }
                                    if ui
                                        .checkbox(
                                            &mut entry.high_priority,
                                            tr(lang, "High CPU", "أولوية عالية"),
                                        )
                                        .changed()
                                    {
                                        dirty = true;
                                        menu_btn_clicked = true;
                                    }
                                });
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    let (prev_lbl, next_lbl) = if vertical {
                                        (tr(lang, "Up", "أعلى"), tr(lang, "Down", "أسفل"))
                                    } else {
                                        (
                                            tr(lang, "Move Left", "تحريك يساراً"),
                                            tr(lang, "Move Right", "تحريك يميناً"),
                                        )
                                    };
                                    if side_chip(ui, &prev_lbl, false, 104.0) {
                                        reorder_dir = Some(-1);
                                        dirty = true;
                                        menu_btn_clicked = true;
                                    }
                                    if side_chip(ui, &next_lbl, false, 104.0) {
                                        reorder_dir = Some(1);
                                        dirty = true;
                                        menu_btn_clicked = true;
                                    }
                                });
                                glass_divider(ui);
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Reset Playtime...", "تصفير وقت اللعب..."),
                                    "",
                                    Color32::from_rgb(252, 211, 77),
                                ) {
                                    menu.mode = MenuMode::ConfirmReset;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                            }
                            MenuMode::Rename => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Rename Icon (Enter to save)",
                                        "إعادة التسمية (Enter للحفظ)",
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(205)),
                                );
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .desired_width(196.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    te.request_focus();
                                    let len = menu.input_buf.chars().count();
                                    if let Some(mut state) =
                                        egui::TextEdit::load_state(ui.ctx(), te.id)
                                    {
                                        state.cursor.set_char_range(Some(
                                            egui::text::CCursorRange::two(
                                                egui::text::CCursor::new(0),
                                                egui::text::CCursor::new(len),
                                            ),
                                        ));
                                        state.store(ui.ctx(), te.id);
                                    }
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let t = menu.input_buf.trim();
                                        if !t.is_empty() {
                                            entry.title = t.to_string();
                                            dirty = true;
                                        }
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditArgs => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Launch Args (e.g. -dx11 -novid)",
                                        "معاملات التشغيل (مثل -dx11 -novid)",
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(190)),
                                );
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .desired_width(196.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        entry.args = menu.input_buf.trim().to_string();
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditTrackedExe => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Process Name (e.g. Cyberpunk2077.exe)",
                                        "اسم العملية (مثل Cyberpunk2077.exe)",
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(190)),
                                );
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .desired_width(196.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let val = menu.input_buf.trim();
                                        entry.tracked_process = if val.is_empty() {
                                            None
                                        } else {
                                            Some(val.to_ascii_lowercase())
                                        };
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditTag => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Collection / Tag",
                                        "المجموعة / الوسم",
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(190)),
                                );
                                let quick_cols = self.config.collections.clone();
                                if !quick_cols.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        for col in &quick_cols {
                                            let active = entry.matches_collection(col);
                                            if side_chip(ui, col, active, 100.0) {
                                                let mut next_tags = entry.effective_tags();
                                                if active {
                                                    next_tags.retain(|t| !t.eq_ignore_ascii_case(col));
                                                } else {
                                                    next_tags.push(col.clone());
                                                }
                                                entry.tag = next_tags.first().cloned();
                                                entry.tags = next_tags;
                                                entry.manual_tags = true;
                                                dirty = true;
                                                menu_btn_clicked = true;
                                            }
                                        }
                                    });
                                    ui.add_space(3.0);
                                }
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .hint_text(tr(lang, "Or custom tag...", "أو وسم مخصص..."))
                                        .desired_width(196.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Add", "إضافة")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let val = menu.input_buf.trim();
                                        if !val.is_empty() {
                                            let s = val.to_string();
                                            let mut next_tags = entry.effective_tags();
                                            if !next_tags.iter().any(|t| t.eq_ignore_ascii_case(&s)) {
                                                next_tags.push(s.clone());
                                            }
                                            entry.tag = next_tags.first().cloned();
                                            entry.tags = next_tags;
                                            entry.manual_tags = true;
                                            if !self
                                                .config
                                                .collections
                                                .iter()
                                                .any(|c| c.eq_ignore_ascii_case(&s))
                                            {
                                                self.config.collections.push(s);
                                            }
                                            menu.input_buf.clear();
                                            dirty = true;
                                        }
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Clear", "مسح")).clicked() {
                                        entry.tag = None;
                                        entry.tags.clear();
                                        entry.manual_tags = false;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditSaveDir => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Save / Config Folder",
                                        "مجلد الحفظ والإعدادات",
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(190)),
                                );
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .desired_width(204.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Browse...", "تصفّح...")).clicked() {
                                        if let Some(folder) =
                                            browse_folder(hwnd_owner, "Select Save / Config Folder")
                                        {
                                            menu.input_buf = folder.to_string_lossy().to_string();
                                        }
                                        menu_btn_clicked = true;
                                    }
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let val = menu.input_buf.trim();
                                        entry.save_dir = if val.is_empty() {
                                            None
                                        } else {
                                            Some(val.to_string())
                                        };
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditConfigDir => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Config / Mods Folder or .ini Path",
                                        "مجلد المودات أو ملف الإعدادات (.ini)",
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(190)),
                                );
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .desired_width(204.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Browse...", "تصفح...")).clicked() {
                                        if let Some(folder) =
                                            browse_folder(hwnd_owner, "Select Config / Mods Folder")
                                        {
                                            menu.input_buf = folder.to_string_lossy().to_string();
                                        }
                                        menu_btn_clicked = true;
                                    }
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let val = menu.input_buf.trim();
                                        entry.config_dir = if val.is_empty() {
                                            None
                                        } else {
                                            Some(val.to_string())
                                        };
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditNotes => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Quick Notes (mods, codes, progress)",
                                        "ملاحظات سريعة (مودات، أكواد، تقدم)",
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(190)),
                                );
                                let te = ui.add(
                                    egui::TextEdit::multiline(&mut menu.input_buf)
                                        .desired_rows(3)
                                        .desired_width(208.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked() {
                                        entry.notes = menu.input_buf.trim().to_string();
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Clear", "مسح")).clicked() {
                                        entry.notes.clear();
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditSweeper => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Auto-close Launcher 15s after exit",
                                        "إغلاق المشغّل بعد 15 ث من الخروج",
                                    ))
                                    .size(11.2)
                                    .color(Color32::from_gray(205)),
                                );
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(
                                        "e.g. epicgameslauncher.exe, eadesktop.exe, upc.exe",
                                    )
                                    .size(9.5)
                                    .color(Color32::from_rgb(138, 152, 182)),
                                );
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .desired_width(204.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let val = menu.input_buf.trim();
                                        entry.auto_close_launcher = if val.is_empty() {
                                            None
                                        } else {
                                            Some(val.to_ascii_lowercase())
                                        };
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Disable", "تعطيل")).clicked() {
                                        entry.auto_close_launcher = None;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditPreLaunch => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Pre-Launch Command / Script",
                                        "أمر / سكربت قبل التشغيل",
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(205)),
                                );
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .desired_width(204.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let val = menu.input_buf.trim();
                                        entry.pre_launch_cmd = if val.is_empty() {
                                            None
                                        } else {
                                            Some(val.to_string())
                                        };
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Clear", "مسح")).clicked() {
                                        entry.pre_launch_cmd = None;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditPostExit => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Post-Exit Command / Script",
                                        "أمر / سكربت بعد الإغلاق",
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(205)),
                                );
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .desired_width(204.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let val = menu.input_buf.trim();
                                        entry.post_exit_cmd = if val.is_empty() {
                                            None
                                        } else {
                                            Some(val.to_string())
                                        };
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Clear", "مسح")).clicked() {
                                        entry.post_exit_cmd = None;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditAudioDevice => {
                                if menu_row(ui, lang, &tr(lang, "< Back", "رجوع >"), "", Color32::from_rgb(160, 178, 210)) {
                                    menu.mode = MenuMode::Options;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                glass_divider(ui);
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Per-Game Audio Output",
                                        "مخرج الصوت للعبة",
                                    ))
                                    .strong()
                                    .size(11.5)
                                    .color(Color32::from_rgb(230, 238, 252)),
                                );
                                ui.add_space(2.0);
                                let active_lbl = tr(lang, "Active", "نشط");
                                let is_def = entry.audio_output_device_id.is_none();
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "System Default", "افتراضي النظام"),
                                    if is_def { &active_lbl } else { "" },
                                    if is_def {
                                        Color32::from_rgb(125, 211, 252)
                                    } else {
                                        Color32::from_rgb(220, 230, 246)
                                    },
                                ) {
                                    entry.audio_output_device_id = None;
                                    entry.audio_output_device_name = None;
                                    dirty = true;
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                                egui::ScrollArea::vertical()
                                    .max_height(150.0)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        for dev in &self.audio_devices_cache {
                                            let active = entry.audio_output_device_id.as_deref()
                                                == Some(dev.id.as_str());
                                            if menu_row(
                                                ui,
                                                lang,
                                                &truncate_str(&dev.name, 26),
                                                if active { &active_lbl } else { "" },
                                                if active {
                                                    Color32::from_rgb(125, 211, 252)
                                                } else {
                                                    Color32::from_rgb(220, 230, 246)
                                                },
                                            ) {
                                                entry.audio_output_device_id = Some(dev.id.clone());
                                                entry.audio_output_device_name = Some(dev.name.clone());
                                                dirty = true;
                                                menu_btn_clicked = true;
                                                keep_open = false;
                                            }
                                        }
                                    });
                            }
                            MenuMode::EditDisplayAffinity => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Display Mode | CPU Mask",
                                        "دقة الشاشة | قناع المعالج",
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(205)),
                                );
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new("e.g. 1920x1080@144 | 0xFF")
                                        .size(9.5)
                                        .color(Color32::from_rgb(138, 152, 182)),
                                );
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .desired_width(204.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let parts: Vec<&str> = menu.input_buf.split('|').collect();
                                        let dm_raw = parts.first().copied().unwrap_or("").trim();
                                        let aff_raw = parts.get(1).copied().unwrap_or("").trim();

                                        entry.display_mode = parse_display_mode_str(dm_raw);
                                        entry.cpu_affinity_mask = parse_affinity_mask_str(aff_raw);
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Clear", "مسح")).clicked() {
                                        entry.display_mode = None;
                                        entry.cpu_affinity_mask = None;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditCompanionApp => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        "Companion App (.exe to launch with game)",
                                        "تطبيق مرافق (يُشغّل مع اللعبة)",
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(205)),
                                );
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .desired_width(204.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                if ui
                                    .checkbox(
                                        &mut entry.companion_close_on_exit,
                                        egui::RichText::new(tr(
                                            lang,
                                            "Close companion when game exits",
                                            "إغلاق التطبيق عند خروج اللعبة",
                                        ))
                                        .size(10.8)
                                        .color(Color32::from_rgb(200, 214, 238)),
                                    )
                                    .changed()
                                {
                                    dirty = true;
                                    menu_btn_clicked = true;
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(tr(lang, "Browse...", "تصفح...")).clicked() {
                                        if let Some(p) = browse_game_file(hwnd_owner) {
                                            menu.input_buf = p.to_string_lossy().to_string();
                                        }
                                        menu_btn_clicked = true;
                                    }
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let val = menu.input_buf.trim();
                                        entry.companion_app = if val.is_empty() {
                                            None
                                        } else {
                                            Some(val.to_string())
                                        };
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Clear", "مسح")).clicked() {
                                        entry.companion_app = None;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::ConfirmReset => {
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(tr(
                                        lang,
                                        &format!("Reset {} playtime?", entry.title),
                                        &format!("تصفير وقت لعب {}؟", entry.title),
                                    ))
                                    .color(Color32::from_rgb(252, 211, 77)),
                                );
                                ui.horizontal(|ui| {
                                    if ui
                                        .button(
                                            egui::RichText::new(tr(
                                                lang,
                                                "Confirm Reset",
                                                "تأكيد التصفير",
                                            ))
                                            .color(Color32::from_rgb(248, 113, 113)),
                                        )
                                        .clicked()
                                    {
                                        entry.total_play_secs = 0;
                                        entry.last_played_unix = None;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                        }
                    });
            });

        if !self.entry_menu_closing && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            keep_open = false;
        }
        if !just_opened
            && !self.entry_menu_closing
            && !menu_btn_clicked
            && (menu.mode == MenuMode::Main || menu.mode == MenuMode::Options)
            && ctx.input(|i| i.pointer.primary_clicked() || i.pointer.secondary_clicked())
        {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !area_resp.response.rect.expand(4.0).contains(p) {
                    keep_open = false;
                }
            }
        }

        if let Some(id) = launch_now_id {
            instant_close = true;
            self.launch_game(&id, menu.pos);
        }

        if let Some(dir) = reorder_dir {
            let _ = self.move_entry_in_category(&menu.entry_id, dir);
        }
        if let Some(id) = remove_id {
            instant_close = true;
            self.config.entries.retain(|e| e.id != id);
            self.textures.remove(&id);
            remove_cached_icon(&id);
            dirty = true;
        }
        if dirty {
            let _ = save_config(&self.config);
        }
        if keep_open {
            self.entry_menu = Some(menu);
        } else if !instant_close {
            self.entry_menu_closing = true;
            self.entry_menu = Some(menu);
            ctx.request_repaint();
        } else {
            self.entry_menu_closing = false;
            self.entry_menu_anim = 0.0;
        }
    }
}

pub(crate) struct GlassMenuStyle {
    pub(crate) fill: Color32,
    pub(crate) border: Color32,
    pub(crate) halo: Color32,
    pub(crate) sheen: Color32,
    pub(crate) text: Color32,
    pub(crate) muted: Color32,
    pub(crate) title_accent: Color32,
    pub(crate) scan_accent: Color32,
}

impl GlassMenuStyle {
    fn from_config(cfg: &AppConfig, time: f32) -> Self {
        let theme = cfg.glass_theme;
        let is_light = theme == GlassTheme::Frost;
        let tint_rgb = if theme == GlassTheme::Aurora {
            let phase = time * 0.55;
            [
                (phase.sin() * 0.35 + 0.55).clamp(0.0, 1.0),
                ((phase + 2.09).sin() * 0.32 + 0.62).clamp(0.0, 1.0),
                ((phase + 4.18).sin() * 0.32 + 0.68).clamp(0.0, 1.0),
            ]
        } else {
            theme.rgb(cfg.glass_custom_hue)
        };
        let t_amt = if theme == GlassTheme::Adaptive {
            0.08
        } else {
            cfg.glass_tint.clamp(0.18, 0.72) * 0.48
        };
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let mix = |a: f32, b: f32, k: f32| a * (1.0 - k) + b * k;

        if is_light {
            Self {
                fill: Color32::from_rgba_unmultiplied(54, 68, 92, 228),
                border: Color32::from_rgba_unmultiplied(240, 248, 255, 168),
                halo: Color32::from_rgba_unmultiplied(210, 228, 255, 82),
                sheen: Color32::from_rgba_unmultiplied(255, 255, 255, 42),
                text: Color32::from_rgb(246, 250, 255),
                muted: Color32::from_rgb(198, 212, 236),
                title_accent: Color32::from_rgb(218, 236, 255),
                scan_accent: Color32::from_rgb(167, 243, 208),
            }
        } else {
            let base = [0.055_f32, 0.075, 0.128];
            let fr = to_u8(mix(base[0], tint_rgb[0], t_amt));
            let fg = to_u8(mix(base[1], tint_rgb[1], t_amt));
            let fb = to_u8(mix(base[2], tint_rgb[2], t_amt));
            let br = to_u8(mix(
                0.82,
                tint_rgb[0],
                if theme == GlassTheme::Adaptive { 0.0 } else { 0.62 },
            ));
            let bg = to_u8(mix(
                0.90,
                tint_rgb[1],
                if theme == GlassTheme::Adaptive { 0.0 } else { 0.62 },
            ));
            let bb = to_u8(mix(
                1.0,
                tint_rgb[2],
                if theme == GlassTheme::Adaptive { 0.0 } else { 0.62 },
            ));
            let hr = to_u8(tint_rgb[0]);
            let hg = to_u8(tint_rgb[1]);
            let hb = to_u8(tint_rgb[2]);
            Self {
                fill: Color32::from_rgba_unmultiplied(fr, fg, fb, 232),
                border: Color32::from_rgba_unmultiplied(br, bg, bb, 108),
                halo: Color32::from_rgba_unmultiplied(
                    hr,
                    hg,
                    hb,
                    if theme == GlassTheme::Adaptive { 55 } else { 80 },
                ),
                sheen: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                text: Color32::from_rgb(236, 244, 255),
                muted: Color32::from_rgb(152, 168, 198),
                title_accent: Color32::from_rgb(
                    to_u8(mix(0.68, tint_rgb[0], 0.55)),
                    to_u8(mix(0.88, tint_rgb[1], 0.55)),
                    to_u8(mix(1.0, tint_rgb[2], 0.55)),
                ),
                scan_accent: Color32::from_rgb(167, 243, 208),
            }
        }
    }
}

pub(crate) fn align_label(ui: &mut egui::Ui, is_rtl: bool, text: egui::RichText) {
    if is_rtl {
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 13.5),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.label(text);
            },
        );
    } else {
        ui.label(text);
    }
}

pub(crate) fn paint_glass_menu_sheen(ui: &egui::Ui, sheen: Color32) {
    let rect = ui.max_rect().expand(6.0);
    let soft_alpha = sheen.a().min(20);
    let top_band = Rect::from_min_max(
        Pos2::new(rect.min.x + 1.0, rect.min.y + 1.0),
        Pos2::new(rect.max.x - 1.0, (rect.min.y + 14.0).min(rect.max.y)),
    );
    ui.painter().rect_filled(
        top_band,
        CornerRadius {
            nw: 14,
            ne: 14,
            sw: 0,
            se: 0,
        },
        Color32::from_rgba_unmultiplied(sheen.r(), sheen.g(), sheen.b(), soft_alpha),
    );
    ui.painter().line_segment(
        [
            Pos2::new(rect.min.x + 18.0, rect.min.y + 0.5),
            Pos2::new(rect.max.x - 18.0, rect.min.y + 0.5),
        ],
        Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 58)),
    );
}

pub(crate) fn glass_divider(ui: &mut egui::Ui) {
    ui.add_space(3.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(255, 255, 255, 30),
    );
    ui.add_space(3.0);
}

pub(crate) fn menu_row(
    ui: &mut egui::Ui,
    lang: Language,
    label: &str,
    hint: &str,
    color: Color32,
) -> bool {
    let desired = Vec2::new(ui.available_width(), 20.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(7),
            Color32::from_rgba_unmultiplied(255, 255, 255, 30),
        );
    }
    let is_rtl = lang.is_rtl();
    let (label_pos, label_align, hint_pos, hint_align) = if is_rtl {
        (
            Pos2::new(rect.max.x - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            Pos2::new(rect.min.x + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
        )
    } else {
        (
            Pos2::new(rect.min.x + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            Pos2::new(rect.max.x - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
        )
    };
    ui.painter()
        .text(label_pos, label_align, label, FontId::proportional(11.8), color);
    if !hint.is_empty() {
        ui.painter().text(
            hint_pos,
            hint_align,
            hint,
            FontId::proportional(10.0),
            Color32::from_rgb(138, 154, 184),
        );
    }
    resp.clicked()
}

pub(crate) fn color_swatch_dot(
    ui: &mut egui::Ui,
    lang: Language,
    theme: GlassTheme,
    custom_hue: f32,
    active: bool,
) -> bool {
    let size = 21.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let c = rect.center();
    let r = if active {
        8.6
    } else if resp.hovered() {
        8.2
    } else {
        7.4
    };
    if theme == GlassTheme::Aurora {
        ui.painter()
            .circle_filled(c, r, Color32::from_rgb(96, 165, 250));
        ui.painter().circle_filled(
            Pos2::new(c.x + r * 0.25, c.y + r * 0.2),
            r * 0.62,
            Color32::from_rgb(232, 121, 249),
        );
        ui.painter().circle_filled(
            Pos2::new(c.x - r * 0.28, c.y - r * 0.22),
            r * 0.45,
            Color32::from_rgb(56, 224, 210),
        );
    } else if theme == GlassTheme::Adaptive {
        ui.painter()
            .circle_filled(c, r, Color32::from_rgb(42, 54, 78));
        ui.painter().circle_filled(
            Pos2::new(c.x - 1.5, c.y - 1.5),
            r * 0.48,
            Color32::from_rgb(180, 200, 232),
        );
    } else {
        let rgb = theme.swatch_rgb(custom_hue);
        ui.painter()
            .circle_filled(c, r, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    }
    let stroke = if active {
        Stroke::new(1.8_f32, Color32::WHITE)
    } else if resp.hovered() {
        Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 190))
    } else {
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 70))
    };
    ui.painter().circle_stroke(c, r, stroke);
    resp.on_hover_text(theme.label_for(lang)).clicked()
}

pub(crate) fn theme_chip(
    ui: &mut egui::Ui,
    lang: Language,
    theme: GlassTheme,
    custom_hue: f32,
    active: bool,
    width: f32,
) -> bool {
    let rgb = theme.swatch_rgb(custom_hue);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
    let fill = if active {
        Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], 78)
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 28)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 14)
    };
    let stroke_col = if active {
        Color32::from_rgba_unmultiplied(rgb[0].max(160), rgb[1].max(160), rgb[2].max(160), 220)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 36)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, stroke_col),
        StrokeKind::Inside,
    );
    ui.painter().circle_filled(
        Pos2::new(rect.min.x + 11.0, rect.center().y),
        4.2,
        Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
    );
    ui.painter().text(
        Pos2::new(rect.min.x + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        theme.label_for(lang),
        FontId::proportional(10.8),
        if active {
            Color32::WHITE
        } else {
            Color32::from_rgb(206, 220, 242)
        },
    );
    resp.clicked()
}

pub(crate) fn side_chip(ui: &mut egui::Ui, label: &str, active: bool, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
    let fill = if active {
        Color32::from_rgba_unmultiplied(56, 189, 248, 72)
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 30)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 14)
    };
    let stroke_col = if active {
        Color32::from_rgba_unmultiplied(125, 211, 252, 180)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 36)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, stroke_col),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        if active {
            Color32::WHITE
        } else {
            Color32::from_rgb(200, 214, 238)
        },
    );
    resp.clicked()
}

fn parse_display_mode_str(raw: &str) -> Option<crate::storage::DisplayModeOverride> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (res_part, hz_part) = match s.split_once('@') {
        Some((r, h)) => (r.trim(), h.trim()),
        None => (s, ""),
    };
    let refresh_hz = hz_part.parse::<u32>().unwrap_or(0);
    let (width, height) = if let Some((w, h)) = res_part.split_once(['x', 'X']) {
        (w.trim().parse::<u32>().unwrap_or(0), h.trim().parse::<u32>().unwrap_or(0))
    } else {
        (0, 0)
    };
    if width == 0 && height == 0 && refresh_hz == 0 {
        None
    } else {
        Some(crate::storage::DisplayModeOverride {
            width,
            height,
            refresh_hz,
        })
    }
}

fn parse_affinity_mask_str(raw: &str) -> Option<usize> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let parsed = if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        usize::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<usize>().ok()
    };
    parsed.filter(|&m| m > 0)
}
