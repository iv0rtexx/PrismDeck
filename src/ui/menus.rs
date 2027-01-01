use crate::app::{MenuMode, PrismDeckApp};
use crate::cover_art;
use crate::i18n::{tr, Language};
use crate::icons;
use crate::storage::{
    format_playtime, guess_companion_launcher, remove_cached_icon, save_config, AppConfig,
    DockEdge, EntryCategory, GlassTheme,
};
use crate::ui::helpers::{ease_out_cubic, is_vertical_edge, truncate_str};
use crate::win_utils::{
    browse_folder, browse_icon_file, focus_window, open_folder_path,
    open_install_folder,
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
        let mut move_to_stack_op: Option<(String, String)> = None;
        let mut toggle_profile_id: Option<String> = None;
        let mut dirty = false;
        let available_stacks: Vec<(String, String)> = self
            .config
            .entries
            .iter()
            .filter(|e| e.category.is_stack() && e.id != menu.entry_id)
            .map(|e| (e.id.clone(), e.title.clone()))
            .collect();
        let multi_profile = self.config.profiles.len() > 1;
        let active_profile_name = self.config.active_profile.clone();

        let eased = ease_out_cubic(self.entry_menu_anim.clamp(0.0, 1.0));
        let (pivot, base_anchor) = self.menu_anchor(menu.pos);
        let anchor = base_anchor + self.menu_slide_offset(eased);
        let (vp_w, vp_h) = self.vp_size();
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));
        let style = self.glass_menu_style();
        let vertical = is_vertical_edge(self.dock_edge);

        let mut launch_now_id: Option<String> = None;
        let is_running = self.running_ids_cache.contains(&menu.entry_id)
            || self.running_windows.matched_by_entry.contains_key(&menu.entry_id);
        let hwnd_owner = self.hwnd_raw.load(Ordering::Relaxed);
        let local_ptr = ctx.input(|i| i.pointer.hover_pos());
        let is_frost = self.config.glass_theme == GlassTheme::Frost;
        let surface_fill = if is_frost {
            Color32::from_rgba_unmultiplied(168, 182, 202, 168)
        } else {
            // Subtle translucent obsidian veil (~46%) so the live GLSL 330 frosted blur
            // shines through cleanly while keeping crisp text readability.
            Color32::from_rgba_unmultiplied(12, 16, 26, 118)
        };
        let surface_border = if is_frost {
            Color32::from_rgba_unmultiplied(15, 23, 42, 34)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 31) // rgba(255,255,255,0.12)
        };
        let primary_txt = if is_frost {
            Color32::from_rgb(18, 24, 38)
        } else {
            Color32::from_rgb(245, 247, 250) // #F5F7FA
        };
        let muted_txt = if is_frost {
            Color32::from_rgba_unmultiplied(18, 24, 38, 150)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 148)
        };
        let _ = style;

        let mut bg_shape_idx: Option<egui::layers::ShapeIdx> = None;

        let area_resp = egui::Area::new(egui::Id::new("prismdeck_entry_menu"))
            .pivot(pivot)
            .fixed_pos(anchor)
            .constrain_to(constrain)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.multiply_opacity(eased);
                ui.spacing_mut().item_spacing.y = 2.0;
                bg_shape_idx = Some(ui.painter().add(egui::Shape::Noop));
                let frame_resp = Frame::new()
                    .fill(surface_fill)
                    .stroke(Stroke::new(1.0_f32, surface_border))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(10, 9))
                    .shadow(egui::Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: Color32::from_rgba_unmultiplied(0, 0, 0, 128),
                    })
                    .show(ui, |ui| {
                        ui.set_width(236.0);
                        let entry = &mut self.config.entries[idx];

                        match menu.mode {
                            MenuMode::Main => {
                                let title_display = if entry.title.trim().is_empty() {
                                    entry.category.label(lang)
                                } else {
                                    truncate_str(&entry.title, 26)
                                };
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(title_display)
                                        .strong()
                                        .size(13.0)
                                        .color(primary_txt),
                                );
                                let subtitle = if entry.category.is_game() {
                                    tr(
                                        lang,
                                        &format!(
                                            "{} · {} launches",
                                            format_playtime(entry.total_play_secs),
                                            entry.launch_count
                                        ),
                                        &format!(
                                            "{} · {} تشغيل",
                                            format_playtime(entry.total_play_secs),
                                            entry.launch_count
                                        ),
                                    )
                                } else {
                                    entry.category.label(lang)
                                };
                                align_label(
                                    ui,
                                    is_rtl,
                                    egui::RichText::new(subtitle)
                                        .size(10.2)
                                        .color(muted_txt),
                                );
                                glass_divider(ui);

                                if is_running {
                                    let kill_target = entry
                                        .tracked_process
                                        .clone()
                                        .or_else(|| entry.exe_name.clone());
                                    let confirming = self.confirm_kill_id.as_deref()
                                        == Some(entry.id.as_str());
                                    let kill_lbl = if confirming {
                                        tr(lang, "Confirm End Task?", "تأكيد الإنهاء؟")
                                    } else {
                                        tr(lang, "Force Kill (End Task)", "إنهاء إجباري")
                                    };
                                    let kill_hint = if confirming {
                                        tr(lang, "Click again", "انقر مجدداً")
                                    } else {
                                        tr(lang, "Running", "يعمل")
                                    };
                                    if menu_row_icon(
                                        ui,
                                        lang,
                                        MenuIcon::Kill,
                                        &kill_lbl,
                                        &kill_hint,
                                        Color32::from_rgb(248, 113, 113),
                                        true,
                                        false,
                                    ) {
                                        if confirming {
                                            let outcome = crate::app::force_kill_entry_in_sessions(
                                                &self.sessions,
                                                &self.shared,
                                                Some(entry),
                                                &entry.id,
                                                kill_target.as_deref(),
                                            );
                                            if matches!(
                                                outcome,
                                                crate::win_utils::KillOutcome::Killed(_)
                                            ) {
                                                self.running_ids_cache.remove(&entry.id);
                                                self.session_unix_cache.remove(&entry.id);
                                                self.muted_entry_ids.remove(&entry.id);
                                            }
                                            let toast_msg = match outcome {
                                                crate::win_utils::KillOutcome::Killed(n) => {
                                                    if n > 1 {
                                                        tr(
                                                            lang,
                                                            &format!("Ended {} ({n} processes)", entry.title),
                                                            &format!("تم إنهاء {} ({n} عمليات)", entry.title),
                                                        )
                                                    } else {
                                                        tr(
                                                            lang,
                                                            &format!("Ended {}", entry.title),
                                                            &format!("تم إنهاء {}", entry.title),
                                                        )
                                                    }
                                                }
                                                crate::win_utils::KillOutcome::AccessDenied => tr(
                                                    lang,
                                                    "Cannot end task (running as Administrator or anti-cheat protected)",
                                                    "تعذّر الإنهاء (اللعبة تعمل كمسؤول أو محمية بمضاد غش)",
                                                ),
                                                crate::win_utils::KillOutcome::NotFound => tr(
                                                    lang,
                                                    &format!("No matching process found for {} — set Process Name in Options", entry.title),
                                                    &format!("لم يُعثر على عملية مطابقة لـ {} — حدّد اسم العملية في الخيارات", entry.title),
                                                ),
                                            };
                                            self.toast = Some((toast_msg, Instant::now()));
                                            self.confirm_kill_id = None;
                                            keep_open = false;
                                        } else {
                                            self.confirm_kill_id = Some(entry.id.clone());
                                        }
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                } else if !entry.category.is_separator() {
                                    let open_lbl = match entry.category {
                                        EntryCategory::Folder => tr(lang, "Open Folder", "فتح المجلد"),
                                        EntryCategory::File => tr(lang, "Open File", "فتح الملف"),
                                        EntryCategory::Url => tr(lang, "Open URL", "فتح الرابط"),
                                        _ => tr(lang, "Launch", "تشغيل"),
                                    };
                                    if menu_row_icon(
                                        ui,
                                        lang,
                                        MenuIcon::Play,
                                        &open_lbl,
                                        &tr(lang, "Click", "نقر"),
                                        Color32::from_rgb(125, 211, 252),
                                        false,
                                        false,
                                    ) {
                                        launch_now_id = Some(entry.id.clone());
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                }

                                if menu_row_icon(
                                    ui,
                                    lang,
                                    MenuIcon::Rename,
                                    &tr(lang, "Rename Icon...", "إعادة التسمية..."),
                                    "F2",
                                    primary_txt,
                                    false,
                                    false,
                                ) {
                                    menu.mode = MenuMode::Rename;
                                    menu.input_buf = entry.title.clone();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                let pin_lbl = if entry.pinned {
                                    tr(lang, "Unpin from Front", "إلغاء التثبيت")
                                } else {
                                    tr(lang, "Pin to Front", "تثبيت في المقدمة")
                                };
                                let pin_hint = if entry.pinned {
                                    tr(lang, "Pinned", "مثبّت")
                                } else {
                                    String::new()
                                };
                                if !entry.category.is_separator()
                                    && menu_row_icon(
                                        ui,
                                        lang,
                                        MenuIcon::Pin,
                                        &pin_lbl,
                                        &pin_hint,
                                        primary_txt,
                                        false,
                                        false,
                                    )
                                {
                                    entry.pinned = !entry.pinned;
                                    dirty = true;
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                                if !entry.category.is_separator()
                                    && !entry.category.is_stack()
                                    && !available_stacks.is_empty()
                                {
                                    for (sid, sname) in &available_stacks {
                                        if menu_row(
                                            ui,
                                            lang,
                                            &tr(
                                                lang,
                                                &format!("Move to Stack: {sname}"),
                                                &format!("نقل إلى المجموعة: {sname}"),
                                            ),
                                            "",
                                            Color32::from_rgb(168, 218, 255),
                                        ) {
                                            move_to_stack_op =
                                                Some((entry.id.clone(), sid.clone()));
                                            menu_btn_clicked = true;
                                            keep_open = false;
                                        }
                                    }
                                }
                                if multi_profile
                                    && !entry.category.is_separator()
                                    && menu_row(
                                        ui,
                                        lang,
                                        &tr(
                                            lang,
                                            &format!("Hide from Profile ({active_profile_name})"),
                                            &format!("إخفاء من الملف ({active_profile_name})"),
                                        ),
                                        "",
                                        Color32::from_rgb(203, 213, 225),
                                    )
                                {
                                    toggle_profile_id = Some(entry.id.clone());
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                                if !entry.category.is_separator()
                                    && entry.category != EntryCategory::Url
                                    && menu_row_icon(
                                        ui,
                                        lang,
                                        MenuIcon::Folder,
                                        &tr(lang, "Open Install Folder", "فتح مجلد التثبيت"),
                                        "",
                                        primary_txt,
                                        false,
                                        false,
                                    )
                                {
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
                                        && menu_row_icon(
                                            ui,
                                            lang,
                                            MenuIcon::Folder,
                                            &tr(lang, "Open Save Folder", "فتح مجلد الحفظ"),
                                            "",
                                            primary_txt,
                                            false,
                                            false,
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
                                }
                                if !entry.category.is_separator()
                                    && menu_row_icon(
                                        ui,
                                        lang,
                                        MenuIcon::Options,
                                        &tr(lang, "Options", "خيارات"),
                                        "",
                                        primary_txt,
                                        false,
                                        true,
                                    )
                                {
                                    menu.mode = MenuMode::Options;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                glass_divider(ui);
                                if menu_row_icon(
                                    ui,
                                    lang,
                                    MenuIcon::Trash,
                                    &tr(lang, "Remove", "إزالة"),
                                    "",
                                    Color32::from_rgb(248, 113, 113),
                                    true,
                                    false,
                                ) {
                                    remove_id = Some(entry.id.clone());
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                            }
                            MenuMode::Options => {
                                if menu_row_icon(
                                    ui,
                                    lang,
                                    MenuIcon::Back,
                                    &tr(lang, "Back", "رجوع"),
                                    "",
                                    muted_txt,
                                    false,
                                    false,
                                ) {
                                    menu.mode = MenuMode::Main;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                glass_divider(ui);

                                let toggle_label = match entry.category {
                                    EntryCategory::Game => {
                                        tr(lang, "Move to Apps / Launchers", "نقل إلى التطبيقات / المشغّلات")
                                    }
                                    EntryCategory::Launcher => {
                                        tr(lang, "Set Type: App", "تغيير النوع: تطبيق")
                                    }
                                    EntryCategory::App => {
                                        tr(lang, "Move to Games", "نقل إلى الألعاب")
                                    }
                                    other => format!(
                                        "{}: {}",
                                        tr(lang, "Type", "النوع"),
                                        other.label(lang)
                                    ),
                                };
                                if entry.category.is_executable()
                                    && menu_row(
                                        ui,
                                        lang,
                                        &toggle_label,
                                        "",
                                        Color32::from_rgb(230, 238, 252),
                                    )
                                {
                                    entry.category = match entry.category {
                                        EntryCategory::Game => EntryCategory::Launcher,
                                        EntryCategory::Launcher => EntryCategory::App,
                                        _ => EntryCategory::Game,
                                    };
                                    dirty = true;
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                                if entry.category.is_executable()
                                    && menu_row(
                                        ui,
                                        lang,
                                        &tr(lang, "Launch Arguments...", "معاملات التشغيل..."),
                                        "",
                                        Color32::from_rgb(220, 230, 246),
                                    )
                                {
                                    menu.mode = MenuMode::EditArgs;
                                    menu.input_buf = entry.args.clone();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if entry.category.is_executable() {
                                    let multi_hint = if entry.allow_multi_instance {
                                        tr(lang, "On", "مفعّل")
                                    } else {
                                        tr(lang, "Focus", "تركيز")
                                    };
                                    if menu_row(
                                        ui,
                                        lang,
                                        &tr(
                                            lang,
                                            "Always Launch New Copy",
                                            "تشغيل نسخة جديدة دائماً",
                                        ),
                                        &multi_hint,
                                        Color32::from_rgb(220, 230, 246),
                                    ) {
                                        entry.allow_multi_instance = !entry.allow_multi_instance;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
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
                                    &tr(lang, "Genre Tags...", "وسوم التصنيف..."),
                                    "",
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditTag;
                                    menu.input_buf = entry.effective_tags().join(", ");
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if menu_row(
                                    ui,
                                    lang,
                                    &tr(lang, "Personal Notes...", "ملاحظات شخصية..."),
                                    "",
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditNotes;
                                    menu.input_buf = entry.notes.clone();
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
                                ui.horizontal(|ui| {
                                    if side_chip(
                                        ui,
                                        &tr(lang, "Icon...", "أيقونة..."),
                                        false,
                                        74.0,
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
                                    if entry.category.is_game()
                                        && side_chip(ui, &tr(lang, "Fetch Art", "جلب غلاف"), false, 68.0)
                                    {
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
                                            let hwnd_bg = Arc::clone(&self.hwnd_raw);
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
                                                if crate::win_utils::is_window_visible(hwnd_bg.load(Ordering::Relaxed)) {
                                                    ctx_bg.request_repaint();
                                                }
                                            });
                                        }
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    if side_chip(ui, &tr(lang, "Reset", "إعادة"), false, 58.0) {
                                        let extracted = icons::refresh_entry_icon(entry);
                                        entry.accent_rgb = extracted.accent;
                                        let tex =
                                            icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
                                        self.textures.insert(entry.id.clone(), tex);
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                });
                                if entry.category.is_executable() {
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
                                }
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
                                        "Genre Tag (e.g. FPS, RPG, Co-op)",
                                        "وسم التصنيف (مثل FPS, RPG, Co-op)",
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
                                        let parsed: Vec<String> = menu
                                            .input_buf
                                            .split(',')
                                            .map(|s| s.trim())
                                            .filter(|s| !s.is_empty())
                                            .map(str::to_string)
                                            .collect();
                                        entry.tag = parsed.first().cloned();
                                        entry.tags = parsed;
                                        entry.manual_tags = true;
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
                                        "Personal Notes (shown in tooltip)",
                                        "ملاحظات شخصية (تظهر عند التمرير)",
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
                                    if ui.button(tr(lang, "Save", "حفظ")).clicked()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        entry.notes = menu.input_buf.trim().to_string();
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
                if let Some(bg_idx) = bg_shape_idx {
                    let cb = self.build_glass_pill_callback(
                        frame_resp.response.rect,
                        14.0,
                        eased * self.opacity,
                        local_ptr,
                    );
                    ui.painter().set(bg_idx, egui::Shape::Callback(cb));
                }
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
        if let Some((eid, sid)) = move_to_stack_op {
            if self.config.move_entry_into_stack(&eid, &sid) {
                dirty = true;
                instant_close = true;
            }
        }
        if let Some(pid) = toggle_profile_id {
            self.config.toggle_entry_in_active_profile(&pid);
            dirty = true;
            instant_close = true;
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
    pub(crate) is_light: bool,
    pub(crate) fill: Color32,
    pub(crate) border: Color32,
    pub(crate) halo: Color32,
    pub(crate) sheen: Color32,
    pub(crate) text: Color32,
    pub(crate) muted: Color32,
    pub(crate) title_accent: Color32,
}

impl GlassMenuStyle {
    fn from_config(cfg: &AppConfig, time: f32) -> Self {
        let theme = cfg.glass_theme;
        let is_light = theme == GlassTheme::Frost;
        let tint_rgb = if theme.is_flowing() {
            let phase = time * 0.48;
            let (c1, c2, c3) = match theme {
                GlassTheme::Aurora => (
                    [0.14_f32, 0.88, 0.78],
                    [0.36, 0.56, 1.00],
                    [0.82, 0.38, 0.98],
                ),
                GlassTheme::Nebula => (
                    [0.58, 0.24, 0.98],
                    [0.94, 0.30, 0.70],
                    [0.24, 0.62, 1.00],
                ),
                GlassTheme::Sunset => (
                    [1.00, 0.48, 0.26],
                    [0.96, 0.28, 0.52],
                    [0.58, 0.26, 0.86],
                ),
                GlassTheme::Oceanic => (
                    [0.06, 0.66, 0.92],
                    [0.14, 0.86, 0.74],
                    [0.20, 0.38, 0.90],
                ),
                _ => (
                    [0.98, 0.54, 0.74],
                    [0.74, 0.56, 0.98],
                    [1.00, 0.70, 0.62],
                ),
            };
            let w1 = 0.5 + 0.5 * phase.sin();
            let w2 = 0.5 + 0.5 * (phase + 2.094).sin();
            let w3 = 0.5 + 0.5 * (phase + 4.188).sin();
            let s = (w1 + w2 + w3).max(0.001);
            [
                ((c1[0] * w1 + c2[0] * w2 + c3[0] * w3) / s).clamp(0.0, 1.0),
                ((c1[1] * w1 + c2[1] * w2 + c3[1] * w3) / s).clamp(0.0, 1.0),
                ((c1[2] * w1 + c2[2] * w2 + c3[2] * w3) / s).clamp(0.0, 1.0),
            ]
        } else {
            theme.rgb(cfg.glass_custom_hue)
        };
        let t_amt = if theme == GlassTheme::Adaptive {
            0.08
        } else if theme.is_flowing() {
            cfg.glass_tint.clamp(0.24, 0.78) * 0.54
        } else {
            cfg.glass_tint.clamp(0.18, 0.72) * 0.48
        };
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let mix = |a: f32, b: f32, k: f32| a * (1.0 - k) + b * k;

        if is_light {
            Self {
                is_light: true,
                fill: Color32::from_rgba_unmultiplied(168, 182, 202, 224),
                border: Color32::from_rgba_unmultiplied(15, 23, 42, 48),
                halo: Color32::from_rgba_unmultiplied(100, 116, 139, 54),
                sheen: Color32::from_rgba_unmultiplied(210, 222, 238, 64),
                text: Color32::from_rgb(15, 23, 42),
                muted: Color32::from_rgb(51, 65, 85),
                title_accent: Color32::from_rgb(29, 78, 216),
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
                is_light: false,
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
            }
        }
    }
}

pub(crate) fn align_label(ui: &mut egui::Ui, is_rtl: bool, text: egui::RichText) {
    if is_rtl {
        ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
            ui.add(egui::Label::new(text).wrap());
        });
    } else {
        ui.add(egui::Label::new(text).wrap());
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
    ui.add_space(5.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    let is_light_ui = ui
        .visuals()
        .override_text_color
        .map(|c| c.r() < 120)
        .unwrap_or(false);
    let col = if is_light_ui {
        Color32::from_rgba_unmultiplied(15, 23, 42, 22)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 18)
    };
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.center().y),
            Pos2::new(rect.right(), rect.center().y),
        ],
        Stroke::new(0.8_f32, col),
    );
    ui.add_space(5.0);
}

#[derive(Clone, Copy)]
enum MenuIcon {
    Play,
    Kill,
    Rename,
    Pin,
    Folder,
    Options,
    Trash,
    Back,
}

fn draw_menu_vector_icon(painter: &egui::Painter, c: Pos2, icon: MenuIcon, col: Color32, is_rtl: bool) {
    let st = Stroke::new(1.35_f32, col);
    match icon {
        MenuIcon::Play => {
            let dir = if is_rtl { -1.0 } else { 1.0 };
            let pts = [
                Pos2::new(c.x - 3.0 * dir, c.y - 4.0),
                Pos2::new(c.x + 3.8 * dir, c.y),
                Pos2::new(c.x - 3.0 * dir, c.y + 4.0),
            ];
            painter.line_segment([pts[0], pts[1]], st);
            painter.line_segment([pts[1], pts[2]], st);
            painter.line_segment([pts[2], pts[0]], st);
        }
        MenuIcon::Kill => {
            painter.circle_stroke(c, 4.6, st);
            painter.line_segment([Pos2::new(c.x - 2.0, c.y - 2.0), Pos2::new(c.x + 2.0, c.y + 2.0)], st);
            painter.line_segment([Pos2::new(c.x + 2.0, c.y - 2.0), Pos2::new(c.x - 2.0, c.y + 2.0)], st);
        }
        MenuIcon::Rename => {
            painter.line_segment([Pos2::new(c.x - 3.8, c.y + 3.8), Pos2::new(c.x + 3.4, c.y - 3.4)], st);
            painter.line_segment([Pos2::new(c.x - 4.2, c.y + 4.2), Pos2::new(c.x - 1.6, c.y + 4.0)], st);
            painter.line_segment([Pos2::new(c.x + 1.4, c.y - 4.0), Pos2::new(c.x + 4.0, c.y - 1.4)], st);
        }
        MenuIcon::Pin => {
            painter.line_segment([Pos2::new(c.x - 3.2, c.y - 3.2), Pos2::new(c.x + 3.2, c.y - 3.2)], st);
            painter.line_segment([Pos2::new(c.x, c.y - 3.2), Pos2::new(c.x, c.y + 4.2)], st);
            painter.circle_filled(Pos2::new(c.x, c.y - 3.2), 1.4, col);
        }
        MenuIcon::Folder => {
            let r = Rect::from_center_size(Pos2::new(c.x, c.y + 0.6), Vec2::new(9.2, 6.4));
            painter.rect_stroke(r, CornerRadius::same(1), st, StrokeKind::Middle);
            painter.line_segment([Pos2::new(r.min.x, r.min.y), Pos2::new(r.min.x + 3.5, r.min.y - 1.8)], st);
        }
        MenuIcon::Options => {
            painter.line_segment([Pos2::new(c.x - 4.5, c.y - 2.4), Pos2::new(c.x + 4.5, c.y - 2.4)], st);
            painter.line_segment([Pos2::new(c.x - 4.5, c.y + 2.4), Pos2::new(c.x + 4.5, c.y + 2.4)], st);
            painter.circle_filled(Pos2::new(c.x - 1.5, c.y - 2.4), 1.5, col);
            painter.circle_filled(Pos2::new(c.x + 1.8, c.y + 2.4), 1.5, col);
        }
        MenuIcon::Trash => {
            painter.line_segment([Pos2::new(c.x - 4.0, c.y - 2.6), Pos2::new(c.x + 4.0, c.y - 2.6)], st);
            let r = Rect::from_center_size(Pos2::new(c.x, c.y + 1.2), Vec2::new(6.6, 6.4));
            painter.rect_stroke(r, CornerRadius::same(1), st, StrokeKind::Middle);
            painter.line_segment([Pos2::new(c.x - 1.5, c.y - 4.2), Pos2::new(c.x + 1.5, c.y - 4.2)], st);
        }
        MenuIcon::Back => {
            let dir = if is_rtl { -1.0 } else { 1.0 };
            painter.line_segment([Pos2::new(c.x + 2.0 * dir, c.y - 3.2), Pos2::new(c.x - 1.8 * dir, c.y)], st);
            painter.line_segment([Pos2::new(c.x - 1.8 * dir, c.y), Pos2::new(c.x + 2.0 * dir, c.y + 3.2)], st);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn menu_row_icon(
    ui: &mut egui::Ui,
    lang: Language,
    icon: MenuIcon,
    label: &str,
    hint: &str,
    color: Color32,
    danger: bool,
    has_chevron: bool,
) -> bool {
    let desired = Vec2::new(ui.available_width(), 24.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        let hover_fill = if danger {
            Color32::from_rgba_unmultiplied(239, 68, 68, 38)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 20) // rgba(255,255,255,0.08)
        };
        ui.painter().rect_filled(rect, CornerRadius::same(8), hover_fill);
    }
    let is_rtl = lang.is_rtl();
    let (icon_c, label_pos, label_align, tail_x) = if is_rtl {
        (
            Pos2::new(rect.max.x - 14.0, rect.center().y),
            Pos2::new(rect.max.x - 27.0, rect.center().y),
            Align2::RIGHT_CENTER,
            rect.min.x + 12.0,
        )
    } else {
        (
            Pos2::new(rect.min.x + 14.0, rect.center().y),
            Pos2::new(rect.min.x + 27.0, rect.center().y),
            Align2::LEFT_CENTER,
            rect.max.x - 12.0,
        )
    };
    draw_menu_vector_icon(ui.painter(), icon_c, icon, color, is_rtl);
    ui.painter()
        .text(label_pos, label_align, label, FontId::proportional(11.8), color);

    if has_chevron {
        let cy = rect.center().y;
        let dir = if is_rtl { -1.0 } else { 1.0 };
        let st = Stroke::new(1.4_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 130));
        ui.painter().line_segment([Pos2::new(tail_x - 2.0 * dir, cy - 3.2), Pos2::new(tail_x + 1.8 * dir, cy)], st);
        ui.painter().line_segment([Pos2::new(tail_x + 1.8 * dir, cy), Pos2::new(tail_x - 2.0 * dir, cy + 3.2)], st);
    } else if !hint.is_empty() {
        let badge_w = (hint.chars().count() as f32 * 5.6 + 10.0).clamp(24.0, 68.0);
        let bx = if is_rtl {
            rect.min.x + 6.0 + badge_w * 0.5
        } else {
            rect.max.x - 6.0 - badge_w * 0.5
        };
        let badge_r = Rect::from_center_size(Pos2::new(bx, rect.center().y), Vec2::new(badge_w, 15.0));
        ui.painter().rect_filled(
            badge_r,
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
        );
        ui.painter().rect_stroke(
            badge_r,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 26)),
            StrokeKind::Inside,
        );
        ui.painter().text(
            badge_r.center(),
            Align2::CENTER_CENTER,
            hint,
            FontId::proportional(9.4),
            Color32::from_rgba_unmultiplied(226, 236, 252, 168),
        );
    }
    resp.clicked()
}

pub(crate) fn menu_row(
    ui: &mut egui::Ui,
    lang: Language,
    label: &str,
    hint: &str,
    color: Color32,
) -> bool {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(255, 255, 255, 20),
        );
    }
    let is_rtl = lang.is_rtl();
    let (label_pos, label_align) = if is_rtl {
        (
            Pos2::new(rect.max.x - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
        )
    } else {
        (
            Pos2::new(rect.min.x + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
        )
    };
    ui.painter()
        .text(label_pos, label_align, label, FontId::proportional(11.6), color);
    if !hint.is_empty() {
        let badge_w = (hint.chars().count() as f32 * 5.6 + 10.0).clamp(22.0, 68.0);
        let bx = if is_rtl {
            rect.min.x + 6.0 + badge_w * 0.5
        } else {
            rect.max.x - 6.0 - badge_w * 0.5
        };
        let badge_r = Rect::from_center_size(Pos2::new(bx, rect.center().y), Vec2::new(badge_w, 15.0));
        ui.painter().rect_filled(
            badge_r,
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
        );
        ui.painter().text(
            badge_r.center(),
            Align2::CENTER_CENTER,
            hint,
            FontId::proportional(9.4),
            Color32::from_rgba_unmultiplied(226, 236, 252, 168),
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
    let size = 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let c = rect.center();
    let r = if active {
        7.8
    } else if resp.hovered() {
        8.6
    } else {
        7.8
    };
    if active {
        // Separated outer selection ring (macOS / Linear swatch polish)
        ui.painter().circle_stroke(
            c,
            10.6,
            Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 235)),
        );
    }
    if let Some((c1, c2, c3)) = match theme {
        GlassTheme::Aurora => Some((
            Color32::from_rgb(96, 165, 250),
            Color32::from_rgb(232, 121, 249),
            Color32::from_rgb(56, 224, 210),
        )),
        GlassTheme::Nebula => Some((
            Color32::from_rgb(148, 62, 250),
            Color32::from_rgb(240, 76, 178),
            Color32::from_rgb(62, 158, 255),
        )),
        GlassTheme::Sunset => Some((
            Color32::from_rgb(255, 122, 66),
            Color32::from_rgb(244, 72, 132),
            Color32::from_rgb(148, 66, 220),
        )),
        GlassTheme::Oceanic => Some((
            Color32::from_rgb(14, 165, 233),
            Color32::from_rgb(36, 220, 188),
            Color32::from_rgb(52, 98, 230),
        )),
        GlassTheme::Sakura => Some((
            Color32::from_rgb(250, 138, 188),
            Color32::from_rgb(190, 142, 250),
            Color32::from_rgb(255, 180, 158),
        )),
        _ => None,
    } {
        ui.painter().circle_filled(c, r, c1);
        ui.painter().circle_filled(
            Pos2::new(c.x + r * 0.25, c.y + r * 0.2),
            r * 0.62,
            c2,
        );
        ui.painter().circle_filled(
            Pos2::new(c.x - r * 0.28, c.y - r * 0.22),
            r * 0.45,
            c3,
        );
    } else if theme == GlassTheme::Adaptive {
        ui.painter()
            .circle_filled(c, r, Color32::from_rgb(42, 54, 78));
        ui.painter().circle_filled(
            Pos2::new(c.x - 1.6, c.y - 1.6),
            r * 0.48,
            Color32::from_rgb(180, 200, 232),
        );
    } else {
        let rgb = theme.swatch_rgb(custom_hue);
        ui.painter()
            .circle_filled(c, r, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    }
    // Subtle top specular glint inside swatch
    ui.painter().circle_filled(
        Pos2::new(c.x - r * 0.28, c.y - r * 0.30),
        r * 0.24,
        Color32::from_rgba_unmultiplied(255, 255, 255, 110),
    );
    let stroke = if active {
        Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 120))
    } else if resp.hovered() {
        Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 190))
    } else {
        Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 62))
    };
    ui.painter().circle_stroke(c, r, stroke);
    resp.on_hover_text(theme.label_for(lang)).clicked()
}

pub(crate) fn side_chip(ui: &mut egui::Ui, label: &str, active: bool, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    let is_light_ui = ui
        .visuals()
        .override_text_color
        .map(|c| c.r() < 120)
        .unwrap_or(false);
    let pressed = resp.is_pointer_button_down_on();
    let (fill, stroke_col, txt_col) = if is_light_ui {
        if active {
            (
                Color32::from_rgba_unmultiplied(37, 99, 235, if pressed { 255 } else { 228 }),
                Color32::from_rgba_unmultiplied(29, 78, 216, 240),
                Color32::WHITE,
            )
        } else if resp.hovered() {
            (
                Color32::from_rgba_unmultiplied(186, 200, 220, if pressed { 210 } else { 188 }),
                Color32::from_rgba_unmultiplied(15, 23, 42, 48),
                Color32::from_rgb(15, 23, 42),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(208, 219, 234, 152),
                Color32::from_rgba_unmultiplied(15, 23, 42, 30),
                Color32::from_rgb(24, 34, 52),
            )
        }
    } else if active {
        (
            Color32::from_rgba_unmultiplied(56, 189, 248, if pressed { 112 } else { 68 }),
            Color32::from_rgba_unmultiplied(125, 211, 252, 182),
            Color32::WHITE,
        )
    } else if resp.hovered() {
        (
            Color32::from_rgba_unmultiplied(38, 48, 68, if pressed { 215 } else { 196 }),
            Color32::from_rgba_unmultiplied(190, 212, 245, 58),
            Color32::from_rgba_unmultiplied(248, 250, 252, 250),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(22, 29, 43, 178),
            Color32::from_rgba_unmultiplied(180, 202, 238, 28),
            Color32::from_rgba_unmultiplied(220, 228, 244, 228),
        )
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    if !pressed {
        let sheen = if active {
            Color32::from_rgba_unmultiplied(255, 255, 255, 54)
        } else if is_light_ui {
            Color32::from_rgba_unmultiplied(236, 242, 252, 92)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 20)
        };
        ui.painter().line_segment(
            [
                Pos2::new(rect.left() + 8.0, rect.top() + 0.8),
                Pos2::new(rect.right() - 8.0, rect.top() + 0.8),
            ],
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
        FontId::proportional(10.8),
        txt_col,
    );
    resp.clicked()
}
