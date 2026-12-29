use crate::app::PrismDeckApp;
use crate::i18n::tr;
use crate::storage::{format_session_timer, now_unix, DockEdge, EntryCategory};
use crate::ui::helpers::{ease_out_cubic, is_vertical_edge};
use crate::win_utils::{force_kill_by_exe_name, is_exe_muted, toggle_mute_by_exe_name};
use egui::{
    Align2, Color32, Context, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};
use std::time::Instant;

const COLLECTIONS_PILL_GAP: f32 = 9.0;

impl PrismDeckApp {
    /// Renders the sleek **Detached Floating Glass Pill** for quick collection switching.
    /// Hidden by default; smoothly fades & slides in when:
    /// - User presses `Tab`, `Shift+Tab`, or `Ctrl+1..9` (auto-hides after ~2.5s)
    /// - User hovers the inward edge of the Dock or hovers the pill itself
    /// Uses the exact same GLSL 330 Liquid Glass shader, theme, tint, frost, and live blur.
    pub(crate) fn draw_collections_pill(&mut self, ctx: &Context, dt: f32) -> bool {
        let tags = self.unique_tags();
        let has_any_game = self
            .config
            .entries
            .iter()
            .any(|e| e.category == EntryCategory::Game);
        if tags.is_empty() || !has_any_game {
            self.collections_pill_anim = 0.0;
            self.collections_pill_hovered = false;
            return false;
        }

        let (vp_w, vp_h) = self.vp_size();
        let dock_rect = self.current_pill_rect();
        let is_vert = is_vertical_edge(self.dock_edge);
        let lang = self.config.language;
        let is_rtl = lang.is_rtl();

        let local_ptr = ctx.input(|i| i.pointer.hover_pos()).or_else(|| {
            self.cursor_local
                .lock()
                .ok()
                .and_then(|c| *c)
                .map(|p| Pos2::new(p[0], p[1]))
        });

        // Subtle inward-edge hover trigger zone along the Dock
        let trigger_rect = match self.dock_edge {
            DockEdge::Bottom => Rect::from_min_max(
                Pos2::new(dock_rect.min.x + 12.0, dock_rect.min.y - 28.0),
                Pos2::new(dock_rect.max.x - 12.0, dock_rect.min.y + 20.0),
            ),
            DockEdge::Left => Rect::from_min_max(
                Pos2::new(dock_rect.max.x - 20.0, dock_rect.min.y + 12.0),
                Pos2::new(dock_rect.max.x + 28.0, dock_rect.max.y - 12.0),
            ),
            DockEdge::Right => Rect::from_min_max(
                Pos2::new(dock_rect.min.x - 28.0, dock_rect.min.y + 12.0),
                Pos2::new(dock_rect.min.x + 20.0, dock_rect.max.y - 12.0),
            ),
        };

        let hover_edge = local_ptr.map(|p| trigger_rect.contains(p)).unwrap_or(false);
        let reveal_timer_active = self
            .collections_pill_reveal_until
            .map(|until| Instant::now() < until)
            .unwrap_or(false);
        if !reveal_timer_active {
            self.collections_pill_reveal_until = None;
        }

        let should_show = reveal_timer_active || hover_edge || self.collections_pill_hovered;
        let target = if should_show { 1.0 } else { 0.0 };
        let speed = if should_show { 8.5 } else { 4.8 };
        let mut animating = false;
        if self.collections_pill_anim < target {
            self.collections_pill_anim = (self.collections_pill_anim + dt * speed).min(target);
            animating = true;
        } else if self.collections_pill_anim > target {
            self.collections_pill_anim = (self.collections_pill_anim - dt * speed).max(target);
            animating = true;
        }

        if reveal_timer_active {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        if self.collections_pill_anim <= 0.01 {
            self.collections_pill_hovered = false;
            return animating;
        }

        let eased = ease_out_cubic(self.collections_pill_anim);
        let pill_alpha = eased * self.opacity;

        // Build ordered labels respecting EN (LTR) / AR (RTL)
        let mut items: Vec<(Option<String>, String)> = Vec::with_capacity(tags.len() + 1);
        items.push((None, tr(lang, "All", "الكل")));
        for tag in &tags {
            items.push((Some(tag.clone()), tag.clone()));
        }
        if is_rtl && !is_vert {
            items.reverse();
        }

        let font = FontId::proportional(10.8);
        let mut measured: Vec<(Option<String>, String, Vec2)> = Vec::with_capacity(items.len());
        let mut total_w = 0.0_f32;
        let mut max_w = 0.0_f32;
        let chip_h = 21.0_f32;
        let chip_pad_x = 9.0_f32;
        let chip_gap = 4.0_f32;
        ctx.fonts(|f| {
            for (key, lbl) in items {
                let g = f.layout_no_wrap(lbl.clone(), font.clone(), Color32::WHITE);
                let sz = Vec2::new((g.size().x + chip_pad_x * 2.0).max(34.0), chip_h);
                total_w += sz.x;
                max_w = max_w.max(sz.x);
                measured.push((key, lbl, sz));
            }
        });
        if !measured.is_empty() {
            total_w += chip_gap * (measured.len() as f32 - 1.0);
        }

        let outer_pad = if is_vert {
            Vec2::new(6.0, 7.0)
        } else {
            Vec2::new(9.0, 4.5)
        };
        let pill_w = if is_vert {
            (max_w + outer_pad.x * 2.0).clamp(64.0, (vp_w - 110.0).max(80.0))
        } else {
            (total_w + outer_pad.x * 2.0).clamp(96.0, (vp_w - 20.0).max(120.0))
        };
        let pill_h = if is_vert {
            (measured.len() as f32 * chip_h
                + (measured.len().saturating_sub(1)) as f32 * chip_gap
                + outer_pad.y * 2.0)
                .clamp(34.0, (vp_h - 24.0).max(60.0))
        } else {
            chip_h + outer_pad.y * 2.0
        };

        let slide = (1.0 - eased) * 7.0;
        let (x0, y0) = match self.dock_edge {
            DockEdge::Bottom => {
                let x = (dock_rect.center().x - pill_w * 0.5).clamp(8.0, (vp_w - pill_w - 8.0).max(8.0));
                let y = (dock_rect.min.y - COLLECTIONS_PILL_GAP - pill_h + slide)
                    .clamp(8.0, (vp_h - pill_h - 8.0).max(8.0));
                (x, y)
            }
            DockEdge::Left => {
                let x = (dock_rect.max.x + COLLECTIONS_PILL_GAP - slide)
                    .clamp(8.0, (vp_w - pill_w - 8.0).max(8.0));
                let y = (dock_rect.center().y - pill_h * 0.5).clamp(8.0, (vp_h - pill_h - 8.0).max(8.0));
                (x, y)
            }
            DockEdge::Right => {
                let x = (dock_rect.min.x - COLLECTIONS_PILL_GAP - pill_w + slide)
                    .clamp(8.0, (vp_w - pill_w - 8.0).max(8.0));
                let y = (dock_rect.center().y - pill_h * 0.5).clamp(8.0, (vp_h - pill_h - 8.0).max(8.0));
                (x, y)
            }
        };
        let glass_rect = Rect::from_min_size(Pos2::new(x0, y0), Vec2::new(pill_w, pill_h));
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));

