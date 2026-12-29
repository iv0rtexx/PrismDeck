#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod auto_categorize;
mod backup;
mod capture;
mod cover_art;
mod discord_ipc;
mod gamepad;
mod i18n;
mod icons;
mod liquid_glass;
mod scanner;
mod sessions;
mod storage;
mod sys_auto;
mod ui;
mod wgc_capture;
mod win_utils;

use app::PrismDeckApp;
use egui::ViewportBuilder;
use storage::{load_config, DockEdge};
use ui::helpers::{viewport_logical_for_work_area, window_top_left_for, SCREEN_GAP_LOGICAL};
use win_utils::{
    acquire_single_instance_or_wake, load_brand_icon_rgba, monitor_dpi_scale_for_point,
    parse_cli_launch_arg, primary_work_area, work_area_for_point,
};

fn main() -> eframe::Result<()> {
    let cli_launch = parse_cli_launch_arg();
    // Prevent duplicate instances; forwards CLI/URI launch or toggles the active dock!
    if !acquire_single_instance_or_wake(cli_launch.as_deref()) {
        return Ok(());
    }

    let config = load_config();
    let edge = config.dock_edge;
    let (work, dpi) = match config.bottom_anchor {
        Some(ref a) => (
            work_area_for_point(a.center_x, a.bottom_y),
            monitor_dpi_scale_for_point(a.center_x, a.bottom_y),
        ),
        None => {
            let w = primary_work_area();
            let d = monitor_dpi_scale_for_point((w.left + w.right) / 2, (w.top + w.bottom) / 2);
            (w, d)
        }
    };
    let (vp_w, vp_h) = viewport_logical_for_work_area(
        edge,
        (work.right - work.left) as f32 / dpi,
        (work.bottom - work.top) as f32 / dpi,
    );
    let win_w_phys = (vp_w * dpi).round() as i32;
    let win_h_phys = (vp_h * dpi).round() as i32;
    let gap_phys = (SCREEN_GAP_LOGICAL * dpi).round() as i32;
    let (init_x, init_y) = match config.bottom_anchor {
        Some(ref a) => {
            let (wx, wy) = window_top_left_for(edge, a.center_x, a.bottom_y, win_w_phys, win_h_phys);
            (wx as f32 / dpi, wy as f32 / dpi)
        }
        None => match edge {
            DockEdge::Bottom => (
                ((work.left + work.right) as f32 / dpi - vp_w) * 0.5,
                (work.bottom as f32 / dpi) - vp_h - SCREEN_GAP_LOGICAL,
            ),
            DockEdge::Left => (
                (work.left + gap_phys) as f32 / dpi,
                ((work.top + work.bottom) as f32 / dpi - vp_h) * 0.5,
            ),
            DockEdge::Right => (
                (work.right - gap_phys - win_w_phys) as f32 / dpi,
                ((work.top + work.bottom) as f32 / dpi - vp_h) * 0.5,
            ),
        },
    };

    let mut viewport = ViewportBuilder::default()
        .with_title("PrismDeck")
        .with_inner_size([vp_w, vp_h])
        .with_position([init_x, init_y])
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false);

    if let Some((w, h, rgba)) = load_brand_icon_rgba(256) {
        viewport = viewport.with_icon(egui::IconData {
            rgba,
            width: w,
            height: h,
        });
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
        Box::new(move |cc| Ok(Box::new(PrismDeckApp::new(cc, config, cli_launch)))),
    )
}
