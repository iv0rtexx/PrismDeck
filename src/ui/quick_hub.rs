#![allow(dead_code)]
//! Liquid Glass Quick Hub popover, Dot-Matrix numeral renderer, and optional Pixel Companion.
//!
//! Covers every everyday interaction cleanly without bloat:
//! - Live SMTC Music (album art, title/artist, play/pause/prev/next) + real Per-App WASAPI Mixer
//! - Quick system shortcuts (Master volume/mute, Sound, Display, Night Light, Lock PC)
//! - Dot-Matrix Focus Timer (`25:00` / `15:00` / `5:00`) with session counter
//! - RAM-only Clipboard History (last 24 snippets, click to re-copy, clear)
//! - Drag-and-Drop Quick File Shelf (click to open, reveal folder, clear)
//! - One-click 10 Unified Looks + 9 Glass Materials + Windows Wallpaper swap & Restore

use crate::app::PrismDeckApp;
use crate::hub_engine::{
    lock_workstation, open_windows_uri, set_master_mute, set_master_volume, set_session_volume,
    HubTab, MediaCommand,
};
use crate::i18n::tr;
use crate::looks::{apply_look_wallpaper_async, restore_original_wallpaper, GLASS_MATERIALS, LOOK_PRESETS};
use crate::storage::{parse_hex_rgb, save_config, DockEdge};
use crate::ui::helpers::is_vertical_edge;
use egui::{
    Align2, Color32, Context, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use std::time::Instant;

// Compact 5x7 crisp dot-matrix font glyphs for `0-9` and `:` (Nothing / Windrobe vibe)
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        _ => [0; 7],
    }
}

pub fn dot_matrix_size(text: &str, dot_step: f32) -> Vec2 {
    let mut w = 0.0;
    for ch in text.chars() {
        let gw = match ch {
            ':' => 1.6,
            ' ' => 2.2,
            _ => 5.0,
        };
        w += (gw + 1.2) * dot_step;
    }
    Vec2::new((w - 1.2 * dot_step).max(0.0), 7.0 * dot_step)
}

pub fn paint_dot_matrix(
    painter: &egui::Painter,
    top_left: Pos2,
    text: &str,
    dot_step: f32,
    color: Color32,
    dim_alpha: u8,
) {
    let r = (dot_step * 0.36).max(0.9);
    let dim_col = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), dim_alpha);
    let mut cur_x = top_left.x;
    for ch in text.chars() {
        if ch == ' ' {
            cur_x += (2.2 + 1.2) * dot_step;
            continue;
        }
        let bits = glyph_5x7(ch);
        let cols = if ch == ':' { 1 } else { 5 };
        for (row, mask) in bits.iter().enumerate() {
            for col in 0..cols {
                let cx = cur_x + (col as f32 + 0.5) * dot_step;
                let cy = top_left.y + (row as f32 + 0.5) * dot_step;
                let bit_idx = if ch == ':' { 2 } else { 4 - col };
                let on = ((mask >> bit_idx) & 1) == 1;
                if on {
                    painter.circle_filled(Pos2::new(cx, cy), r, color);
                } else if dim_alpha > 0 {
                    painter.circle_filled(Pos2::new(cx, cy), r * 0.72, dim_col);
                }
            }
        }
        let gw = if ch == ':' { 1.6 } else { 5.0 };
        cur_x += (gw + 1.2) * dot_step;
    }
}

