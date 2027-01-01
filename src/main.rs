#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio_react;
mod auto_categorize;
mod capture;
mod cover_art;
mod discord_ipc;
mod discord_voice;
mod dwm_preview;
mod gamepad;
mod hub_engine;
mod i18n;
mod icons;
mod liquid_glass;
mod looks;
mod motion;
mod nexus_import;
mod notch_native;
mod playnite_import;
mod scanner;
mod sessions;
mod sound_cues;
mod storage;
mod theme_pack;
mod tiles;
mod ui;
mod updater;
mod win_utils;

use app::PrismDeckApp;
use egui::ViewportBuilder;
use storage::{load_config, DockEdge};
use ui::helpers::{viewport_logical_for_work_area, window_top_left_for, SCREEN_GAP_LOGICAL};
use win_utils::{
    acquire_single_instance_or_wake, attach_parent_console, load_brand_icon_rgba,
    monitor_dpi_scale_for_point, primary_work_area, work_area_for_point,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CliAction {
    Help,
    Version,
}

fn parse_cli_action(args: &[String]) -> Option<CliAction> {
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" | "/?" => return Some(CliAction::Help),
            "-V" | "--version" => return Some(CliAction::Version),
            _ => {}
        }
    }
    None
}

fn version_text() -> String {
    format!("PrismDeck {}", env!("CARGO_PKG_VERSION"))
}

fn help_text() -> String {
    format!(
        "PrismDeck {} — Native Windows 10/11 liquid-glass game & app dock\n\
         \n\
         USAGE:\n\
         \x20\x20PrismDeck.exe [OPTIONS]\n\
         \n\
         OPTIONS:\n\
         \x20\x20-h, --help       Print this help message and exit immediately\n\
         \x20\x20-V, --version    Print version information and exit immediately\n\
         \n\
         Offline by default. Launching with no arguments opens or toggles the dock.",
        env!("CARGO_PKG_VERSION")
    )
}

fn main() -> eframe::Result<()> {
    // Handle --help / --version immediately: zero network, zero disk writes, zero GUI.
    let cli_args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(action) = parse_cli_action(&cli_args) {
        use std::io::Write;
        attach_parent_console();
        let mut out = std::io::stdout();
        match action {
            CliAction::Version => {
                let _ = writeln!(out, "{}", version_text());
            }
            CliAction::Help => {
                let _ = writeln!(out, "{}", help_text());
            }
        }
        let _ = out.flush();
        return Ok(());
    }
    let safe_mode = cli_args.iter().any(|a| a == "--safe");
    let bench_notch = cli_args.iter().any(|a| a == "--bench-notch");

    // Prevent duplicate instances; launching again simply toggles the active dock!
    if !bench_notch && !acquire_single_instance_or_wake() {
        return Ok(());
    }

    let mut config = load_config();
    if safe_mode {
        config.notch_enabled = false;
        config.reduced_motion = true;
        config.audio_reactive = false;
    }
    if bench_notch {
        config.notch_enabled = true;
    }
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
        Box::new(move |cc| Ok(Box::new(PrismDeckApp::new_with_bench(cc, config, bench_notch)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_help_and_version_without_side_effects() {
        assert_eq!(parse_cli_action(&[]), None);
        assert_eq!(parse_cli_action(&["--help".into()]), Some(CliAction::Help));
        assert_eq!(parse_cli_action(&["-h".into()]), Some(CliAction::Help));
        assert_eq!(parse_cli_action(&["/?".into()]), Some(CliAction::Help));
        assert_eq!(
            parse_cli_action(&["--version".into()]),
            Some(CliAction::Version)
        );
        assert_eq!(parse_cli_action(&["-V".into()]), Some(CliAction::Version));
        assert_eq!(parse_cli_action(&["--unknown".into()]), None);
        assert!(version_text().starts_with("PrismDeck "));
        assert!(help_text().contains("--version"));
        assert!(help_text().contains("--help"));
    }
}
