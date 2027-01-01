use crate::app::PrismDeckApp;
use crate::i18n::tr;
use crate::storage::{format_session_timer, now_unix, DockEdge, EntryCategory};
use crate::ui::helpers::{ease_out_cubic, is_vertical_edge};
use crate::win_utils::{is_exe_muted, toggle_mute_by_exe_name};
use egui::{
    Align2, Color32, Context, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};
use std::time::Instant;

const COLLECTIONS_PILL_GAP: f32 = 9.0;

impl PrismDeckApp {
    /// Renders the sleek **Detached Floating Glass Pill** for quick collection switching.
    /// Hidden by default; reveals on keyboard shortcuts (`Tab`, `Shift+Tab`, `Ctrl+1..9`)
    /// and auto-hides ~2 seconds after the last keypress (stays open while the cursor is on
    /// the already-visible pill so the user can click a category).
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

        let reveal_timer_active = self
            .collections_pill_reveal_until
            .map(|until| Instant::now() < until)
            .unwrap_or(false);
        if !reveal_timer_active {
            self.collections_pill_reveal_until = None;
        }

        let keep_open_for_hover = self.collections_pill_anim > 0.05 && self.collections_pill_hovered;
        let should_show = reveal_timer_active || keep_open_for_hover;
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
                let x = (dock_rect.center().x - pill_w * 0.5)
                    .clamp(8.0, (vp_w - pill_w - 8.0).max(8.0));
                let y = (dock_rect.min.y - COLLECTIONS_PILL_GAP - pill_h + slide)
                    .clamp(8.0, (vp_h - pill_h - 8.0).max(8.0));
                (x, y)
            }
            DockEdge::Left => {
                let x = (dock_rect.max.x + COLLECTIONS_PILL_GAP - slide)
                    .clamp(8.0, (vp_w - pill_w - 8.0).max(8.0));
                let y = (dock_rect.center().y - pill_h * 0.5)
                    .clamp(8.0, (vp_h - pill_h - 8.0).max(8.0));
                (x, y)
            }
            DockEdge::Right => {
                let x = (dock_rect.min.x - COLLECTIONS_PILL_GAP - pill_w + slide)
                    .clamp(8.0, (vp_w - pill_w - 8.0).max(8.0));
                let y = (dock_rect.center().y - pill_h * 0.5)
                    .clamp(8.0, (vp_h - pill_h - 8.0).max(8.0));
                (x, y)
            }
        };
        let glass_rect = Rect::from_min_size(Pos2::new(x0, y0), Vec2::new(pill_w, pill_h));
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));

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
                            Color32::from_rgba_unmultiplied(
                                56,
                                189,
                                248,
                                (92.0 * pill_alpha) as u8,
                            ),
                        );
                        ui.painter().rect_stroke(
                            chip_rect,
                            CornerRadius::same(cr),
                            Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(
                                    186,
                                    230,
                                    253,
                                    (175.0 * pill_alpha) as u8,
                                ),
                            ),
                            StrokeKind::Inside,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_filled(
                            chip_rect,
                            CornerRadius::same(cr),
                            Color32::from_rgba_unmultiplied(
                                255,
                                255,
                                255,
                                (38.0 * pill_alpha) as u8,
                            ),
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
                        next_selection = Some(if selected && key.is_some() { None } else { key });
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
        let scan_state: Option<(u8, String)> = if self.scanning_pc.load(std::sync::atomic::Ordering::Relaxed) {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
            Some(
                self.scan_progress
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or((0, "Starting...".to_string())),
            )
        } else {
            None
        };
        let active_running: Vec<(String, String, Option<String>, u64)> = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game && self.running_ids_cache.contains(&e.id))
            .map(|e| {
                let start = self
                    .session_unix_cache
                    .get(&e.id)
                    .copied()
                    .unwrap_or_else(now_unix);
                let exe = e.tracked_process.clone().or_else(|| e.exe_name.clone());
                (
                    e.id.clone(),
                    e.title.clone(),
                    exe,
                    now_unix().saturating_sub(start),
                )
            })
            .collect();
        let show_search = !self.search_query.is_empty();
        let show_tiles = self.config.tiles.any_enabled();
        if show_tiles {
            if let Some(next_wait) = self
                .tile_monitor
                .poll_if_due(&self.config.tiles, lang.is_rtl())
            {
                ctx.request_repaint_after(next_wait);
            }
        }

        if active_running.is_empty() && toast_active.is_none() && scan_state.is_none() && !show_search && !show_tiles {
            self.now_playing_rect = None;
            self.aux_strip_rect = None;
            return;
        }

        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        let is_vert = is_vertical_edge(self.dock_edge);
        let local_ptr = ctx.input(|i| i.pointer.hover_pos()).or_else(|| {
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

        let aux_area_id = match self.dock_edge {
            DockEdge::Bottom => egui::Id::new("prismdeck_aux_strip_bottom"),
            DockEdge::Left => egui::Id::new("prismdeck_aux_strip_left"),
            DockEdge::Right => egui::Id::new("prismdeck_aux_strip_right"),
        };
        let aux_resp = egui::Area::new(aux_area_id)
            .pivot(pivot)
            .fixed_pos(base_pos)
            .constrain_to(constrain)
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                let draw_aux_items = |ui: &mut egui::Ui| {
                    if show_search {
                        let match_count = self.visible_games().len();
                        Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(12, 16, 28, 232))
                            .stroke(Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(125, 211, 252, 150),
                            ))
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

                    if let Some((pct, stage)) = &scan_state {
                        let label = if self.scan_kind_apps {
                            tr(
                                lang,
                                &format!("Scanning apps… {pct}%  ·  {stage}"),
                                &format!("جارٍ فحص التطبيقات… {pct}%  ·  {stage}"),
                            )
                        } else {
                            tr(
                                lang,
                                &format!("Scanning games… {pct}%  ·  {stage}"),
                                &format!("جارٍ فحص الألعاب… {pct}%  ·  {stage}"),
                            )
                        };
                        Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(12, 18, 32, 238))
                            .stroke(Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(56, 189, 248, 150),
                            ))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::symmetric(12, 6))
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    ui.label(
                                        egui::RichText::new(label)
                                            .size(11.5)
                                            .color(Color32::from_rgb(186, 230, 253)),
                                    );
                                    let (bar_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(190.0, 4.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        bar_rect,
                                        CornerRadius::same(2),
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                                    );
                                    let fill_w = (bar_rect.width() * (*pct as f32 / 100.0).clamp(0.03, 1.0))
                                        .max(4.0);
                                    let fill_rect = Rect::from_min_size(
                                        bar_rect.min,
                                        Vec2::new(fill_w, bar_rect.height()),
                                    );
                                    ui.painter().rect_filled(
                                        fill_rect,
                                        CornerRadius::same(2),
                                        Color32::from_rgb(56, 189, 248),
                                    );
                                });
                            });
                    }

                    if let Some(msg) = toast_active {
                        Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(14, 24, 34, 230))
                            .stroke(Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(167, 243, 208, 120),
                            ))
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

                    if show_tiles {
                        let snap = &self.tile_monitor.snapshot;
                        let tiles_cfg = &self.config.tiles;
                        let bg_slot = if has_shader {
                            Some(ui.painter().add(egui::Shape::Noop))
                        } else {
                            None
                        };
                        let is_light_tile =
                            self.config.glass_theme == crate::storage::GlassTheme::Frost;
                        let tile_fill = if has_shader {
                            if is_light_tile {
                                Color32::from_rgba_unmultiplied(242, 246, 252, (96.0 * self.opacity) as u8)
                            } else {
                                Color32::from_rgba_unmultiplied(10, 14, 24, (118.0 * self.opacity) as u8)
                            }
                        } else if is_light_tile {
                            Color32::from_rgba_unmultiplied(238, 243, 250, (226.0 * self.opacity) as u8)
                        } else {
                            Color32::from_rgba_unmultiplied(12, 18, 30, (218.0 * self.opacity) as u8)
                        };
                        let tile_border = if is_light_tile {
                            Color32::from_rgba_unmultiplied(15, 23, 42, (46.0 * self.opacity) as u8)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, (44.0 * self.opacity) as u8)
                        };
                        let tile_frame = Frame::new()
                            .fill(tile_fill)
                            .stroke(Stroke::new(1.0_f32, tile_border))
                            .corner_radius(CornerRadius::same(13))
                            .inner_margin(Margin::symmetric(10, 4));
                        let tile_resp = tile_frame.show(ui, |ui| {
                            let draw_tile_items = |ui: &mut egui::Ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 3.0);
                                let is_light = self.config.glass_theme == crate::storage::GlassTheme::Frost;
                                let alpha = (240.0 * self.opacity) as u8;
                                let muted_a = (195.0 * self.opacity) as u8;
                                let text_c = if is_light {
                                    Color32::from_rgba_unmultiplied(15, 23, 42, alpha)
                                } else {
                                    Color32::from_rgba_unmultiplied(240, 246, 255, alpha)
                                };
                                let muted_c = if is_light {
                                    Color32::from_rgba_unmultiplied(71, 85, 105, muted_a)
                                } else {
                                    Color32::from_rgba_unmultiplied(178, 198, 224, muted_a)
                                };
                                let acc_rgb = crate::storage::parse_hex_rgb(&self.config.appearance.accent_hex)
                                    .unwrap_or([56, 189, 248]);
                                let acc_c = Color32::from_rgba_unmultiplied(acc_rgb[0], acc_rgb[1], acc_rgb[2], alpha);
                                let div_c = if is_light {
                                    Color32::from_rgba_unmultiplied(15, 23, 42, (42.0 * self.opacity) as u8)
                                } else {
                                    Color32::from_rgba_unmultiplied(255, 255, 255, (32.0 * self.opacity) as u8)
                                };
                                let track_c = if is_light {
                                    Color32::from_rgba_unmultiplied(15, 23, 42, (36.0 * self.opacity) as u8)
                                } else {
                                    Color32::from_rgba_unmultiplied(255, 255, 255, (34.0 * self.opacity) as u8)
                                };
                                let mut need_sep = false;
                                let mut draw_sep = |ui: &mut egui::Ui| {
                                    if need_sep && !is_vert {
                                        let (dr, _) = ui.allocate_exact_size(Vec2::new(1.0, 14.0), Sense::hover());
                                        ui.painter().line_segment(
                                            [Pos2::new(dr.center().x, dr.top()), Pos2::new(dr.center().x, dr.bottom())],
                                            Stroke::new(1.0_f32, div_c),
                                        );
                                    }
                                    need_sep = true;
                                };
                                let draw_stat = |ui: &mut egui::Ui, label: &str, pct: Option<f32>, fallback: &str| {
                                    let val_txt = pct.map(|p| format!("{p:.0}%")).unwrap_or_else(|| fallback.to_string());
                                    let frac = pct.map(|p| (p / 100.0).clamp(0.0, 1.0)).unwrap_or(0.0);
                                    let bar_c = if frac > 0.85 {
                                        Color32::from_rgba_unmultiplied(248, 113, 113, alpha)
                                    } else {
                                        acc_c
                                    };
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 1.5;
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 3.5;
                                            ui.label(egui::RichText::new(label).size(8.4).color(muted_c));
                                            ui.label(egui::RichText::new(val_txt).size(10.6).strong().color(text_c));
                                        });
                                        let (tr, _) = ui.allocate_exact_size(Vec2::new(34.0, 2.2), Sense::hover());
                                        ui.painter().rect_filled(tr, CornerRadius::same(1), track_c);
                                        if frac > 0.01 {
                                            let fw = (tr.width() * frac).max(2.0);
                                            ui.painter().rect_filled(
                                                Rect::from_min_size(tr.min, Vec2::new(fw, tr.height())),
                                                CornerRadius::same(1),
                                                bar_c,
                                            );
                                        }
                                    });
                                };

                                if tiles_cfg.show_clock && !snap.time_text.is_empty() {
                                    draw_sep(ui);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        // Always render the dock clock in crisp dot-matrix LED style.
                                        {
                                            let sz = crate::ui::quick_hub::dot_matrix_size(
                                                &snap.time_text,
                                                1.9,
                                            );
                                            let (r, _) = ui.allocate_exact_size(sz, Sense::hover());
                                            crate::ui::quick_hub::paint_dot_matrix(
                                                ui.painter(),
                                                r.min,
                                                &snap.time_text,
                                                1.9,
                                                text_c,
                                                22,
                                            );
                                        }
                                        if !snap.date_text.is_empty() {
                                            ui.label(
                                                egui::RichText::new(&snap.date_text)
                                                    .size(9.8)
                                                    .color(muted_c),
                                            );
                                        }
                                    });
                                }
                                if tiles_cfg.show_cpu {
                                    draw_sep(ui);
                                    draw_stat(ui, &tr(lang, "CPU", "معالج"), snap.cpu_pct, "…");
                                }
                                if tiles_cfg.show_ram {
                                    draw_sep(ui);
                                    draw_stat(ui, &tr(lang, "RAM", "ذاكرة"), snap.ram_pct, "…");
                                }
                                if tiles_cfg.show_gpu {
                                    draw_sep(ui);
                                    draw_stat(ui, &tr(lang, "GPU", "رسوميات"), snap.gpu_pct, "—");
                                }
                                if tiles_cfg.show_net {
                                    draw_sep(ui);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 3.0;
                                        if snap.net_ready {
                                            ui.label(egui::RichText::new("↓").size(9.5).color(acc_c));
                                            ui.label(egui::RichText::new(crate::tiles::format_net_rate(snap.net_down_bps)).size(10.0).color(text_c));
                                            ui.label(egui::RichText::new("↑").size(9.5).color(muted_c));
                                            ui.label(egui::RichText::new(crate::tiles::format_net_rate(snap.net_up_bps)).size(10.0).color(text_c));
                                        } else {
                                            ui.label(egui::RichText::new("↓— ↑—").size(9.8).color(muted_c));
                                        }
                                    });
                                }
                            };
                            if is_vert {
                                ui.vertical(|ui| draw_tile_items(ui));
                            } else {
                                ui.horizontal(|ui| draw_tile_items(ui));
                            }
                        });
                        if let Some(idx) = bg_slot {
                            let cb = self.build_glass_pill_callback(
                                tile_resp.response.rect,
                                13.0,
                                self.opacity,
                                local_ptr,
                            );
                            ui.painter().set(idx, egui::Shape::Callback(cb));
                        }
                    }

                    if let Some((ref id, ref title, ref exe_opt, elapsed)) = active_running.first() {
                        let np_bg_slot = if has_shader {
                            Some(ui.painter().add(egui::Shape::Noop))
                        } else {
                            None
                        };
                        let np_resp = Frame::new()
                            .fill(if has_shader {
                                Color32::TRANSPARENT
                            } else {
                                Color32::from_rgba_unmultiplied(12, 18, 30, 218)
                            })
                            .stroke(Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(52, 211, 153, (130.0 * self.opacity) as u8),
                            ))
                            .corner_radius(CornerRadius::same(13))
                            .inner_margin(Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (dot_r, _) =
                                        ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                    ui.painter().circle_filled(
                                        dot_r.center(),
                                        3.6,
                                        Color32::from_rgb(52, 211, 153),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{}  {}",
                                            title,
                                            format_session_timer(*elapsed)
                                        ))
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
                                            egui::RichText::new(mute_lbl).size(10.5).color(
                                                if is_muted {
                                                    Color32::from_rgb(250, 204, 21)
                                                } else {
                                                    Color32::from_rgb(186, 212, 245)
                                                },
                                            ),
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
                                                        tr(
                                                            lang,
                                                            &format!("Muted {title}"),
                                                            &format!("تم كتم {title}"),
                                                        ),
                                                        Instant::now(),
                                                    ));
                                                }
                                                Some(false) => {
                                                    self.muted_entry_ids.remove(id);
                                                    self.toast = Some((
                                                        tr(
                                                            lang,
                                                            &format!("Unmuted {title}"),
                                                            &format!("تم إلغاء كتم {title}"),
                                                        ),
                                                        Instant::now(),
                                                    ));
                                                }
                                                None => {
                                                    let cur = is_exe_muted(exe);
                                                    if cur == Some(true) {
                                                        self.muted_entry_ids.insert(id.clone());
                                                    } else {
                                                        self.toast = Some((
                                                            tr(
                                                                lang,
                                                                "No audio stream active yet",
                                                                "لا يوجد صوت نشط حالياً",
                                                            ),
                                                            Instant::now(),
                                                        ));
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    let confirming =
                                        self.confirm_kill_id.as_deref() == Some(id.as_str());
                                    let btn_txt = if confirming {
                                        tr(lang, "Confirm?", "تأكيد؟")
                                    } else {
                                        tr(lang, "End Task", "إنهاء")
                                    };
                                    let btn = egui::Button::new(
                                        egui::RichText::new(btn_txt).size(10.5).color(
                                            if confirming {
                                                Color32::WHITE
                                            } else {
                                                Color32::from_rgb(248, 113, 113)
                                            },
                                        ),
                                    )
                                    .fill(if confirming {
                                        Color32::from_rgb(220, 38, 38)
                                    } else {
                                        Color32::from_rgba_unmultiplied(248, 113, 113, 28)
                                    });
                                    if ui.add(btn).clicked() {
                                        if confirming {
                                            let outcome =
                                                self.force_kill_entry(id, exe_opt.as_deref());
                                            self.set_kill_outcome_toast(title, outcome);
                                            self.confirm_kill_id = None;
                                        } else {
                                            self.confirm_kill_id = Some(id.clone());
                                        }
                                        ctx.request_repaint();
                                    }
                                });
                            });
                        if let Some(idx) = np_bg_slot {
                            let cb = self.build_glass_pill_callback(
                                np_resp.response.rect,
                                13.0,
                                self.opacity,
                                local_ptr,
                            );
                            ui.painter().set(idx, egui::Shape::Callback(cb));
                        }
                        self.now_playing_rect = Some(np_resp.response.rect);
                    } else {
                        self.now_playing_rect = None;
                    }
                };
                if is_vert {
                    ui.vertical(draw_aux_items);
                } else {
                    ui.horizontal(draw_aux_items);
                }
            });
        self.aux_strip_rect = Some(aux_resp.response.rect);
    }

    /// Renders a live Windows DWM thumbnail preview card in Liquid Glass over a hovered
    /// running app/game icon, and unregisters the DWM handle immediately once dismissed.
    pub(crate) fn draw_hover_dwm_preview(&mut self, ctx: &Context) {
        let overlay_open = self.entry_menu.is_some()
            || self.dock_menu_pos.is_some()
            || self.scan_picker.is_some()
            || self.playtime_dashboard_open
            || self.launching.is_some()
            || !self.is_open
            || self.opacity < 0.35;
        let Some((_id, slot_pos, src_hwnd, win_title, win_count)) =
            self.hover_preview_target.take()
        else {
            self.dwm_thumb.hide();
            return;
        };
        if overlay_open {
            self.dwm_thumb.hide();
            return;
        }

        let hwnd = self.hwnd_raw.load(std::sync::atomic::Ordering::Relaxed);
        let Some(win_rc) = crate::win_utils::window_rect_physical(hwnd) else {
            self.dwm_thumb.hide();
            return;
        };
        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        let lang = self.config.language;
        let card_w = 220.0_f32.min(vp_w - 24.0);
        let card_h = 152.0_f32.min(vp_h - 24.0);
        let card_rect = match self.dock_edge {
            DockEdge::Bottom => {
                let x = (slot_pos.x - card_w * 0.5).clamp(10.0, (vp_w - card_w - 10.0).max(10.0));
                let y = (pill.min.y - card_h - 14.0).clamp(10.0, (vp_h - card_h - 10.0).max(10.0));
                Rect::from_min_size(Pos2::new(x, y), Vec2::new(card_w, card_h))
            }
            DockEdge::Left => {
                let x = (pill.max.x + 14.0).clamp(10.0, (vp_w - card_w - 10.0).max(10.0));
                let y = (slot_pos.y - card_h * 0.5).clamp(10.0, (vp_h - card_h - 10.0).max(10.0));
                Rect::from_min_size(Pos2::new(x, y), Vec2::new(card_w, card_h))
            }
            DockEdge::Right => {
                let x = (pill.min.x - card_w - 14.0).clamp(10.0, (vp_w - card_w - 10.0).max(10.0));
                let y = (slot_pos.y - card_h * 0.5).clamp(10.0, (vp_h - card_h - 10.0).max(10.0));
                Rect::from_min_size(Pos2::new(x, y), Vec2::new(card_w, card_h))
            }
        };

        let local_ptr = ctx.input(|i| i.pointer.hover_pos());
        let has_shader = self
            .glass_renderer
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false);
        let title_trimmed: String = if win_title.chars().count() > 24 {
            let s: String = win_title.chars().take(23).collect();
            format!("{s}…")
        } else {
            win_title
        };
        let header = if win_count > 1 {
            format!("{title_trimmed}  (+{})", win_count - 1)
        } else {
            title_trimmed
        };

        egui::Area::new(egui::Id::new("prismdeck_dwm_hover_preview"))
            .fixed_pos(card_rect.min)
            .interactable(false)
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                if has_shader {
                    self.paint_glass_pill_shader(ui, card_rect, 14.0, self.opacity, local_ptr);
                } else {
                    ui.painter().rect_filled(
                        card_rect,
                        CornerRadius::same(14),
                        Color32::from_rgba_unmultiplied(14, 20, 34, (230.0 * self.opacity) as u8),
                    );
                }
                ui.painter().rect_stroke(
                    card_rect,
                    CornerRadius::same(14),
                    Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(255, 255, 255, (64.0 * self.opacity) as u8),
                    ),
                    StrokeKind::Inside,
                );
                let title_pos = Pos2::new(card_rect.min.x + 10.0, card_rect.min.y + 13.0);
                ui.painter().text(
                    title_pos,
                    Align2::LEFT_CENTER,
                    header,
                    FontId::proportional(11.0),
                    Color32::from_rgba_unmultiplied(242, 246, 255, (245.0 * self.opacity) as u8),
                );
                let hint_pos = Pos2::new(card_rect.max.x - 10.0, card_rect.max.y - 10.0);
                ui.painter().text(
                    hint_pos,
                    Align2::RIGHT_CENTER,
                    tr(lang, "Click to focus", "انقر للتركيز"),
                    FontId::proportional(9.2),
                    Color32::from_rgba_unmultiplied(168, 206, 244, (200.0 * self.opacity) as u8),
                );
            });

        // Reserve inner viewport for live Windows DWM thumbnail compositing
        let thumb_logical = Rect::from_min_max(
            Pos2::new(card_rect.min.x + 9.0, card_rect.min.y + 24.0),
            Pos2::new(card_rect.max.x - 9.0, card_rect.max.y - 20.0),
        );
        let sx = (win_rc.2 - win_rc.0).max(1) as f32 / vp_w.max(1.0);
        let sy = (win_rc.3 - win_rc.1).max(1) as f32 / vp_h.max(1.0);
        let phys_rect = (
            (thumb_logical.min.x * sx).round() as i32,
            (thumb_logical.min.y * sy).round() as i32,
            (thumb_logical.max.x * sx).round() as i32,
            (thumb_logical.max.y * sy).round() as i32,
        );
        let alpha = (248.0 * self.opacity).round().clamp(0.0, 255.0) as u8;
        self.dwm_thumb.show(hwnd, src_hwnd, phys_rect, alpha);
    }

    /// Fans out a `Stack` entry's items inside a floating Liquid Glass popover with
    /// click-to-launch, reorder arrows, Pop-Out to dock, and drag-and-drop into the stack.
    pub(crate) fn draw_stack_popover(&mut self, ctx: &Context) {
        let Some((stack_id, anchor_pos)) = self.open_stack.clone() else {
            return;
        };
        let Some(stack_clone) = self
            .config
            .entries
            .iter()
            .find(|e| e.id == stack_id && e.category.is_stack())
            .cloned()
        else {
            self.open_stack = None;
            return;
        };

        let lang = self.config.language;
        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        let pop_w = 276.0_f32.min(vp_w - 24.0);
        let item_count = stack_clone.stack_items.len().max(1);
        let est_h = (64.0 + item_count as f32 * 40.0).clamp(112.0, (vp_h - 40.0).max(120.0));
        let pop_pos = match self.dock_edge {
            DockEdge::Bottom => Pos2::new(
                (anchor_pos.x - pop_w * 0.5).clamp(10.0, (vp_w - pop_w - 10.0).max(10.0)),
                (pill.min.y - est_h - 14.0).clamp(10.0, (vp_h - est_h - 10.0).max(10.0)),
            ),
            DockEdge::Left => Pos2::new(
                (pill.max.x + 14.0).clamp(10.0, (vp_w - pop_w - 10.0).max(10.0)),
                (anchor_pos.y - est_h * 0.5).clamp(10.0, (vp_h - est_h - 10.0).max(10.0)),
            ),
            DockEdge::Right => Pos2::new(
                (pill.min.x - pop_w - 14.0).clamp(10.0, (vp_w - pop_w - 10.0).max(10.0)),
                (anchor_pos.y - est_h * 0.5).clamp(10.0, (vp_h - est_h - 10.0).max(10.0)),
            ),
        };
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));
        let local_ptr = ctx.input(|i| i.pointer.hover_pos());
        let has_shader = self
            .glass_renderer
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false);

        let mut launch_child: Option<crate::storage::GameEntry> = None;
        let mut pop_out_id: Option<String> = None;
        let mut reorder_op: Option<(String, isize)> = None;
        let mut add_file_clicked = false;
        let mut close_now = false;
        let mut clicked_inside = false;

        let area_resp = egui::Area::new(egui::Id::new("prismdeck_stack_popover"))
            .fixed_pos(pop_pos)
            .constrain_to(constrain)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let bg_slot = if has_shader {
                    Some(ui.painter().add(egui::Shape::Noop))
                } else {
                    None
                };
                let frame_resp = Frame::new()
                    .fill(if has_shader {
                        Color32::TRANSPARENT
                    } else {
                        Color32::from_rgba_unmultiplied(14, 20, 34, 232)
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(255, 255, 255, 62),
                    ))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width((pop_w - 24.0).max(160.0));
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(&stack_clone.title)
                                    .strong()
                                    .size(13.0)
                                    .color(Color32::WHITE),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("×").clicked() {
                                    close_now = true;
                                    clicked_inside = true;
                                }
                                if ui
                                    .small_button(tr(lang, "+ Add", "+ إضافة"))
                                    .clicked()
                                {
                                    add_file_clicked = true;
                                    clicked_inside = true;
                                }
                            });
                        });
                        ui.add_space(4.0);
                        if stack_clone.stack_items.is_empty() {
                            ui.label(
                                egui::RichText::new(tr(
                                    lang,
                                    "Drop files here or right-click any dock item -> Move to Stack.",
                                    "اسحب ملفات هنا أو انقر يميناً على أي عنصر -> نقل إلى المجموعة.",
                                ))
                                .size(10.5)
                                .color(Color32::from_rgb(176, 194, 220)),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .max_height(260.0)
                                .show(ui, |ui| {
                                    for (idx, child) in stack_clone.stack_items.iter().enumerate() {
                                        ui.horizontal(|ui| {
                                            if let Some(tex) = self.textures.get(&child.id) {
                                                let (r, resp) = ui.allocate_exact_size(
                                                    Vec2::splat(26.0),
                                                    Sense::click(),
                                                );
                                                ui.painter().image(
                                                    tex.id(),
                                                    r,
                                                    Rect::from_min_max(
                                                        Pos2::ZERO,
                                                        Pos2::new(1.0, 1.0),
                                                    ),
                                                    Color32::WHITE,
                                                );
                                                if resp.clicked() {
                                                    launch_child = Some(child.clone());
                                                    clicked_inside = true;
                                                }
                                            }
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new(&child.title)
                                                            .size(11.5)
                                                            .color(Color32::from_rgb(236, 242, 252)),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                            {
                                                launch_child = Some(child.clone());
                                                clicked_inside = true;
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button(tr(lang, "Out", "إخراج"))
                                                        .clicked()
                                                    {
                                                        pop_out_id = Some(child.id.clone());
                                                        clicked_inside = true;
                                                    }
                                                    if idx + 1 < stack_clone.stack_items.len()
                                                        && ui.small_button("↓").clicked()
                                                    {
                                                        reorder_op = Some((child.id.clone(), 1));
                                                        clicked_inside = true;
                                                    }
                                                    if idx > 0 && ui.small_button("↑").clicked() {
                                                        reorder_op = Some((child.id.clone(), -1));
                                                        clicked_inside = true;
                                                    }
                                                },
                                            );
                                        });
                                        ui.add_space(2.0);
                                    }
                                });
                        }
                    });
                if let Some(idx) = bg_slot {
                    let cb = self.build_glass_pill_callback(
                        frame_resp.response.rect,
                        16.0,
                        self.opacity,
                        local_ptr,
                    );
                    ui.painter().set(idx, egui::Shape::Callback(cb));
                }
            });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close_now = true;
        }
        if !clicked_inside
            && ctx.input(|i| i.pointer.primary_clicked() || i.pointer.secondary_clicked())
        {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !area_resp.response.rect.expand(6.0).contains(p) {
                    close_now = true;
                }
            }
        }

        if let Some(child) = launch_child {
            let _ = crate::win_utils::launch_entry(&child);
            self.toast = Some((
                format!(
                    "{} {}",
                    tr(lang, "Launched", "تم تشغيل"),
                    child.title
                ),
                Instant::now(),
            ));
            self.open_stack = None;
            ctx.request_repaint();
            return;
        }
        if let Some(pid) = pop_out_id {
            if self.config.pop_entry_from_stack(&stack_id, &pid) {
                let _ = crate::storage::save_config(&self.config);
                ctx.request_repaint();
            }
        }
        if let Some((rid, dir)) = reorder_op {
            if self.config.reorder_stack_item(&stack_id, &rid, dir) {
                let _ = crate::storage::save_config(&self.config);
                ctx.request_repaint();
            }
        }
        if add_file_clicked {
            self.pending_browse = true;
            ctx.request_repaint();
        }
        if close_now {
            self.open_stack = None;
            ctx.request_repaint();
        }
    }

    /// Liquid Glass Local Playtime Dashboard modal showing Top 5 most-played games
    /// and a 30-day local activity heatmap calculated from `games.json`.
    pub(crate) fn draw_playtime_dashboard(&mut self, ctx: &Context) {
        let lang = self.config.language;
        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        let style = self.glass_menu_style();
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));
        let (pivot, anchor) = match self.dock_edge {
            DockEdge::Bottom => (
                Align2::CENTER_BOTTOM,
                Pos2::new(vp_w * 0.5, (pill.min.y - 12.0).clamp(24.0, vp_h - 24.0)),
            ),
            DockEdge::Left => (Align2::LEFT_CENTER, Pos2::new(pill.max.x + 12.0, vp_h * 0.5)),
            DockEdge::Right => (Align2::RIGHT_CENTER, Pos2::new(pill.min.x - 12.0, vp_h * 0.5)),
        };

        let mut close_now = ctx.input(|i| i.key_pressed(egui::Key::Escape));

        let mut top_games: Vec<(String, u64, [u8; 3])> = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game && e.total_play_secs > 0)
            .map(|e| (e.title.clone(), e.total_play_secs, e.accent_rgb))
            .collect();
        top_games.sort_by_key(|a| std::cmp::Reverse(a.1));
        top_games.truncate(5);
        let max_secs = top_games.first().map(|g| g.1).unwrap_or(1).max(1);
        let total_secs: u64 = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game)
            .map(|e| e.total_play_secs)
            .sum();

        let mut day_map = self.config.daily_play_secs.clone();
        for e in &self.config.entries {
            if e.category != EntryCategory::Game {
                continue;
            }
            if let Some(lp) = e.last_played_unix {
                let k = crate::storage::unix_to_date_key(lp);
                day_map.entry(k).or_insert(e.total_play_secs.min(3600));
            }
        }
        let today_unix = now_unix();
        let mut days_30: Vec<(String, u64)> = Vec::with_capacity(30);
        for d in (0..30u64).rev() {
            let ts = today_unix.saturating_sub(d * 86_400);
            let k = crate::storage::unix_to_date_key(ts);
            let secs = day_map.get(&k).copied().unwrap_or(0);
            days_30.push((k, secs));
        }
        let max_day = days_30.iter().map(|(_, s)| *s).max().unwrap_or(1).max(1);

        let area_resp = egui::Area::new(egui::Id::new("prismdeck_playtime_dashboard"))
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
                        ui.set_width(310.0);
                        crate::ui::menus::paint_glass_menu_sheen(ui, style.sheen);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(tr(
                                    lang,
                                    "Playtime Dashboard",
                                    "لوحة وقت اللعب",
                                ))
                                .strong()
                                .size(13.0)
                                .color(style.title_accent),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("x").clicked() {
                                    close_now = true;
                                }
                                ui.label(
                                    egui::RichText::new(crate::storage::format_playtime(total_secs))
                                        .size(11.0)
                                        .color(style.muted),
                                );
                            });
                        });
                        crate::ui::menus::glass_divider(ui);

                        ui.label(
                            egui::RichText::new(tr(
                                lang,
                                "Top 5 Most-Played",
                                "أكثر 5 ألعاب لعباً",
                            ))
                            .strong()
                            .size(11.0)
                            .color(style.text),
                        );
                        ui.add_space(3.0);
                        if top_games.is_empty() {
                            ui.label(
                                egui::RichText::new(tr(
                                    lang,
                                    "No tracked playtime yet",
                                    "لا يوجد وقت لعب مسجّل بعد",
                                ))
                                .size(10.5)
                                .color(style.muted),
                            );
                        } else {
                            for (title, secs, rgb) in &top_games {
                                let frac = (*secs as f32 / max_secs as f32).clamp(0.05, 1.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(crate::ui::helpers::truncate_str(
                                            title, 22,
                                        ))
                                        .size(11.0)
                                        .color(style.text),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(
                                                    crate::storage::format_playtime(*secs),
                                                )
                                                .size(10.5)
                                                .color(style.muted),
                                            );
                                        },
                                    );
                                });
                                let (bar_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 5.0),
                                    Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    bar_rect,
                                    CornerRadius::same(3),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 22),
                                );
                                let fill_r = Rect::from_min_size(
                                    bar_rect.min,
                                    Vec2::new(bar_rect.width() * frac, bar_rect.height()),
                                );
                                ui.painter().rect_filled(
                                    fill_r,
                                    CornerRadius::same(3),
                                    Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                                );
                                ui.add_space(2.0);
                            }
                        }

                        crate::ui::menus::glass_divider(ui);
                        ui.label(
                            egui::RichText::new(tr(
                                lang,
                                "30-Day Activity Heatmap",
                                "خريطة نشاط 30 يوماً",
                            ))
                            .strong()
                            .size(11.0)
                            .color(style.text),
                        );
                        ui.add_space(4.0);
                        for row in days_30.chunks(10) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for (date_key, secs) in row {
                                    let intensity = if *secs == 0 {
                                        0.0
                                    } else {
                                        (*secs as f32 / max_day as f32).clamp(0.22, 1.0)
                                    };
                                    let fill = if intensity <= 0.01 {
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 18)
                                    } else {
                                        Color32::from_rgba_unmultiplied(
                                            56,
                                            189,
                                            248,
                                            (60.0 + intensity * 195.0).round() as u8,
                                        )
                                    };
                                    let (cell, resp) =
                                        ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                                    ui.painter().rect_filled(cell, CornerRadius::same(5), fill);
                                    resp.on_hover_text(format!(
                                        "{date_key}: {}",
                                        crate::storage::format_playtime(*secs)
                                    ));
                                }
                            });
                            ui.add_space(2.0);
                        }
                    });
            });

        if ctx.input(|i| i.pointer.primary_clicked() || i.pointer.secondary_clicked()) {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !area_resp.response.rect.expand(4.0).contains(p) {
                    close_now = true;
                }
            }
        }
        if close_now {
            self.playtime_dashboard_open = false;
            ctx.request_repaint();
        }
    }
}