        // Paint detached pill with the exact same GLSL 330 Liquid Glass shader!
        let has_shader = self
            .glass_renderer
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false);
        let pill_radius = if is_vert { 16.0 } else { pill_h * 0.5 };

        let mut next_selection: Option<Option<String>> = None;
        let mut hovered_any = local_ptr
            .map(|p| glass_rect.expand(6.0).contains(p))
            .unwrap_or(false);

        egui::Area::new(egui::Id::new("prismdeck_collections_glass_pill"))
            .fixed_pos(glass_rect.min)
            .constrain_to(constrain)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                if has_shader {
                    self.paint_glass_pill_shader(ui, glass_rect, pill_radius, pill_alpha, local_ptr);
                } else {
                    ui.painter().rect_filled(
                        glass_rect,
                        CornerRadius::same(pill_radius.round() as u8),
                        Color32::from_rgba_unmultiplied(15, 20, 34, (210.0 * pill_alpha) as u8),
                    );
                }

                let mut cx = glass_rect.min.x + outer_pad.x;
                let mut cy = glass_rect.min.y + outer_pad.y;
                for (i, (key, label, sz)) in measured.into_iter().enumerate() {
                    let chip_rect = if is_vert {
                        let r = Rect::from_min_size(
                            Pos2::new(glass_rect.min.x + outer_pad.x, cy),
                            Vec2::new(glass_rect.width() - outer_pad.x * 2.0, sz.y),
                        );
                        cy += sz.y + chip_gap;
                        r
                    } else {
                        let r = Rect::from_min_size(Pos2::new(cx, cy), sz);
                        cx += sz.x + chip_gap;
                        r
                    };
                    let resp = ui.interact(
                        chip_rect,
                        ui.id().with(("col_pill_chip", i)),
                        Sense::click(),
                    );
                    if resp.hovered() {
                        hovered_any = true;
                    }
                    let selected = match (&self.active_tag, &key) {
                        (None, None) => true,
                        (Some(a), Some(k)) => a.eq_ignore_ascii_case(k),
                        _ => false,
                    };
                    let cr = (chip_h * 0.5).round() as u8;
                    if selected {
                        ui.painter().rect_filled(
                            chip_rect,
                            CornerRadius::same(cr),
                            Color32::from_rgba_unmultiplied(56, 189, 248, (92.0 * pill_alpha) as u8),
                        );
                        ui.painter().rect_stroke(
                            chip_rect,
                            CornerRadius::same(cr),
                            Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(186, 230, 253, (175.0 * pill_alpha) as u8),
                            ),
                            StrokeKind::Inside,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_filled(
                            chip_rect,
                            CornerRadius::same(cr),
                            Color32::from_rgba_unmultiplied(255, 255, 255, (38.0 * pill_alpha) as u8),
                        );
                    }
                    let text_col = if selected {
                        Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * pill_alpha) as u8)
                    } else {
                        Color32::from_rgba_unmultiplied(220, 232, 252, (225.0 * pill_alpha) as u8)
                    };
                    ui.painter().text(
                        chip_rect.center(),
                        Align2::CENTER_CENTER,
                        label,
                        font.clone(),
                        text_col,
                    );
                    if resp.clicked() {
                        next_selection = Some(if selected && key.is_some() {
                            None
                        } else {
                            key
                        });
                    }
                }
            });

        self.collections_pill_hovered = hovered_any;
        if let Some(sel) = next_selection {
            self.set_active_collection(sel);
            self.reveal_collections_pill();
            ctx.request_repaint();
        }

        animating
    }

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

        if active_running.is_empty() && toast_active.is_none() && !show_search {
            return;
        }

        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        let is_vert = is_vertical_edge(self.dock_edge);
        let extra_offset = if self.collections_pill_anim > 0.02 {
            if is_vert { 126.0 } else { 38.0 }
        } else {
            0.0
        };
        let (pivot, base_pos) = match self.dock_edge {
            DockEdge::Bottom => (
                Align2::CENTER_BOTTOM,
                Pos2::new(vp_w * 0.5, (pill.min.y - 10.0 - extra_offset).max(28.0)),
            ),
            DockEdge::Left => (
                Align2::LEFT_TOP,
                Pos2::new((pill.max.x + 10.0 + extra_offset).min(vp_w - 24.0), pill.min.y),
            ),
            DockEdge::Right => (
                Align2::RIGHT_TOP,
                Pos2::new((pill.min.x - 10.0 - extra_offset).max(24.0), pill.min.y),
            ),
        };
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));

        egui::Area::new(egui::Id::new("prismdeck_aux_strip"))
            .pivot(pivot)
            .fixed_pos(base_pos)
            .constrain_to(constrain)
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
                });
            });
    }
}
