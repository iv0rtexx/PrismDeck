use crate::app::PrismDeckApp;
use crate::i18n::tr;
use crate::icons;
use crate::storage::{save_config, DockEdge, EntryCategory};
use crate::ui::helpers::truncate_str;
use crate::ui::menus::{glass_divider, paint_glass_menu_sheen, side_chip};
use egui::{Align2, Color32, Context, CornerRadius, Frame, Margin, Pos2, Rect, Stroke};
use std::time::Instant;

impl PrismDeckApp {
    pub(crate) fn draw_scan_picker(&mut self, ctx: &Context) {
        let Some(mut items) = self.scan_picker.take() else {
            return;
        };

        let lang = self.config.language;
        let is_rtl = lang.is_rtl();
        let mut keep_open = true;
        let mut import_now = false;
        let mut dismiss_now = false;
        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));
        let style = self.glass_menu_style();
        let (pivot, anchor) = match self.dock_edge {
            DockEdge::Bottom => (
                Align2::CENTER_BOTTOM,
                Pos2::new(vp_w * 0.5, (pill.min.y - 12.0).clamp(24.0, vp_h - 24.0)),
            ),
            DockEdge::Left => (Align2::LEFT_CENTER, Pos2::new(pill.max.x + 12.0, vp_h * 0.5)),
            DockEdge::Right => (Align2::RIGHT_CENTER, Pos2::new(pill.min.x - 12.0, vp_h * 0.5)),
        };

        let panel_w = match self.dock_edge {
            DockEdge::Bottom => 430.0,
            DockEdge::Left | DockEdge::Right => 280.0,
        };

        egui::Area::new(egui::Id::new("prismdeck_scan_picker"))
            .pivot(pivot)
            .fixed_pos(anchor)
            .constrain_to(constrain)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(style.fill)
                    .stroke(Stroke::new(1.0_f32, style.border))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::same(12))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 1,
                        color: style.halo,
                    })
                    .show(ui, |ui| {
                        ui.set_width(panel_w);
                        paint_glass_menu_sheen(ui, style.sheen);

                        let selected_count = items.iter().filter(|c| c.selected).count();
                        let header_txt = tr(
                            lang,
                            &format!("Found {} Items - Choose to Add", items.len()),
                            &format!("تم العثور على {} عنصر - اختر للإضافة", items.len()),
                        );
                        if is_rtl {
                            ui.horizontal(|ui| {
                                ui.set_min_width(ui.available_width());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(header_txt)
                                                .strong()
                                                .size(13.0)
                                                .color(Color32::from_rgb(236, 244, 255)),
                                        );
                                    },
                                );
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(header_txt)
                                        .strong()
                                        .size(13.0)
                                        .color(Color32::from_rgb(236, 244, 255)),
                                );
                            });
                        }
                        ui.add_space(4.0);

                        let filter_hint = tr(
                            lang,
                            "Filter results (e.g. Steam, Hollow, Valorant)...",
                            "تصفية النتائج (مثل Steam, Hollow, Valorant)...",
                        );
                        let filter_edit = ui.add(
                            egui::TextEdit::singleline(&mut self.scan_filter)
                                .hint_text(filter_hint)
                                .desired_width(panel_w - 8.0),
                        );
                        if self.scan_picker_focus {
                            self.scan_picker_focus = false;
                            filter_edit.request_focus();
                        }

                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if side_chip(ui, &tr(lang, "Select Visible", "تحديد الظاهر"), false, 92.0) {
                                let q = self.scan_filter.trim().to_ascii_lowercase();
                                for c in &mut items {
                                    if q.is_empty()
                                        || c.entry.title.to_ascii_lowercase().contains(&q)
                                        || c.source.to_ascii_lowercase().contains(&q)
                                    {
                                        c.selected = true;
                                    }
                                }
                            }
                            if side_chip(ui, &tr(lang, "Clear All", "مسح الكل"), false, 72.0) {
                                for c in &mut items {
                                    c.selected = false;
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(tr(
                                        lang,
                                        &format!("{selected_count} selected"),
                                        &format!("المحدد: {selected_count}"),
                                    ))
                                    .size(11.0)
                                    .color(Color32::from_rgb(125, 211, 252)),
                                );
                            });
                        });

                        glass_divider(ui);

                        let q = self.scan_filter.trim().to_ascii_lowercase();
                        egui::ScrollArea::vertical()
                            .max_height(150.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for cand in &mut items {
                                    if !q.is_empty()
                                        && !cand.entry.title.to_ascii_lowercase().contains(&q)
                                        && !cand.source.to_ascii_lowercase().contains(&q)
                                    {
                                        continue;
                                    }
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut cand.selected, "");
                                        let title_color = if cand.selected {
                                            Color32::WHITE
                                        } else {
                                            Color32::from_rgb(206, 218, 240)
                                        };
                                        ui.label(
                                            egui::RichText::new(truncate_str(&cand.entry.title, 28))
                                                .size(12.0)
                                                .color(title_color),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let cat_label = match cand.entry.category {
                                                    EntryCategory::Game => tr(lang, "Game", "لعبة"),
                                                    EntryCategory::Launcher => {
                                                        tr(lang, "Launcher", "مشغّل")
                                                    }
                                                };
                                                let badge = format!("{} | {cat_label}", cand.source);
                                                ui.label(
                                                    egui::RichText::new(badge)
                                                        .size(10.0)
                                                        .color(Color32::from_rgb(138, 154, 188)),
                                                );
                                            },
                                        );
                                    });
                                }
                            });

                        glass_divider(ui);
                        ui.horizontal(|ui| {
                            let add_label = tr(
                                lang,
                                &format!("Add Selected ({selected_count})"),
                                &format!("إضافة المحدد ({selected_count})"),
                            );
                            let add_btn = egui::Button::new(
                                egui::RichText::new(add_label)
                                    .strong()
                                    .size(12.0)
                                    .color(if selected_count > 0 {
                                        Color32::WHITE
                                    } else {
                                        Color32::from_gray(150)
                                    }),
                            )
                            .fill(if selected_count > 0 {
                                Color32::from_rgb(14, 116, 184)
                            } else {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 20)
                            });
                            if ui.add_enabled(selected_count > 0, add_btn).clicked() {
                                import_now = true;
                                keep_open = false;
                            }
                            if self.scan_picker_from_autodetect
                                && ui.button(tr(lang, "Dismiss", "تجاهل")).clicked()
                            {
                                dismiss_now = true;
                                keep_open = false;
                            }
                            if ui.button(tr(lang, "Cancel", "إلغاء")).clicked() {
                                keep_open = false;
                            }
                        });
                    });
            });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            keep_open = false;
        }

        if import_now {
            let mut added = 0usize;
            for cand in items {
                if !cand.selected {
                    if self.scan_picker_from_autodetect {
                        let t = cand.entry.target.to_ascii_lowercase();
                        if !self
                            .config
                            .ignored_detected_paths
                            .iter()
                            .any(|x| x.eq_ignore_ascii_case(&t))
                        {
                            self.config.ignored_detected_paths.push(t);
                        }
                    }
                    continue;
                }
                let mut entry = cand.entry;
                crate::auto_categorize::categorize_new_entry(&mut entry);
                let extracted = icons::load_or_extract_icon(&entry);
                entry.accent_rgb = extracted.accent;
                let tex = icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
                self.textures.insert(entry.id.clone(), tex);
                self.config.entries.push(entry);
                added += 1;
            }
            let _ = save_config(&self.config);
            if added > 0 {
                let suffix = if added == 1 { "" } else { "s" };
                self.toast = Some((
                    tr(
                        lang,
                        &format!("Added {added} selected game{suffix}!"),
                        &format!("تمت إضافة {added} لعبة!"),
                    ),
                    Instant::now(),
                ));
            }
            self.scan_picker_from_autodetect = false;
            self.scan_filter.clear();
        } else if dismiss_now {
            for cand in items {
                let t = cand.entry.target.to_ascii_lowercase();
                if !self
                    .config
                    .ignored_detected_paths
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(&t))
                {
                    self.config.ignored_detected_paths.push(t);
                }
            }
            let _ = save_config(&self.config);
            self.scan_picker_from_autodetect = false;
            self.scan_filter.clear();
            self.toast = Some((
                tr(lang, "Dismissed detected games", "تم تجاهل الألعاب المكتشفة"),
                Instant::now(),
            ));
        } else if keep_open {
            self.scan_picker = Some(items);
        } else {
            self.scan_picker_from_autodetect = false;
            self.scan_filter.clear();
        }
    }
}