/// Optional tiny pixel companion cat (`Mochi`) perched along the top rim of the dock.
/// Pure vector pixel rects — zero image assets, zero CPU when hidden or disabled.
pub(crate) fn draw_pixel_companion(
    painter: &egui::Painter,
    dock_pill: Rect,
    time_s: f32,
    cursor: Option<Pos2>,
    accent: Color32,
    opacity: f32,
) {
    if opacity < 0.1 {
        return;
    }
    let px = 2.6_f32;
    let cat_w = 12.0 * px;
    let cat_h = 9.0 * px;
    let base_x = (dock_pill.max.x - 94.0).max(dock_pill.min.x + 28.0);
    let base_y = dock_pill.min.y - cat_h + 3.0;
    let hovered = cursor
        .map(|p| Rect::from_min_size(Pos2::new(base_x - 10.0, base_y - 8.0), Vec2::new(cat_w + 20.0, cat_h + 14.0)).contains(p))
        .unwrap_or(false);

    // Subtle idle breathing bob + occasional blink + gentle tail sway
    let bob = if hovered {
        ((time_s * 11.0).sin() * 1.4).round()
    } else {
        ((time_s * 2.1).sin() * 0.5).round()
    };
    let tail_phase = (time_s * if hovered { 7.5 } else { 2.4 }).sin() > 0.15;
    let blink = (time_s % 4.6) > 4.42;

    let a = (opacity * 255.0).round() as u8;
    let fur = Color32::from_rgba_unmultiplied(24, 28, 40, a);
    let fur_hi = Color32::from_rgba_unmultiplied(54, 62, 86, a);
    let ear_in = Color32::from_rgba_unmultiplied(244, 114, 182, (opacity * 210.0).round() as u8);
    let eye_col = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), a);

    let put = |gx: i32, gy: i32, gw: i32, gh: i32, col: Color32| {
        let r = Rect::from_min_size(
            Pos2::new(base_x + gx as f32 * px, base_y + gy as f32 * px + bob),
            Vec2::new(gw as f32 * px, gh as f32 * px),
        );
        painter.rect_filled(r, CornerRadius::same(1), col);
    };

    // Ears
    put(1, 0, 2, 2, fur);
    put(7, 0, 2, 2, fur);
    put(2, 1, 1, 1, ear_in);
    put(7, 1, 1, 1, ear_in);
    // Head + body
    put(1, 2, 8, 4, fur);
    put(2, 2, 6, 1, fur_hi);
    put(2, 6, 7, 3, fur);
    // Little paws resting on dock rim
    put(2, 8, 2, 1, Color32::from_rgba_unmultiplied(226, 232, 240, a));
    put(6, 8, 2, 1, Color32::from_rgba_unmultiplied(226, 232, 240, a));
    // Tail (swishes playfully!)
    if tail_phase {
        put(9, 6, 2, 1, fur);
        put(11, 5, 1, 2, fur);
    } else {
        put(9, 7, 2, 1, fur);
        put(11, 7, 1, 1, fur_hi);
    }
    // Eyes
    if blink {
        put(3, 4, 1, 1, fur_hi);
        put(6, 4, 1, 1, fur_hi);
    } else {
        put(3, 3, 1, 2, eye_col);
        put(6, 3, 1, 2, eye_col);
    }
}

