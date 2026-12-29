use crate::app::PrismDeckApp;
use crate::i18n::tr;
use crate::storage::{format_session_timer, now_unix, DockEdge};
use crate::ui::helpers::is_vertical_edge;
use crate::win_utils::{force_kill_by_exe_name, is_exe_muted, toggle_mute_by_exe_name};
use egui::{Align2, Color32, Context, CornerRadius, Frame, Margin, Pos2, Sense, Stroke, Vec2};
use std::time::Instant;

impl PrismDeckApp {
    pub(crate) fn draw_auxiliary_strips(&mut self, ctx: &Context) {
        let lang = self.config.language;
        let toast_active = self
            .toast
            .as_ref()
            .filter(|(_, at)| at.elapsed().as_secs_f32() < 3.2)
            .map(|(m, _)| m.clone());
        if toast_active.is_none() {
            self.toast = None;
        }
        let tags = self.unique_tags();
        let active_running: Vec<(String, String, Option<String>, u64)> = self
            .config
            .entries
            .iter()
            .filter(|e| self.running_ids_cache.contains(&e.id))
            .map(|e| {
                let start = self.session_unix_cache.get(&e.id).copied().unwrap_or_else(now_unix);
                let exe = e.tracked_process.clone().or_else(|| e.exe_name.clone());
                (e.id.clone(), e.title.clone(), exe, now_unix().saturating_sub(start))
            })
            .collect();
        let show_search = !self.search_query.is_empty();

        if tags.is_empty() && active_running.is_empty() && toast_active.is_none() && !show_search {
            return;
        }

        let (vp_w, _vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        let is_vert = is_vertical_edge(self.dock_edge);
        let (pivot, base_pos) = match self.dock_edge {
            DockEdge::Bottom => (Align2::CENTER_BOTTOM, Pos2::new(vp_w * 0.5, (pill.min.y - 10.0).max(28.0))),
            DockEdge::Left => (Align2::LEFT_TOP, Pos2::new(pill.max.x + 10.0, pill.min.y)),
            DockEdge::Right => (Align2::RIGHT_TOP, Pos2::new(pill.min.x - 10.0, pill.min.y)),
        };

        egui::Area::new(egui::Id::new("prismdeck_aux_strip"))
            .pivot(pivot)
            .fixed_pos(base_pos)
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                let layout = if is_vert {
                    egui::Layout::top_down(egui::Align::Min)
                } else {
                    egui::Layout::left_to_right(egui::Align::Center)
                };
                ui.with_layout(layout, |ui| {
                    // Raycast-style Instant Type-to-Launch Command Palette
                    if show_search {
                        let match_count = self.visible_games().len();
                        Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(12, 16, 28, 232))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(125, 211, 252, 150)))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::symmetric(12, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(&self.search_query)
                                            .strong()
                                            .size(12.5)
                                            .color(Color32::WHITE),
                                    );
                                    let hint = if match_count > 0 {
                                        let suffix = if match_count == 1 { "" } else { "es" };
                                        tr(
                                            lang,
                                            &format!("{match_count} match{suffix}  |  Enter to launch"),
                                            &format!("{match_count} نتيجة  |  Enter للتشغيل"),
                                        )
                                    } else {
                                        tr(lang, "No matches", "لا توجد نتائج")
                                    };
                                    ui.label(
                                        egui::RichText::new(hint)
                                            .size(11.0)
                                            .color(if match_count > 0 {
                                                Color32::from_rgb(125, 211, 252)
                                            } else {
                                                Color32::from_rgb(248, 113, 113)
                                            }),
                                    );
                                });
                            });
                    }

                    // Transient status toast
                    if let Some(msg) = toast_active {
                        Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(14, 24, 34, 230))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(167, 243, 208, 120)))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::symmetric(11, 5))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(msg)
                                        .size(11.5)
                                        .color(Color32::from_rgb(167, 243, 208)),
                                );
                            });
                    }

                    // Active-Session "Now Playing" HUD Strip with Mute & safe Force Kill
                    if let Some((ref id, ref title, ref exe_opt, elapsed)) = active_running.first() {
                        Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(12, 18, 30, 218))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(52, 211, 153, 120)))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::symmetric(10, 5))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                    ui.painter().circle_filled(dot_r.center(), 3.6, Color32::from_rgb(52, 211, 153));
                                    ui.label(
                                        egui::RichText::new(format!("{}  {}", title, format_session_timer(*elapsed)))
                                            .size(11.5)
                                            .color(Color32::from_rgb(230, 244, 238)),
                                    );
                                    if let Some(ref exe) = exe_opt {
                                        let is_muted = self.muted_entry_ids.contains(id);
                                        let mute_lbl = if is_muted {
                                            tr(lang, "Unmute", "تشغيل الصوت")
                                        } else {
                                            tr(lang, "Mute", "كتم")
                                        };
                                        let mute_btn = egui::Button::new(
                                            egui::RichText::new(mute_lbl)
                                                .size(10.5)
                                                .color(if is_muted {
                                                    Color32::from_rgb(250, 204, 21)
                                                } else {
                                                    Color32::from_rgb(186, 212, 245)
                                                }),
                                        )
                                        .fill(if is_muted {
                                            Color32::from_rgba_unmultiplied(250, 204, 21, 34)
                                        } else {
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 22)
                                        });
                                        if ui.add(mute_btn).clicked() {
                                            match toggle_mute_by_exe_name(exe) {
                                                Some(true) => {
                                                    self.muted_entry_ids.insert(id.clone());
                                                    self.toast = Some((
                                                        tr(lang, &format!("Muted {title}"), &format!("تم كتم {title}")),
                                                        Instant::now(),
                                                    ));
                                                }
                                                Some(false) => {
                                                    self.muted_entry_ids.remove(id);
                                                    self.toast = Some((
                                                        tr(lang, &format!("Unmuted {title}"), &format!("تم إلغاء كتم {title}")),
                                                        Instant::now(),
                                                    ));
                                                }
                                                None => {
                                                    let cur = is_exe_muted(exe);
                                                    if cur == Some(true) {
                                                        self.muted_entry_ids.insert(id.clone());
                                                    } else {
                                                        self.toast = Some((
                                                            tr(lang, "No audio stream active yet", "لا يوجد صوت نشط حالياً"),
                                                            Instant::now(),
                                                        ));
                                                    }
                                                }
                                            }
                                        }

                                        let confirming = self.confirm_kill_id.as_deref() == Some(id.as_str());
                                        let btn_txt = if confirming {
                                            tr(lang, "Confirm?", "تأكيد؟")
                                        } else {
                                            tr(lang, "Kill", "إنهاء")
                                        };
                                        let btn = egui::Button::new(
                                            egui::RichText::new(btn_txt)
                                                .size(10.5)
                                                .color(if confirming {
                                                    Color32::WHITE
                                                } else {
                                                    Color32::from_rgb(248, 113, 113)
                                                }),
                                        )
                                        .fill(if confirming {
                                            Color32::from_rgb(220, 38, 38)
                                        } else {
                                            Color32::from_rgba_unmultiplied(248, 113, 113, 28)
                                        });
                                        if ui.add(btn).clicked() {
                                            if confirming {
                                                let _ = force_kill_by_exe_name(exe);
                                                self.confirm_kill_id = None;
                                            } else {
                                                self.confirm_kill_id = Some(id.clone());
                                            }
                                        }
                                    }
                                });
                            });
                    }

                    // Quick Genre Tag filter chips (only shown when at least 1 game has a tag)
                    if !tags.is_empty() {
                        Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(15, 20, 34, 205))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 52)))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(
                                            self.active_tag.is_none(),
                                            egui::RichText::new(tr(lang, "All", "الكل")).size(11.0),
                                        )
                                        .clicked()
                                    {
                                        self.active_tag = None;
                                        self.scroll_target = 0.0;
                                    }
                                    for tag in &tags {
                                        let selected = self
                                            .active_tag
                                            .as_deref()
                                            .map(|a| a.eq_ignore_ascii_case(tag))
                                            .unwrap_or(false);
                                        if ui.selectable_label(selected, egui::RichText::new(tag).size(11.0)).clicked() {
                                            self.active_tag = if selected {
                                                None
                                            } else {
                                                Some(tag.clone())
                                            };
                                            self.scroll_target = 0.0;
                                        }
                                    }
                                });
                            });
                    }
                });
            });
    }
}
