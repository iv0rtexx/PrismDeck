#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cover_art;
mod gamepad;
mod i18n;
mod icons;
mod liquid_glass;
mod scanner;
mod storage;
mod ui;
mod win_utils;

use app::PrismDeckApp;
use storage::load_config;
use ui::helpers::{viewport_logical_for, SCREEN_GAP_LOGICAL};
use win_utils::{
    acquire_single_instance_or_wake, load_brand_icon_rgba, primary_work_area, system_dpi_scale,
};
use egui::ViewportBuilder;

fn main() -> eframe::Result<()> {
    // Prevent duplicate instances; launching again simply toggles the active dock!
    if !acquire_single_instance_or_wake() {
        return Ok(());
    }

    let config = load_config();
    let (vp_w, vp_h) = viewport_logical_for(config.dock_edge);
    let dpi = system_dpi_scale();
    let work = primary_work_area();
    let default_x = ((work.left + work.right) as f32 / dpi - vp_w) * 0.5;
    let default_y = (work.bottom as f32 / dpi) - vp_h - SCREEN_GAP_LOGICAL;

    let mut viewport = ViewportBuilder::default()
        .with_title("PrismDeck")
        .with_inner_size([vp_w, vp_h])
        .with_position([default_x.max(0.0), default_y.max(0.0)])
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false);

    if let Some((w, h, rgba)) = load_brand_icon_rgba(256) {
        viewport = viewport.with_icon(egui::IconData { rgba, width: w, height: h });
    }

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        vsync: true,
        ..Default::default()
    };

    eframe::run_native(
        "PrismDeck",
        options,
        Box::new(move |cc| Ok(Box::new(PrismDeckApp::new(cc, config)))),
    )
}