impl PrismDeckApp {
    pub(crate) fn draw_quick_hub(&mut self, ctx: &Context) {
        let target = if self.hub.open && self.is_open { 1.0 } else { 0.0 };
        let dt = ctx.input(|i| i.unstable_dt).clamp(0.001, 0.05);
        if (self.hub.anim - target).abs() > 0.005 {
            let speed = if target > self.hub.anim { 8.5 } else { 10.0 };
            self.hub.anim = (self.hub.anim + (target - self.hub.anim) * (dt * speed).min(1.0))
                .clamp(0.0, 1.0);
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        } else {
            self.hub.anim = target;
        }
        if self.hub.anim <= 0.01 {
            return;
        }

        let lang = self.config.language;
        let is_ar = lang.is_rtl();
        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        let is_vert = is_vertical_edge(self.dock_edge);

        let ap = &self.config.appearance;
        let tint_rgb = parse_hex_rgb(&ap.glass_tint_hex).unwrap_or([11, 17, 32]);
        let accent_rgb = parse_hex_rgb(&ap.accent_hex).unwrap_or([56, 189, 248]);
        let rim_rgb = parse_hex_rgb(&ap.rim_glow_hex).unwrap_or([147, 197, 253]);
        let label_rgb = parse_hex_rgb(&ap.label_color_hex).unwrap_or([241, 245, 249]);

        let is_light = (tint_rgb[0] as u16 + tint_rgb[1] as u16 + tint_rgb[2] as u16) > 520;
        let a = self.hub.anim;
        let panel_fill = Color32::from_rgba_unmultiplied(
            tint_rgb[0],
            tint_rgb[1],
            tint_rgb[2],
            ((if is_light { 244.0 } else { 236.0 }) * a) as u8,
        );
        let card_fill = if is_light {
            Color32::from_rgba_unmultiplied(15, 23, 42, (16.0 * a) as u8)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, (14.0 * a) as u8)
        };
        let accent = Color32::from_rgba_unmultiplied(accent_rgb[0], accent_rgb[1], accent_rgb[2], (255.0 * a) as u8);
        let rim = Color32::from_rgba_unmultiplied(rim_rgb[0], rim_rgb[1], rim_rgb[2], (92.0 * a) as u8);
        let fg = Color32::from_rgba_unmultiplied(label_rgb[0], label_rgb[1], label_rgb[2], (255.0 * a) as u8);
        let muted = if is_light {
            Color32::from_rgba_unmultiplied(51, 65, 85, (195.0 * a) as u8)
        } else {
            Color32::from_rgba_unmultiplied(148, 163, 184, (205.0 * a) as u8)
        };

        let hub_w = 438.0_f32.min(vp_w - 24.0);
        let slide = (1.0 - a) * 14.0;
        let extra_y = if self.aux_strip_rect.is_some() && !is_vert { 42.0 } else { 0.0 };
        let (pivot, anchor) = match self.dock_edge {
            DockEdge::Bottom => (
                Align2::CENTER_BOTTOM,
                Pos2::new(vp_w * 0.5, (pill.min.y - 14.0 - extra_y + slide).max(32.0)),
            ),
            DockEdge::Left => (
                Align2::LEFT_CENTER,
                Pos2::new((pill.max.x + 14.0 - slide).min(vp_w - hub_w - 16.0), vp_h * 0.5),
            ),
            DockEdge::Right => (
                Align2::RIGHT_CENTER,
                Pos2::new((pill.min.x - 14.0 + slide).max(hub_w + 16.0), vp_h * 0.5),
            ),
        };
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));

        // Escape closes hub cleanly
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.hub.open = false;
        }

        let resp = egui::Area::new(egui::Id::new("prismdeck_quick_hub"))
            .pivot(pivot)
            .fixed_pos(anchor)
            .constrain_to(constrain)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(panel_fill)
                    .stroke(Stroke::new(1.1_f32, rim))
                    .corner_radius(CornerRadius::same(22))
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(hub_w - 28.0);
                        ui.set_max_height(430.0);

                        // Top header bar: 5 clean tabs + close glyph
                        ui.horizontal(|ui| {
                            let tabs = [
                                (HubTab::Media, "♪", tr(lang, "Music", "موسيقى")),
                                (HubTab::Focus, "◷", tr(lang, "Focus", "تركيز")),
                                (HubTab::Clipboard, "⧉", tr(lang, "Clips", "الحافظة")),
                                (HubTab::Shelf, "▣", tr(lang, "Shelf", "الرف")),
                                (HubTab::Looks, "✦", tr(lang, "Looks", "المظاهر")),
                            ];
                            for (tab, glyph, tip) in tabs {
                                let selected = self.hub.tab == tab;
                                let btn = egui::Button::new(
                                    egui::RichText::new(format!("{glyph} {tip}"))
                                        .size(11.5)
                                        .color(if selected {
                                            if is_light { Color32::WHITE } else { Color32::from_rgb(8, 12, 22) }
                                        } else {
                                            fg
                                        }),
                                )
                                .fill(if selected { accent } else { card_fill })
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(99))
                                .min_size(Vec2::new(62.0, 26.0));
                                if ui.add(btn).clicked() {
                                    self.hub.tab = tab;
                                    ctx.request_repaint();
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let close = egui::Button::new(
                                    egui::RichText::new("×").size(14.0).color(muted),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE);
                                if ui.add(close).clicked() {
                                    self.hub.open = false;
                                }
                            });
                        });

                        ui.add_space(10.0);

                        match self.hub.tab {
                            HubTab::Media => self.draw_hub_media(ui, ctx, is_ar, is_light, card_fill, accent, fg, muted),
                            HubTab::Focus => self.draw_hub_focus(ui, ctx, is_ar, is_light, card_fill, accent, fg, muted),
                            HubTab::Clipboard => self.draw_hub_clipboard(ui, ctx, is_ar, card_fill, accent, fg, muted),
                            HubTab::Shelf => self.draw_hub_shelf(ui, ctx, is_ar, card_fill, accent, fg, muted),
                            HubTab::Looks => self.draw_hub_looks(ui, ctx, is_ar, is_light, card_fill, accent, fg, muted),
                        }
                    });
            });

        // Click outside Quick Hub (and outside dock) closes cleanly
        if self.hub.open && ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                let inside_hub = resp.response.rect.expand(4.0).contains(pos);
                let inside_dock = pill.expand(4.0).contains(pos);
                let inside_aux = self.aux_strip_rect.map(|r| r.expand(4.0).contains(pos)).unwrap_or(false);
                if !inside_hub && !inside_dock && !inside_aux {
                    self.hub.open = false;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_hub_media(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        is_ar: bool,
        is_light: bool,
        card_fill: Color32,
        accent: Color32,
        fg: Color32,
        muted: Color32,
    ) {
        // Now Playing card (real Windows SMTC + Album Art!)
        egui::Frame::new()
            .fill(card_fill)
            .corner_radius(CornerRadius::same(16))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let art_size = Vec2::splat(52.0);
                    let (art_rect, _) = ui.allocate_exact_size(art_size, Sense::hover());
                    if let Some(ref tex) = self.hub.media_tex {
                        ui.painter().image(
                            tex.id(),
                            art_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        ui.painter().rect_stroke(
                            art_rect,
                            CornerRadius::same(10),
                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
                            StrokeKind::Inside,
                        );
                    } else {
                        ui.painter().rect_filled(art_rect, CornerRadius::same(10), Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36));
                        ui.painter().text(art_rect.center(), Align2::CENTER_CENTER, "♪", FontId::proportional(24.0), accent);
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        let title = if self.hub.media.active && !self.hub.media.title.is_empty() {
                            self.hub.media.title.as_str()
                        } else if is_ar {
                            "لا يوجد تشغيل حالياً"
                        } else {
                            "Nothing playing"
                        };
                        let artist = if self.hub.media.active {
                            if !self.hub.media.artist.is_empty() {
                                format!("{} · {}", self.hub.media.artist, self.hub.media.app_name)
                            } else {
                                self.hub.media.app_name.clone()
                            }
                        } else if is_ar {
                            "شغّل أي صوت للتحكم هنا".to_string()
                        } else {
                            "Play music in Spotify or browser".to_string()
                        };
                        ui.add(egui::Label::new(egui::RichText::new(title).size(13.5).strong().color(fg)).truncate());
                        ui.add(egui::Label::new(egui::RichText::new(artist).size(11.0).color(muted)).truncate());
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let mk = |ui: &mut egui::Ui, label: &str, primary: bool| {
                                ui.add(
                                    egui::Button::new(
                                        egui::RichText::new(label).size(12.0).color(if primary {
                                            if is_light { Color32::WHITE } else { Color32::from_rgb(8, 12, 22) }
                                        } else {
                                            fg
                                        }),
                                    )
                                    .fill(if primary { accent } else { Color32::from_rgba_unmultiplied(255, 255, 255, 18) })
                                    .corner_radius(CornerRadius::same(99))
                                    .min_size(Vec2::new(32.0, 24.0)),
                                )
                            };
                            if mk(ui, "◀|", false).clicked() {
                                self.hub.send_media_command(MediaCommand::Prev);
                            }
                            let play_glyph = if self.hub.media.playing { "❚❚" } else { "▶" };
                            if mk(ui, play_glyph, true).clicked() {
                                self.hub.send_media_command(MediaCommand::PlayPause);
                            }
                            if mk(ui, "|▶", false).clicked() {
                                self.hub.send_media_command(MediaCommand::Next);
                            }
                        });
                    });
                });
            });

        ui.add_space(8.0);

        // Master output volume + quick PC shortcuts (Control Center vibe!)
        egui::Frame::new()
            .fill(card_fill)
            .corner_radius(CornerRadius::same(14))
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let mute_glyph = if self.hub.master_muted { "🔇" } else { "🔊" };
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(mute_glyph).size(12.5).color(fg))
                                .fill(Color32::TRANSPARENT)
                                .min_size(Vec2::new(26.0, 22.0)),
                        )
                        .clicked()
                    {
                        self.hub.master_muted = !self.hub.master_muted;
                        set_master_mute(self.hub.master_muted);
                    }
                    ui.label(
                        egui::RichText::new(if is_ar { "الصوت العام" } else { "Master" })
                            .size(11.5)
                            .color(fg),
                    );
                    let mut v = self.hub.master_vol * 100.0;
                    if ui
                        .add_sized([185.0, 18.0], egui::Slider::new(&mut v, 0.0..=100.0).show_value(false))
                        .changed()
                    {
                        self.hub.master_vol = v / 100.0;
                        set_master_volume(self.hub.master_vol);
                    }
                    ui.label(egui::RichText::new(format!("{:.0}%", v)).size(10.5).color(muted));
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let chips = [
                        (if is_ar { "ليلي" } else { "Night light" }, "ms-settings:nightlight"),
                        (if is_ar { "شاشة" } else { "Display" }, "ms-settings:display"),
                        (if is_ar { "صوت" } else { "Sound" }, "ms-settings:sound"),
                    ];
                    for (lbl, uri) in chips {
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new(lbl).size(10.5).color(muted))
                                    .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 10))
                                    .corner_radius(CornerRadius::same(99)),
                            )
                            .clicked()
                        {
                            open_windows_uri(uri);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(if is_ar { "قفل" } else { "Lock" })
                                        .size(10.5)
                                        .color(muted),
                                )
                                .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 10))
                                .corner_radius(CornerRadius::same(99)),
                            )
                            .clicked()
                        {
                            lock_workstation();
                        }
                    });
                });
            });

        // Per-App WASAPI Volume Mixer
        if !self.hub.sessions.is_empty() {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(if is_ar { "خلاط التطبيقات" } else { "App mixer" })
                    .size(10.5)
                    .color(muted),
            );
            ui.add_space(3.0);
            egui::ScrollArea::vertical().max_height(132.0).show(ui, |ui| {
                for sess in &mut self.hub.sessions {
                    ui.horizontal(|ui| {
                        let m_txt = if sess.muted { "🔇" } else { "♪" };
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(m_txt)
                                        .size(11.0)
                                        .color(if sess.muted { Color32::from_rgb(248, 113, 113) } else { accent }),
                                )
                                .fill(Color32::TRANSPARENT)
                                .min_size(Vec2::new(22.0, 20.0)),
                            )
                            .clicked()
                        {
                            sess.muted = !sess.muted;
                            set_session_volume(sess.pid, sess.volume, Some(sess.muted));
                        }
                        ui.add_sized(
                            [92.0, 18.0],
                            egui::Label::new(egui::RichText::new(&sess.name).size(11.0).color(fg)).truncate(),
                        );
                        let mut pct = sess.volume * 100.0;
                        if ui
                            .add_sized([185.0, 16.0], egui::Slider::new(&mut pct, 0.0..=100.0).show_value(false))
                            .changed()
                        {
                            sess.volume = pct / 100.0;
                            set_session_volume(sess.pid, sess.volume, None);
                        }
                        ui.label(egui::RichText::new(format!("{:.0}%", pct)).size(10.0).color(muted));
                    });
                }
            });
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(260));
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_hub_focus(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        is_ar: bool,
        is_light: bool,
        card_fill: Color32,
        accent: Color32,
        fg: Color32,
        muted: Color32,
    ) {
        egui::Frame::new()
            .fill(card_fill)
            .corner_radius(CornerRadius::same(18))
            .inner_margin(egui::Margin::symmetric(14, 18))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let time_str = self.hub.focus.display_mm_ss();
                    let sz = dot_matrix_size(&time_str, 7.6);
                    let (rect, _) = ui.allocate_exact_size(sz, Sense::hover());
                    paint_dot_matrix(ui.painter(), rect.min, &time_str, 7.6, fg, 26);

                    ui.add_space(10.0);
                    let sprint_lbl = if is_ar {
                        format!("{} جولات مكتملة", self.hub.focus.sprints_done)
                    } else {
                        format!("{} sprints done", self.hub.focus.sprints_done)
                    };
                    ui.label(egui::RichText::new(sprint_lbl).size(11.0).color(muted));
                    ui.add_space(12.0);

                    ui.horizontal(|ui| {
                        let start_lbl = if self.hub.focus.running {
                            if is_ar { "إيقاف" } else { "Pause" }
                        } else if is_ar {
                            "ابدأ"
                        } else {
                            "Start"
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(start_lbl).size(12.5).strong().color(if is_light {
                                        Color32::WHITE
                                    } else {
                                        Color32::from_rgb(8, 12, 22)
                                    }),
                                )
                                .fill(accent)
                                .corner_radius(CornerRadius::same(99))
                                .min_size(Vec2::new(88.0, 30.0)),
                            )
                            .clicked()
                        {
                            self.hub.focus.toggle();
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(if is_ar { "إعادة" } else { "Reset" })
                                        .size(12.0)
                                        .color(fg),
                                )
                                .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 16))
                                .corner_radius(CornerRadius::same(99))
                                .min_size(Vec2::new(68.0, 30.0)),
                            )
                            .clicked()
                        {
                            self.hub.focus.reset();
                        }
                        ui.separator();
                        for mins in [5u32, 15, 25] {
                            let sel = self.hub.focus.duration_secs == mins * 60;
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(format!("{mins}m"))
                                            .size(11.0)
                                            .color(if sel { accent } else { muted }),
                                    )
                                    .fill(Color32::TRANSPARENT),
                                )
                                .clicked()
                            {
                                self.hub.focus.set_preset_minutes(mins);
                            }
                        }
                    });
                });
            });
        if self.hub.focus.running {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_hub_clipboard(
        &mut self,
        ui: &mut egui::Ui,
        _ctx: &Context,
        is_ar: bool,
        card_fill: Color32,
        accent: Color32,
        fg: Color32,
        muted: Color32,
    ) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(if is_ar {
                    "آخر 24 نص — في الذاكرة فقط"
                } else {
                    "Last 24 copies · RAM only"
                })
                .size(11.0)
                .color(muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.hub.clipboard.is_empty()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(if is_ar { "مسح" } else { "Clear" })
                                    .size(10.5)
                                    .color(muted),
                            )
                            .fill(Color32::TRANSPARENT),
                        )
                        .clicked()
                {
                    self.hub.clipboard.clear();
                }
            });
        });
        ui.add_space(4.0);
        if self.hub.clipboard.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(if is_ar {
                        "انسخ أي نص ليظهر هنا"
                    } else {
                        "Copy text anywhere and it appears here."
                    })
                    .size(12.0)
                    .color(muted),
                );
            });
            ui.add_space(24.0);
            return;
        }
        let mut clicked_copy: Option<String> = None;
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for item in &self.hub.clipboard {
                let preview: String = item.lines().next().unwrap_or("").chars().take(68).collect();
                let resp = egui::Frame::new()
                    .fill(card_fill)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(egui::RichText::new(preview).size(11.5).color(fg)).truncate());
                    })
                    .response
                    .interact(Sense::click());
                if resp.hovered() {
                    ui.painter().rect_stroke(resp.rect, CornerRadius::same(10), Stroke::new(1.0_f32, accent), StrokeKind::Inside);
                }
                if resp.clicked() {
                    clicked_copy = Some(item.clone());
                }
                ui.add_space(4.0);
            }
        });
        if let Some(txt) = clicked_copy {
            self.hub.copy_back(&txt);
            self.toast = Some((
                if is_ar { "تم النسخ ✓".into() } else { "Copied ✓".into() },
                Instant::now(),
            ));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_hub_shelf(
        &mut self,
        ui: &mut egui::Ui,
        _ctx: &Context,
        is_ar: bool,
        card_fill: Color32,
        accent: Color32,
        fg: Color32,
        muted: Color32,
    ) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(if is_ar {
                    "اسحب الملفات إلى الدوك للاحتفاظ بها هنا"
                } else {
                    "Drop files onto the dock to hold them here"
                })
                .size(11.0)
                .color(muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.hub.shelf.is_empty()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(if is_ar { "مسح" } else { "Clear" })
                                    .size(10.5)
                                    .color(muted),
                            )
                            .fill(Color32::TRANSPARENT),
                        )
                        .clicked()
                {
                    self.hub.shelf.clear();
                }
            });
        });
        ui.add_space(6.0);
        if self.hub.shelf.is_empty() {
            ui.add_space(26.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("▣").size(26.0).color(accent));
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(if is_ar { "الرف فارغ" } else { "Your shelf is empty." })
                        .size(12.0)
                        .color(muted),
                );
            });
            ui.add_space(26.0);
            return;
        }
        let mut remove_idx: Option<usize> = None;
        egui::ScrollArea::vertical().max_height(250.0).show(ui, |ui| {
            for (idx, item) in self.hub.shelf.iter().enumerate() {
                egui::Frame::new()
                    .fill(card_fill)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(egui::RichText::new(&item.name).size(11.5).color(fg))
                                        .fill(Color32::TRANSPARENT)
                                        .truncate(),
                                )
                                .clicked()
                            {
                                let _ = std::process::Command::new("explorer.exe").arg(&item.path).spawn();
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("×").clicked() {
                                    remove_idx = Some(idx);
                                }
                                if ui.small_button(if is_ar { "مجلد" } else { "Show" }).clicked() {
                                    let _ = std::process::Command::new("explorer.exe")
                                        .arg(format!("/select,{}", item.path.to_string_lossy()))
                                        .spawn();
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });
        if let Some(i) = remove_idx {
            self.hub.shelf.remove(i);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_hub_looks(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        is_ar: bool,
        is_light: bool,
        card_fill: Color32,
        accent: Color32,
        fg: Color32,
        muted: Color32,
    ) {
        ui.horizontal(|ui| {
            let mut swap_wp = self.config.apply_look_wallpaper;
            if ui
                .checkbox(
                    &mut swap_wp,
                    egui::RichText::new(if is_ar { "تغيير الخلفية" } else { "Swap wallpaper" })
                        .size(11.0)
                        .color(fg),
                )
                .changed()
            {
                self.config.apply_look_wallpaper = swap_wp;
                let _ = save_config(&self.config);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.config.original_wallpaper_path.is_some()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(if is_ar { "استعادة الخلفية" } else { "Restore" })
                                    .size(10.5)
                                    .color(accent),
                            )
                            .fill(Color32::TRANSPARENT),
                        )
                        .clicked()
                {
                    match restore_original_wallpaper(&mut self.config) {
                        Ok(()) => {
                            self.toast = Some((
                                if is_ar { "تمت استعادة الخلفية ✓".into() } else { "Original wallpaper restored ✓".into() },
                                Instant::now(),
                            ));
                        }
                        Err(e) => {
                            self.toast = Some((e, Instant::now()));
                        }
                    }
                }
            });
        });
        ui.add_space(6.0);

        // 2-column grid of 10 one-click Looks with rich gradient preview swatches
        let mut chosen_look: Option<usize> = None;
        egui::ScrollArea::vertical().max_height(215.0).show(ui, |ui| {
            egui::Grid::new("hub_looks_grid")
                .num_columns(2)
                .spacing([8.0, 8.0])
                .show(ui, |ui| {
                    for (idx, look) in LOOK_PRESETS.iter().enumerate() {
                        let active = self.config.active_look_id.as_deref() == Some(look.id);
                        let sw_a = Color32::from_rgb(look.wp_mid[0], look.wp_mid[1], look.wp_mid[2]);
                        let sw_b = Color32::from_rgb(look.orb_a[0], look.orb_a[1], look.orb_a[2]);
                        let (card_r, resp) = ui.allocate_exact_size(Vec2::new(194.0, 44.0), Sense::click());
                        ui.painter().rect_filled(card_r, CornerRadius::same(12), sw_a);
                        // Soft orb glow preview inside card
                        ui.painter().circle_filled(
                            Pos2::new(card_r.max.x - 28.0, card_r.center().y),
                            18.0,
                            Color32::from_rgba_unmultiplied(sw_b.r(), sw_b.g(), sw_b.b(), 155),
                        );
                        ui.painter().rect_stroke(
                            card_r,
                            CornerRadius::same(12),
                            Stroke::new(if active { 2.0_f32 } else { 1.0_f32 }, if active { accent } else { Color32::from_rgba_unmultiplied(255, 255, 255, 36) }),
                            StrokeKind::Inside,
                        );
                        let lbl_col = if look.id == "snow_walk" {
                            Color32::from_rgb(15, 23, 42)
                        } else {
                            Color32::WHITE
                        };
                        ui.painter().text(
                            Pos2::new(card_r.min.x + 12.0, card_r.center().y),
                            Align2::LEFT_CENTER,
                            look.label(is_ar),
                            FontId::proportional(11.5),
                            lbl_col,
                        );
                        if resp.clicked() {
                            chosen_look = Some(idx);
                        }
                        if idx % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
        });
        if let Some(i) = chosen_look {
            let look = &LOOK_PRESETS[i];
            look.apply_to_config(&mut self.config);
            apply_look_wallpaper_async(look, &mut self.config);
            let _ = save_config(&self.config);
            self.toast = Some((
                format!("✦ {}", look.label(is_ar)),
                Instant::now(),
            ));
            ctx.request_repaint();
        }

        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(if is_ar { "9 خامات زجاج ومعدن" } else { "9 glass & metal finishes" })
                .size(10.5)
                .color(muted),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for mat in GLASS_MATERIALS {
                let lbl = if is_ar { mat.name_ar } else { mat.name_en };
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(lbl).size(10.5).color(if is_light { fg } else { fg }))
                            .fill(card_fill)
                            .corner_radius(CornerRadius::same(99)),
                    )
                    .clicked()
                {
                    mat.apply(&mut self.config);
                    let _ = save_config(&self.config);
                    ctx.request_repaint();
                }
            }
        });
    }
}
