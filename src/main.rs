#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backup;
mod gamepad;
mod icons;
mod liquid_glass;
mod scanner;
mod steamgriddb;
mod storage;
mod wgc_capture;
mod win_utils;

use eframe::egui_glow;
use egui::{
    Align2, Color32, Context, CornerRadius, FontId, Frame, Margin, PaintCallback, Pos2, Rect,
    Sense, Stroke, StrokeKind, TextureHandle, Vec2, ViewportBuilder, ViewportCommand,
};
use liquid_glass::{
    capture_screen_rect_rgba, capture_window_region_rgba, BackdropFrame, GlassUniforms,
    LiquidGlassRenderer,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use storage::{
    format_last_played, format_playtime, format_session_timer, guess_companion_launcher,
    load_config, now_unix, remove_cached_icon, save_config, AppConfig, BottomAnchor,
    CaptureBackend, DockEdge, EntryCategory, GameEntry, GlassTheme, HotkeyConfig,
};
use win_utils::{
    acquire_single_instance_or_wake, activate_game_audio_device, activate_high_perf_power_plan,
    apply_stream_visibility, apply_tool_window_style, browse_folder, browse_game_file,
    browse_icon_file, browse_open_backup_zip, browse_save_backup_zip, clamp_bottom_anchor,
    cursor_pos, find_window_under_rect, focus_window, force_kill_by_exe_name, foreground_exe_name,
    hide_window_for_capture, is_autostart_enabled, is_exe_muted, is_exclusive_fullscreen,
    is_uri_protocol_registered, launch_entry, list_audio_output_devices, load_brand_icon_rgba,
    monitor_bounds_for_point, open_data_folder, open_folder_path, open_install_folder,
    open_releases_page, parse_cli_launch_arg, primary_work_area, raise_topmost,
    rebind_global_hotkey, register_uri_protocol, release_game_audio_device,
    release_high_perf_power_plan, resolve_dropped_path, restore_audio_device_if_active,
    restore_power_plan_if_active, run_hook_command_async, set_autostart_enabled,
    set_suppress_hotkey_in_fullscreen, set_window_bounds_physical, set_window_pos_physical,
    show_window_after_capture, snapshot_running_exes, start_shell_thread, system_dpi_scale,
    toggle_mute_by_exe_name, unregister_uri_protocol, window_rect_physical, work_area_for_point,
    AudioOutputDevice, JobTracker, ScreenPoint, ShellAction,
};

const VP_HORIZ_W: f32 = 1160.0;
const VP_HORIZ_H: f32 = 520.0;
const VP_VERT_W: f32 = 460.0;
const VP_VERT_H: f32 = 980.0;

const PILL_EDGE_PAD: f32 = 24.0;
const SCREEN_GAP_LOGICAL: f32 = 14.0;
const PILL_THICKNESS: f32 = 80.0;
const PILL_COLLAPSED_LEN: f32 = 170.0;
const PILL_COLLAPSED_THICK: f32 = 30.0;
const ICON_BASE: f32 = 46.0;
const ICON_STEP: f32 = 60.0;
const DIVIDER_SPAN: f32 = 22.0;
const ACTION_BTN_SPAN: f32 = 42.0;
const LAUNCH_PULSE_SECS: f32 = 3.0;
const RIPPLE_SECS: f32 = 0.72;
const CENTER_SNAP_PX: i32 = 28;
const EDGE_MORPH_ZONE_PX: i32 = 155;
const AUTOSAVE_SECS: u64 = 60;

const ROULETTE_SPIN_SECS: f32 = 1.25;
const ROULETTE_HOLD_SECS: f32 = 4.5;

fn viewport_logical_for(edge: DockEdge) -> (f32, f32) {
    match edge {
        DockEdge::Bottom => (VP_HORIZ_W, VP_HORIZ_H),
        DockEdge::Left | DockEdge::Right => (VP_VERT_W, VP_VERT_H),
    }
}

fn is_vertical_edge(edge: DockEdge) -> bool {
    matches!(edge, DockEdge::Left | DockEdge::Right)
}

#[derive(Default)]
struct SharedState {
    actions: VecDeque<ShellAction>,
    hotkey_ok: bool,
    hotkey_ready: bool,
    is_open: bool,
    show_in_streams: bool,
    fullscreen_guard: bool,
    capture_backend: CaptureBackend,
    is_dragging: bool,
    viewport_logical: [f32; 2],
    interactive_rect_local: Option<[f32; 4]>,
    pill_rect_local: Option<[f32; 4]>,
    active_game_exes: Vec<String>,
    running_entry_ids: HashSet<String>,
    session_started_unix: HashMap<String, u64>,
    playtime_deltas: HashMap<String, u64>,
    ended_entry_ids: Vec<String>,
    gamepad_events: VecDeque<gamepad::GamepadEvent>,
    launched_game_focused: bool,
}

struct TrackedSession {
    entry_id: String,
    job: Option<JobTracker>,
    tracked_exe: Option<String>,
    post_exit_cmd: Option<String>,
    working_dir: Option<String>,
    high_perf_power: bool,
    custom_audio_device: bool,
    seen_process_alive: bool,
    started_at: Instant,
    started_unix: u64,
    last_tick_at: Instant,
    unflushed_secs: u64,
}

struct LaunchingInfo {
    title: String,
    accent: Color32,
    started: Instant,
}

struct RippleInfo {
    origin: [f32; 2],
    accent: [f32; 3],
    started: Instant,
}

struct RouletteState {
    game_ids: Vec<String>,
    target_idx: usize,
    display_idx: usize,
    started: Instant,
    last_step_bucket: u32,
    landed: bool,
    landed_at: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuMode {
    Main,
    Options,
    Rename,
    EditArgs,
    EditTrackedExe,
    EditTag,
    EditSaveDir,
    EditSweeper,
    EditPreLaunch,
    EditPostExit,
    EditAudioDevice,
    ConfirmReset,
}

struct EntryMenuState {
    entry_id: String,
    pos: Pos2,
    mode: MenuMode,
    input_buf: String,
    just_entered_edit: bool,
    just_opened: bool,
}

struct PrismDeckApp {
    config: AppConfig,
    textures: HashMap<String, TextureHandle>,
    shared: Arc<Mutex<SharedState>>,
    sessions: Arc<Mutex<Vec<TrackedSession>>>,
    hwnd_raw: Arc<AtomicIsize>,
    cursor_inside_local: Arc<AtomicBool>,
    cursor_local: Arc<Mutex<Option<[f32; 2]>>>,
    backdrop_slot: Arc<Mutex<Option<BackdropFrame>>>,
    base_monitor_slot: Arc<Mutex<Option<BackdropFrame>>>,
    backdrop_ver: Arc<AtomicU64>,
    glass_renderer: Arc<Mutex<Option<LiquidGlassRenderer>>>,
    running_ids_cache: HashSet<String>,
    session_unix_cache: HashMap<String, u64>,
    muted_entry_ids: HashSet<String>,
    pending_sweeps: Vec<(String, String, Instant)>,
    active_tag: Option<String>,
    confirm_kill_id: Option<String>,
    search_query: String,
    scroll_offset: f32,
    scroll_target: f32,
    recording_hotkey: bool,
    toast: Option<(String, Instant)>,
    scan_results: Arc<Mutex<Option<Vec<scanner::ScannedCandidate>>>>,
    scan_picker: Option<Vec<scanner::ScannedCandidate>>,
    scan_filter: String,
    scan_picker_focus: bool,
    scanning_pc: Arc<AtomicBool>,

    // Toggle-only visibility state
    dock_edge: DockEdge,
    is_open: bool,
    window_hidden: bool,
    open_anim_start: Instant,
    app_start: Instant,
    launching: Option<LaunchingInfo>,
    ripple: Option<RippleInfo>,
    roulette: Option<RouletteState>,
    last_passthrough: Option<bool>,
    positioned_hwnd: bool,
    hotkey_warning: bool,
    autostart_cached: bool,
    uri_protocol_cached: bool,
    last_autosave: Instant,

    // Smooth springs
    width: f32,
    width_vel: f32,
    height: f32,
    height_vel: f32,
    opacity: f32,
    opacity_vel: f32,
    edge_slide: f32,
    edge_slide_vel: f32,
    aura_rgb: [f32; 3],
    aura_strength: f32,
    aura_target_rgb: [f32; 3],
    aura_target_str: f32,
    icon_scales: HashMap<String, (f32, f32)>,

    // Menus & drag
    entry_menu: Option<EntryMenuState>,
    entry_menu_anim: f32,
    entry_menu_closing: bool,
    dock_menu_pos: Option<Pos2>,
    dock_menu_just_opened: bool,
    dock_menu_glass_mode: bool,
    dock_menu_collections_mode: bool,
    dock_menu_sgdb_mode: bool,
    new_collection_buf: String,
    sgdb_key_buf: String,
    sgdb_fetch_result: Arc<Mutex<Option<(String, Result<icons::ExtractedIcon, String>)>>>,
    dock_menu_anim: f32,
    dock_menu_closing: bool,
    dragging_anchor: bool,
    drag_snapped_center: bool,
    drag_start_cursor: Option<ScreenPoint>,
    drag_start_anchor: Option<(i32, i32)>,
    anchor_center_x: i32,
    anchor_center_y: i32,
    last_frame_time: Instant,
    pending_quit: bool,
    pending_browse: bool,
    pending_export_backup: bool,
    pending_import_backup: bool,
    audio_devices_cache: Vec<AudioOutputDevice>,
    gamepad_selected_idx: Option<usize>,
    pending_cli_launch: Option<String>,
}

impl PrismDeckApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        mut config: AppConfig,
        initial_cli_launch: Option<String>,
    ) -> Self {
        let hwnd_val = cc
            .window_handle()
            .ok()
            .and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                _ => None,
            })
            .unwrap_or(0);

        let edge = config.dock_edge;
        let (vp_w, vp_h) = viewport_logical_for(edge);
        let dpi = system_dpi_scale();
        let win_w_phys = (vp_w * dpi).round() as i32;
        let win_h_phys = (vp_h * dpi).round() as i32;
        let gap_phys = (SCREEN_GAP_LOGICAL * dpi).round() as i32;
        let work = primary_work_area();

        let (default_cx, default_cy) = match edge {
            DockEdge::Bottom => ((work.left + work.right) / 2, work.bottom - gap_phys),
            DockEdge::Left => (work.left + gap_phys, (work.top + work.bottom) / 2),
            DockEdge::Right => (work.right - gap_phys, (work.top + work.bottom) / 2),
        };

        let (anchor_cx, anchor_cy) = match config.bottom_anchor {
            Some(ref a) => match edge {
                DockEdge::Bottom => clamp_bottom_anchor(a.center_x, a.bottom_y, win_w_phys, win_h_phys),
                DockEdge::Left | DockEdge::Right => {
                    let wa = work_area_for_point(a.center_x, a.bottom_y);
                    let ax = if edge == DockEdge::Left {
                        wa.left + gap_phys
                    } else {
                        wa.right - gap_phys
                    };
                    let half = (win_h_phys / 4).max(160);
                    let ay = a
                        .bottom_y
                        .clamp(wa.top + half, (wa.bottom - half).max(wa.top + half));
                    (ax, ay)
                }
            },
            None => (default_cx, default_cy),
        };

        let (wx, wy) = window_top_left_for(edge, anchor_cx, anchor_cy, win_w_phys, win_h_phys);

        if hwnd_val != 0 {
            apply_tool_window_style(hwnd_val, config.show_in_streams);
            set_window_bounds_physical(hwnd_val, wx, wy, win_w_phys, win_h_phys);
            raise_topmost(hwnd_val, false);
        }

        let backdrop_ver = Arc::new(AtomicU64::new(1));
        let initial_backdrop = if config.show_in_streams {
            hide_window_for_capture(hwnd_val);
            let (mx, my, mw, mh) = monitor_bounds_for_point(anchor_cx, anchor_cy);
            let f = capture_screen_rect_rgba(mx, my, mw, mh, 1);
            show_window_after_capture(hwnd_val);
            f
        } else {
            capture_screen_rect_rgba(wx, wy, win_w_phys, win_h_phys, 1)
        };
        let base_monitor_slot = Arc::new(Mutex::new(initial_backdrop.clone()));
        let backdrop_slot = Arc::new(Mutex::new(initial_backdrop));

        let glass_renderer = Arc::new(Mutex::new(
            cc.gl.as_ref().and_then(|gl| LiquidGlassRenderer::new(gl)),
        ));

        let hwnd_raw = Arc::new(AtomicIsize::new(hwnd_val));
        let cursor_inside_local = Arc::new(AtomicBool::new(true));
        let cursor_local = Arc::new(Mutex::new(None));
        let sessions: Arc<Mutex<Vec<TrackedSession>>> = Arc::new(Mutex::new(Vec::new()));
        set_suppress_hotkey_in_fullscreen(
            config.fullscreen_guard && config.suppress_hotkey_in_fullscreen,
        );
        let shared = Arc::new(Mutex::new(SharedState {
            is_open: true,
            show_in_streams: config.show_in_streams,
            fullscreen_guard: config.fullscreen_guard,
            capture_backend: config.capture_backend,
            viewport_logical: [vp_w, vp_h],
            ..Default::default()
        }));

        let mut textures = HashMap::new();
        let mut dirty = false;
        for entry in &mut config.entries {
            let extracted = icons::load_or_extract_icon(entry);
            if entry.accent_rgb != extracted.accent {
                entry.accent_rgb = extracted.accent;
                dirty = true;
            }
            let tex = icons::rgba_to_texture(&cc.egui_ctx, &entry.id, &extracted.rgba);
            textures.insert(entry.id.clone(), tex);
        }
        if dirty {
            let _ = save_config(&config);
        }

        {
            let shared_sh = Arc::clone(&shared);
            let hwnd_sh = Arc::clone(&hwnd_raw);
            let ctx_sh = cc.egui_ctx.clone();
            let shared_st = Arc::clone(&shared);
            let ctx_st = cc.egui_ctx.clone();
            start_shell_thread(
                config.hotkey,
                Arc::new(move |action| {
                    let wake_window = matches!(
                        action,
                        ShellAction::Toggle
                            | ShellAction::AddGame
                            | ShellAction::Center
                            | ShellAction::LaunchGame(_)
                            | ShellAction::Quit
                    );
                    if let Ok(mut s) = shared_sh.lock() {
                        s.actions.push_back(action);
                    }
                    // CRITICAL: winit/eframe stops pumping update() while SW_HIDE is set!
                    // Restore window visibility directly from the shell thread before request_repaint()
                    // so Alt+G / tray click / re-launch wake the dock instantly 100% of the time.
                    if wake_window {
                        let hw = hwnd_sh.load(Ordering::Relaxed);
                        if hw != 0 {
                            show_window_after_capture(hw);
                        }
                    }
                    ctx_sh.request_repaint();
                }),
                Arc::new(move |ok| {
                    if let Ok(mut s) = shared_st.lock() {
                        s.hotkey_ok = ok;
                        s.hotkey_ready = true;
                    }
                    ctx_st.request_repaint();
                }),
            );
        }

        {
            let shared_bg = Arc::clone(&shared);
            let sessions_bg = Arc::clone(&sessions);
            let hwnd_bg = Arc::clone(&hwnd_raw);
            let inside_bg = Arc::clone(&cursor_inside_local);
            let cur_bg = Arc::clone(&cursor_local);
            let backdrop_bg = Arc::clone(&backdrop_slot);
            let base_mon_bg = Arc::clone(&base_monitor_slot);
            let ver_bg = Arc::clone(&backdrop_ver);
            let ctx_bg = cc.egui_ctx.clone();

            std::thread::Builder::new()
                .name("prismdeck-bg".to_string())
                .spawn(move || {
                    let mut last_inside = true;
                    let mut last_under_sig: Option<(isize, u64)> = None;
                    let mut last_pw_tick: u32 = 0;
                    let mut ticks: u32 = 0;
                    let mut gamepad_poller = gamepad::GamepadPoller::default();
                    let mut wgc_session: Option<wgc_capture::WgcCaptureSession> = None;

                    loop {
                        let (is_open, show_in_streams, fullscreen_guard, capture_backend, is_dragging, vp_log, rect_opt, pill_opt, active_exes) =
                            match shared_bg.lock() {
                                Ok(s) => (
                                    s.is_open,
                                    s.show_in_streams,
                                    s.fullscreen_guard,
                                    s.capture_backend,
                                    s.is_dragging,
                                    s.viewport_logical,
                                    s.interactive_rect_local,
                                    s.pill_rect_local,
                                    s.active_game_exes.clone(),
                                ),
                                Err(_) => (false, true, false, CaptureBackend::BitBlt, false, [VP_HORIZ_W, VP_HORIZ_H], None, None, Vec::new()),
                            };

                        let mut wake = false;

                        if ticks % 15 == 0 {
                            if poll_tracked_sessions(&sessions_bg, &shared_bg) {
                                wake = true;
                            }
                            if is_open && !active_exes.is_empty() {
                                if let Some(fg) = foreground_exe_name() {
                                    if active_exes.iter().any(|g| g == &fg) {
                                        if let Ok(mut s) = shared_bg.lock() {
                                            s.launched_game_focused = true;
                                        }
                                        wake = true;
                                    }
                                }
                            }
                        }

                        if is_open {
                            let gp_events = gamepad_poller.poll();
                            if !gp_events.is_empty() {
                                if let Ok(mut s) = shared_bg.lock() {
                                    for ev in gp_events {
                                        s.gamepad_events.push_back(ev);
                                    }
                                }
                                wake = true;
                            }

                            let hwnd = hwnd_bg.load(Ordering::Relaxed);
                            if let Some(win_rc) = window_rect_physical(hwnd) {
                                let win_w_phys = (win_rc.2 - win_rc.0).max(1);
                                let win_h_phys = (win_rc.3 - win_rc.1).max(1);

                                let pause_blur = fullscreen_guard && is_exclusive_fullscreen();

                                if pause_blur {
                                    // Fullscreen Guard / Anti-Stutter active: stop WGC & skip live blur capture.
                                    wgc_session = None;
                                } else if capture_backend == CaptureBackend::Wgc && !show_in_streams {
                                    // WGC (Windows Graphics Capture) live blur backend (~4 fps).
                                    if ticks % 6 == 0 {
                                        let sx = win_w_phys as f32 / vp_log[0].max(1.0);
                                        let sy = win_h_phys as f32 / vp_log[1].max(1.0);
                                        let pad_px = (32.0 * sx).round() as i32;
                                        let pill_rc = match pill_opt {
                                            Some(pr) => (
                                                (win_rc.0 + (pr[0] * sx).floor() as i32 - pad_px).max(win_rc.0),
                                                (win_rc.1 + (pr[1] * sy).floor() as i32 - pad_px).max(win_rc.1),
                                                (win_rc.0 + (pr[2] * sx).ceil() as i32 + pad_px).min(win_rc.2),
                                                (win_rc.1 + (pr[3] * sy).ceil() as i32 + pad_px).min(win_rc.3),
                                            ),
                                            None => win_rc,
                                        };
                                        let cx = (pill_rc.0 + pill_rc.2) / 2;
                                        let cy = (pill_rc.1 + pill_rc.3) / 2;
                                        if wgc_session
                                            .as_ref()
                                            .map(|s| !s.matches_point(cx, cy))
                                            .unwrap_or(true)
                                        {
                                            wgc_session = wgc_capture::WgcCaptureSession::start_for_point(cx, cy);
                                        }
                                        let v = ver_bg.fetch_add(1, Ordering::Relaxed) + 1;
                                        let frame_opt = wgc_session
                                            .as_mut()
                                            .and_then(|s| s.try_capture_region(pill_rc, v))
                                            .or_else(|| {
                                                // Graceful BitBlt fallback if WGC frame not ready or unsupported
                                                let pw = (pill_rc.2 - pill_rc.0).max(1);
                                                let ph = (pill_rc.3 - pill_rc.1).max(1);
                                                capture_screen_rect_rgba(pill_rc.0, pill_rc.1, pw, ph, v)
                                            });
                                        if let Some(frame) = frame_opt {
                                            if let Ok(mut slot) = backdrop_bg.lock() {
                                                *slot = Some(frame);
                                            }
                                            wake = true;
                                        }
                                    }
                                } else if !show_in_streams {
                                    wgc_session = None;
                                    // WDA_EXCLUDEFROMCAPTURE: live BitBlt strictly of the small pill rect
                                    // at ~4 fps (6x smaller & 3x slower than full-viewport 12.5 fps!).
                                    if ticks % 6 == 0 {
                                        let sx = win_w_phys as f32 / vp_log[0].max(1.0);
                                        let sy = win_h_phys as f32 / vp_log[1].max(1.0);
                                        let pad_px = (32.0 * sx).round() as i32;
                                        let pill_rc = match pill_opt {
                                            Some(pr) => (
                                                (win_rc.0 + (pr[0] * sx).floor() as i32 - pad_px).max(win_rc.0),
                                                (win_rc.1 + (pr[1] * sy).floor() as i32 - pad_px).max(win_rc.1),
                                                (win_rc.0 + (pr[2] * sx).ceil() as i32 + pad_px).min(win_rc.2),
                                                (win_rc.1 + (pr[3] * sy).ceil() as i32 + pad_px).min(win_rc.3),
                                            ),
                                            None => win_rc,
                                        };
                                        let pw = (pill_rc.2 - pill_rc.0).max(1);
                                        let ph = (pill_rc.3 - pill_rc.1).max(1);
                                        let v = ver_bg.fetch_add(1, Ordering::Relaxed) + 1;
                                        if let Some(frame) = capture_screen_rect_rgba(
                                            pill_rc.0, pill_rc.1, pw, ph, v,
                                        ) {
                                            if let Ok(mut slot) = backdrop_bg.lock() {
                                                *slot = Some(frame);
                                            }
                                            wake = true;
                                        }
                                    }
                                } else if !is_dragging {
                                    wgc_session = None;
                                    // Stream-visible (WDA_NONE): capture underlying tab on switch/move
                                    // OR lazy 2.5s refresh so DWM isn't hammered with 1080p readbacks!
                                    if ticks % 5 == 0 {
                                        let sx = win_w_phys as f32 / vp_log[0].max(1.0);
                                        let sy = win_h_phys as f32 / vp_log[1].max(1.0);
                                        let pad_px = (36.0 * sx).round() as i32;
                                        let pill_rc = match pill_opt {
                                            Some(pr) => (
                                                (win_rc.0 + (pr[0] * sx).floor() as i32 - pad_px).max(win_rc.0),
                                                (win_rc.1 + (pr[1] * sy).floor() as i32 - pad_px).max(win_rc.1),
                                                (win_rc.0 + (pr[2] * sx).ceil() as i32 + pad_px).min(win_rc.2),
                                                (win_rc.1 + (pr[3] * sy).ceil() as i32 + pad_px).min(win_rc.3),
                                            ),
                                            None => win_rc,
                                        };
                                        let under = find_window_under_rect(hwnd, pill_rc);
                                        let sig_changed = under != last_under_sig;
                                        let periodic_due = ticks.wrapping_sub(last_pw_tick) >= 60;

                                        if let Some((under_hwnd, _sig)) = under {
                                            if sig_changed || periodic_due {
                                                let base_copy = base_mon_bg.lock().ok().and_then(|g| g.clone());
                                                let v = ver_bg.fetch_add(1, Ordering::Relaxed) + 1;
                                                if let Some(frame) = capture_window_region_rgba(
                                                    under_hwnd,
                                                    pill_rc,
                                                    v,
                                                    base_copy.as_ref(),
                                                ) {
                                                    if let Ok(mut slot) = backdrop_bg.lock() {
                                                        *slot = Some(frame);
                                                    }
                                                    last_under_sig = under;
                                                    last_pw_tick = ticks;
                                                    wake = true;
                                                }
                                            }
                                        } else if sig_changed {
                                            // No app window under the pill (Desktop): restore clean base wallpaper!
                                            last_under_sig = None;
                                            let base_copy = base_mon_bg.lock().ok().and_then(|g| g.clone());
                                            if let Some(mut b) = base_copy {
                                                b.version = ver_bg.fetch_add(1, Ordering::Relaxed) + 1;
                                                if let Ok(mut slot) = backdrop_bg.lock() {
                                                    *slot = Some(b);
                                                }
                                                wake = true;
                                            }
                                        }
                                    }
                                }

                                if let (Some(pt), Some(rect)) = (cursor_pos(), rect_opt) {
                                    let lx =
                                        (pt.x - win_rc.0) as f32 * (vp_log[0] / win_w_phys as f32);
                                    let ly =
                                        (pt.y - win_rc.1) as f32 * (vp_log[1] / win_h_phys as f32);
                                    let inside = lx >= rect[0]
                                        && lx <= rect[2]
                                        && ly >= rect[1]
                                        && ly <= rect[3];
                                    if let Ok(mut cp) = cur_bg.lock() {
                                        *cp = Some([lx, ly]);
                                    }
                                    if inside != last_inside {
                                        last_inside = inside;
                                        inside_bg.store(inside, Ordering::Relaxed);
                                        wake = true;
                                    }
                                }
                            }
                        } else {
                            // SW_HIDE / closed: immediately stop & release WGC session and reset gamepad!
                            wgc_session = None;
                            gamepad_poller.reset();
                            last_under_sig = None;
                            if last_inside {
                                last_inside = false;
                                inside_bg.store(false, Ordering::Relaxed);
                            }
                        }

                        ticks = ticks.wrapping_add(1);
                        if wake {
                            ctx_bg.request_repaint();
                        }

                        if is_open {
                            std::thread::sleep(Duration::from_millis(40));
                        } else {
                            std::thread::sleep(Duration::from_millis(500));
                        }
                    }
                })
                .ok();
        }

        let now = Instant::now();
        let (init_w, init_h) = if is_vertical_edge(edge) {
            (PILL_COLLAPSED_THICK, PILL_COLLAPSED_LEN)
        } else {
            (PILL_COLLAPSED_LEN, PILL_COLLAPSED_THICK)
        };

        let initial_active_tag = config.active_collection.clone();
        Self {
            config,
            textures,
            shared,
            sessions,
            hwnd_raw,
            cursor_inside_local,
            cursor_local,
            backdrop_slot,
            base_monitor_slot,
            backdrop_ver,
            glass_renderer,
            running_ids_cache: HashSet::new(),
            session_unix_cache: HashMap::new(),
            muted_entry_ids: HashSet::new(),
            pending_sweeps: Vec::new(),
            active_tag: initial_active_tag,
            confirm_kill_id: None,
            search_query: String::new(),
            scroll_offset: 0.0,
            scroll_target: 0.0,
            recording_hotkey: false,
            toast: None,
            scan_results: Arc::new(Mutex::new(None)),
            scan_picker: None,
            scan_filter: String::new(),
            scan_picker_focus: false,
            scanning_pc: Arc::new(AtomicBool::new(false)),
            dock_edge: edge,
            is_open: true,
            window_hidden: false,
            open_anim_start: now,
            app_start: now,
            launching: None,
            ripple: None,
            roulette: None,
            last_passthrough: None,
            positioned_hwnd: hwnd_val != 0,
            hotkey_warning: false,
            autostart_cached: is_autostart_enabled(),
            uri_protocol_cached: is_uri_protocol_registered(),
            last_autosave: now,
            width: init_w,
            width_vel: 0.0,
            height: init_h,
            height_vel: 0.0,
            opacity: 0.0,
            opacity_vel: 0.0,
            edge_slide: 28.0,
            edge_slide_vel: 0.0,
            aura_rgb: [0.22, 0.74, 0.98],
            aura_strength: 0.0,
            aura_target_rgb: [0.22, 0.74, 0.98],
            aura_target_str: 0.0,
            icon_scales: HashMap::new(),
            entry_menu: None,
            entry_menu_anim: 0.0,
            entry_menu_closing: false,
            dock_menu_pos: None,
            dock_menu_just_opened: false,
            dock_menu_glass_mode: false,
            dock_menu_collections_mode: false,
            dock_menu_sgdb_mode: false,
            new_collection_buf: String::new(),
            sgdb_key_buf: String::new(),
            sgdb_fetch_result: Arc::new(Mutex::new(None)),
            dock_menu_anim: 0.0,
            dock_menu_closing: false,
            dragging_anchor: false,
            drag_snapped_center: false,
            drag_start_cursor: None,
            drag_start_anchor: None,
            anchor_center_x: anchor_cx,
            anchor_center_y: anchor_cy,
            last_frame_time: now,
            pending_quit: false,
            pending_browse: false,
            pending_export_backup: false,
            pending_import_backup: false,
            audio_devices_cache: Vec::new(),
            gamepad_selected_idx: None,
            pending_cli_launch: initial_cli_launch,
        }
    }

    fn vp_size(&self) -> (f32, f32) {
        viewport_logical_for(self.dock_edge)
    }

    fn apply_window_geometry(&self, ctx: &Context, resize: bool) {
        let (vp_w, vp_h) = self.vp_size();
        let dpi = ctx.pixels_per_point().max(1.0);
        let win_w = (vp_w * dpi).round() as i32;
        let win_h = (vp_h * dpi).round() as i32;
        let (wx, wy) =
            window_top_left_for(self.dock_edge, self.anchor_center_x, self.anchor_center_y, win_w, win_h);
        if let Ok(mut s) = self.shared.lock() {
            s.viewport_logical = [vp_w, vp_h];
        }
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        if resize {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(vp_w, vp_h)));
            set_window_bounds_physical(hwnd, wx, wy, win_w, win_h);
        } else {
            set_window_pos_physical(hwnd, wx, wy);
        }
    }

    fn switch_dock_edge(&mut self, ctx: &Context, new_edge: DockEdge, ref_cursor: Option<ScreenPoint>) {
        if self.dock_edge == new_edge {
            return;
        }
        let dpi = ctx.pixels_per_point().max(1.0);
        let gap_phys = (SCREEN_GAP_LOGICAL * dpi).round() as i32;
        let work = match ref_cursor {
            Some(pt) => work_area_for_point(pt.x, pt.y),
            None => work_area_for_point(self.anchor_center_x, self.anchor_center_y),
        };
        let (vp_w, vp_h) = viewport_logical_for(new_edge);
        let win_w = (vp_w * dpi).round() as i32;
        let win_h = (vp_h * dpi).round() as i32;

        let (new_cx, new_cy) = match new_edge {
            DockEdge::Bottom => {
                let cx = ref_cursor
                    .map(|p| p.x)
                    .unwrap_or((work.left + work.right) / 2);
                let (clx, cly) = clamp_bottom_anchor(cx, work.bottom - gap_phys, win_w, win_h);
                (clx, cly)
            }
            DockEdge::Left => {
                let cy = ref_cursor
                    .map(|p| p.y)
                    .unwrap_or((work.top + work.bottom) / 2);
                let half = (win_h / 4).max(160);
                (work.left + gap_phys, cy.clamp(work.top + half, (work.bottom - half).max(work.top + half)))
            }
            DockEdge::Right => {
                let cy = ref_cursor
                    .map(|p| p.y)
                    .unwrap_or((work.top + work.bottom) / 2);
                let half = (win_h / 4).max(160);
                (work.right - gap_phys, cy.clamp(work.top + half, (work.bottom - half).max(work.top + half)))
            }
        };

        self.dock_edge = new_edge;
        self.anchor_center_x = new_cx;
        self.anchor_center_y = new_cy;
        self.config.dock_edge = new_edge;
        self.config.bottom_anchor = Some(BottomAnchor {
            center_x: new_cx,
            bottom_y: new_cy,
        });
        self.entry_menu = None;
        self.dock_menu_pos = None;
        self.open_anim_start = Instant::now();
        self.edge_slide = 20.0;
        self.apply_window_geometry(ctx, true);
        if !self.config.show_in_streams {
            self.capture_backdrop_now();
        }
        let _ = save_config(&self.config);
        ctx.request_repaint();
    }

    fn capture_backdrop_now(&self) {
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        let v = self.backdrop_ver.fetch_add(1, Ordering::Relaxed) + 1;
        let frame = if self.config.show_in_streams {
            // Momentarily hide only during capture when already opaque so our own glass
            // never gets photographed into the backdrop!
            let need_hide = self.opacity > 0.005;
            if need_hide {
                hide_window_for_capture(hwnd);
            }
            let (mx, my, mw, mh) = monitor_bounds_for_point(self.anchor_center_x, self.anchor_center_y);
            let f = capture_screen_rect_rgba(mx, my, mw, mh, v);
            if need_hide {
                show_window_after_capture(hwnd);
            }
            f
        } else if let Some(rc) = window_rect_physical(hwnd) {
            capture_screen_rect_rgba(rc.0, rc.1, rc.2 - rc.0, rc.3 - rc.1, v)
        } else {
            None
        };
        if let Some(f) = frame {
            if self.config.show_in_streams {
                if let Ok(mut b) = self.base_monitor_slot.lock() {
                    *b = Some(f.clone());
                }
            }
            if let Ok(mut slot) = self.backdrop_slot.lock() {
                *slot = Some(f);
            }
        }
    }

    fn apply_glass_theme(&mut self, theme: GlassTheme, ctx: &Context) {
        self.config.glass_theme = theme;
        if theme == GlassTheme::Adaptive {
            self.config.glass_tint = 0.24;
        } else if self.config.glass_tint < 0.28 {
            self.config.glass_tint = 0.42;
        }
        let pill = self.current_pill_rect();
        self.ripple = Some(RippleInfo {
            origin: [pill.center().x, pill.center().y],
            accent: theme.rgb(self.config.glass_custom_hue),
            started: Instant::now(),
        });
        let _ = save_config(&self.config);
        ctx.request_repaint();
    }

    fn center_dock(&mut self, ctx: &Context) {
        let dpi = ctx.pixels_per_point().max(1.0);
        let gap_phys = (SCREEN_GAP_LOGICAL * dpi).round() as i32;
        let work = primary_work_area();
        self.dock_edge = DockEdge::Bottom;
        self.anchor_center_x = (work.left + work.right) / 2;
        self.anchor_center_y = work.bottom - gap_phys;
        self.config.dock_edge = DockEdge::Bottom;
        self.config.bottom_anchor = Some(BottomAnchor {
            center_x: self.anchor_center_x,
            bottom_y: self.anchor_center_y,
        });
        self.apply_window_geometry(ctx, true);
        if !self.config.show_in_streams || self.opacity < 0.02 {
            self.capture_backdrop_now();
        }
        let _ = save_config(&self.config);
        ctx.request_repaint();
    }

    fn add_entry_from_path(&mut self, ctx: &Context, path: &Path) -> bool {
        let Some(mut entry) = resolve_dropped_path(path) else {
            return false;
        };
        let extracted = icons::load_or_extract_icon(&entry);
        entry.accent_rgb = extracted.accent;
        let tex = icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
        self.textures.insert(entry.id.clone(), tex);
        self.config.entries.push(entry);
        let _ = save_config(&self.config);
        true
    }

    fn open_file_browser(&mut self, ctx: &Context) {
        self.entry_menu = None;
        self.dock_menu_pos = None;
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        if let Some(path) = browse_game_file(hwnd) {
            if !self.is_open {
                self.set_open(true, ctx);
            }
            self.add_entry_from_path(ctx, &path);
        }
    }

    fn export_backup_flow(&mut self, ctx: &Context) {
        self.entry_menu = None;
        self.dock_menu_pos = None;
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        if let Some(dest) = browse_save_backup_zip(hwnd) {
            match backup::export_backup_zip(&dest, &self.config) {
                Ok(icon_count) => {
                    self.toast = Some((
                        format!("Exported backup ({} icons)", icon_count),
                        Instant::now(),
                    ));
                }
                Err(e) => {
                    self.toast = Some((format!("Export failed: {e}"), Instant::now()));
                }
            }
            ctx.request_repaint();
        }
    }

    fn import_backup_flow(&mut self, ctx: &Context) {
        self.entry_menu = None;
        self.dock_menu_pos = None;
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        if let Some(src) = browse_open_backup_zip(hwnd) {
            match backup::import_backup_zip(&src) {
                Ok((mut imported_cfg, icon_count)) => {
                    let mut new_textures = HashMap::new();
                    for entry in &mut imported_cfg.entries {
                        let extracted = icons::load_or_extract_icon(entry);
                        entry.accent_rgb = extracted.accent;
                        let tex = icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
                        new_textures.insert(entry.id.clone(), tex);
                    }
                    let count = imported_cfg.entries.len();
                    let new_hk = imported_cfg.hotkey;
                    let new_stream = imported_cfg.show_in_streams;
                    let new_fs_guard = imported_cfg.fullscreen_guard;
                    let new_fs_suppress = imported_cfg.suppress_hotkey_in_fullscreen;
                    let new_backend = imported_cfg.capture_backend;
                    self.config = imported_cfg;
                    self.textures = new_textures;
                    self.active_tag = self.config.active_collection.clone();
                    self.search_query.clear();
                    self.scroll_offset = 0.0;
                    self.scroll_target = 0.0;
                    apply_stream_visibility(hwnd, new_stream);
                    rebind_global_hotkey(new_hk);
                    set_suppress_hotkey_in_fullscreen(new_fs_guard && new_fs_suppress);
                    if let Ok(mut s) = self.shared.lock() {
                        s.show_in_streams = new_stream;
                        s.fullscreen_guard = new_fs_guard;
                        s.capture_backend = new_backend;
                    }
                    let _ = save_config(&self.config);
                    self.toast = Some((
                        format!("Restored {} items & {} icons", count, icon_count),
                        Instant::now(),
                    ));
                }
                Err(e) => {
                    self.toast = Some((format!("Import failed: {e}"), Instant::now()));
                }
            }
            ctx.request_repaint();
        }
    }

    fn run_library_scan(&mut self, ctx: &Context) {
        if self.scanning_pc.swap(true, Ordering::SeqCst) {
            return;
        }
        self.toast = Some(("Scanning PC for games...".to_string(), Instant::now()));
        let existing = self.config.entries.clone();
        let results_arc = Arc::clone(&self.scan_results);
        let scanning_flag = Arc::clone(&self.scanning_pc);
        let ctx_bg = ctx.clone();

        std::thread::Builder::new()
            .name("prismdeck-scanner".to_string())
            .spawn(move || {
                let found = scanner::scan_installed_games(&existing);
                if let Ok(mut r) = results_arc.lock() {
                    *r = Some(found);
                }
                scanning_flag.store(false, Ordering::SeqCst);
                ctx_bg.request_repaint();
            })
            .ok();
        ctx.request_repaint();
    }

    fn drain_scan_results(&mut self, ctx: &Context) {
        if let Some((eid, res)) = self.sgdb_fetch_result.lock().ok().and_then(|mut r| r.take()) {
            match res {
                Ok(extracted) => {
                    if let Some(entry) = self.config.entries.iter_mut().find(|e| e.id == eid) {
                        entry.accent_rgb = extracted.accent;
                        let title = entry.title.clone();
                        let tex = icons::rgba_to_texture(ctx, &eid, &extracted.rgba);
                        self.textures.insert(eid, tex);
                        let _ = save_config(&self.config);
                        self.toast = Some((
                            format!("Fetched SteamGridDB icon for {title}"),
                            Instant::now(),
                        ));
                    }
                }
                Err(e) => {
                    self.toast = Some((format!("SteamGridDB: {e}"), Instant::now()));
                }
            }
            ctx.request_repaint();
        }

        let pending = self.scan_results.lock().ok().and_then(|mut r| r.take());
        let Some(found) = pending else {
            return;
        };
        if found.is_empty() {
            self.toast = Some((
                "PC scan complete - no new games found".to_string(),
                Instant::now(),
            ));
        } else {
            // NEVER auto-add: open the interactive Review & Import picker tab!
            self.entry_menu = None;
            self.dock_menu_pos = None;
            self.scan_filter.clear();
            self.scan_picker = Some(found);
            self.scan_picker_focus = true;
            self.toast = None;
            focus_window(self.hwnd_raw.load(Ordering::Relaxed));
        }
        ctx.request_repaint();
    }

    fn visible_games(&self) -> Vec<GameEntry> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game)
            .filter(|e| match self.active_tag.as_deref() {
                Some(t) => e
                    .tag
                    .as_deref()
                    .map(|et| et.eq_ignore_ascii_case(t))
                    .unwrap_or(false),
                None => true,
            })
            .filter(|e| q.is_empty() || e.title.to_ascii_lowercase().contains(&q))
            .cloned()
            .collect()
    }

    fn unique_tags(&self) -> Vec<String> {
        let mut out = Vec::new();
        for c in &self.config.collections {
            let trimmed = c.trim();
            if !trimmed.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(trimmed)) {
                out.push(trimmed.to_string());
            }
        }
        for e in &self.config.entries {
            if e.category == EntryCategory::Game {
                if let Some(ref t) = e.tag {
                    let trimmed = t.trim();
                    if !trimmed.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(trimmed)) {
                        out.push(trimmed.to_string());
                    }
                }
            }
        }
        out
    }

    fn set_active_collection(&mut self, tag: Option<String>) {
        self.active_tag = tag.clone();
        self.config.active_collection = tag;
        self.scroll_offset = 0.0;
        self.scroll_target = 0.0;
        if self.gamepad_selected_idx.is_some() {
            let count = self.visible_games().len();
            self.gamepad_selected_idx = if count > 0 { Some(0) } else { None };
        }
        let _ = save_config(&self.config);
    }

    fn cycle_collection(&mut self, delta: isize) {
        let tags = self.unique_tags();
        if tags.is_empty() {
            return;
        }
        let total = tags.len() + 1; // 0 = All, 1..=len = tags
        let cur_idx = match self.active_tag.as_deref() {
            None => 0usize,
            Some(a) => tags
                .iter()
                .position(|t| t.eq_ignore_ascii_case(a))
                .map(|i| i + 1)
                .unwrap_or(0),
        };
        let next_idx = ((cur_idx as isize + delta).rem_euclid(total as isize)) as usize;
        let next_tag = if next_idx == 0 {
            None
        } else {
            Some(tags[next_idx - 1].clone())
        };
        self.set_active_collection(next_tag);
    }

    fn start_roulette(&mut self) {
        let game_ids: Vec<String> = self
            .visible_games()
            .into_iter()
            .map(|e| e.id)
            .collect();
        if game_ids.is_empty() {
            return;
        }
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as usize ^ d.as_secs() as usize)
            .unwrap_or(1);
        let target_idx = seed % game_ids.len();
        self.entry_menu = None;
        self.dock_menu_pos = None;
        self.roulette = Some(RouletteState {
            game_ids,
            target_idx,
            display_idx: 0,
            started: Instant::now(),
            last_step_bucket: 0,
            landed: false,
            landed_at: None,
        });
    }

    fn most_played_game_id(&self) -> Option<String> {
        self.config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game && e.total_play_secs >= 60)
            .max_by_key(|e| e.total_play_secs)
            .map(|e| e.id.clone())
    }

    fn drain_shell_and_playtime(&mut self, ctx: &Context) {
        let mut actions = Vec::new();
        let mut dirty = false;
        let mut ended_ids: Vec<String> = Vec::new();

        if let Ok(mut s) = self.shared.lock() {
            while let Some(a) = s.actions.pop_front() {
                actions.push(a);
            }
            self.running_ids_cache = s.running_entry_ids.clone();
            self.session_unix_cache = s.session_started_unix.clone();
            if s.hotkey_ready {
                self.hotkey_warning = !s.hotkey_ok;
            }
            if !s.playtime_deltas.is_empty() {
                let deltas = std::mem::take(&mut s.playtime_deltas);
                for (id, secs) in deltas {
                    if let Some(entry) = self.config.entries.iter_mut().find(|e| e.id == id) {
                        entry.total_play_secs = entry.total_play_secs.saturating_add(secs);
                        entry.last_played_unix = Some(now_unix());
                        dirty = true;
                    }
                }
            }
            if !s.ended_entry_ids.is_empty() {
                ended_ids = std::mem::take(&mut s.ended_entry_ids);
            }
        }

        // Companion Launcher Sweeper: schedule 15s grace timer after game exits!
        for eid in &ended_ids {
            self.muted_entry_ids.remove(eid);
            if let Some(entry) = self.config.entries.iter().find(|e| &e.id == eid) {
                if let Some(ref launcher_exe) = entry.auto_close_launcher {
                    let clean = launcher_exe.trim().to_ascii_lowercase();
                    if !clean.is_empty() {
                        let due = Instant::now() + Duration::from_secs(15);
                        self.pending_sweeps.retain(|(id, _, _)| id != eid);
                        self.pending_sweeps.push((eid.clone(), clean.clone(), due));
                        self.toast = Some((
                            format!("Closing {} in 15s...", launcher_exe.trim()),
                            Instant::now(),
                        ));
                        // Dedicated one-shot timer so the sweep executes reliably even while SW_HIDE!
                        let shared_sw = Arc::clone(&self.shared);
                        let eid_sw = eid.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_secs(15));
                            let relaunched = shared_sw
                                .lock()
                                .map(|s| s.running_entry_ids.contains(&eid_sw))
                                .unwrap_or(false);
                            if !relaunched {
                                let _ = force_kill_by_exe_name(&clean);
                            }
                        });
                    }
                }
            }
        }

        // Prune completed or relaunched sweep records
        if !self.pending_sweeps.is_empty() {
            let now = Instant::now();
            self.pending_sweeps.retain(|(eid, _, due)| {
                !self.running_ids_cache.contains(eid) && now < *due
            });
        }

        let ended = !ended_ids.is_empty();

        for act in actions {
            match act {
                ShellAction::Toggle => self.set_open(!self.is_open, ctx),
                ShellAction::AddGame => self.pending_browse = true,
                ShellAction::Center => {
                    if !self.is_open {
                        self.set_open(true, ctx);
                    }
                    self.center_dock(ctx);
                }
                ShellAction::ToggleAutostart => {
                    let next = !is_autostart_enabled();
                    if set_autostart_enabled(next).is_ok() {
                        self.autostart_cached = next;
                    }
                }
                ShellAction::LaunchGame(target_id) => {
                    self.launch_by_id_or_title(&target_id, ctx);
                }
                ShellAction::Quit => {
                    self.pending_quit = true;
                }
            }
        }

        if ended || (dirty && self.last_autosave.elapsed() >= Duration::from_secs(AUTOSAVE_SECS)) {
            let _ = save_config(&self.config);
            self.last_autosave = Instant::now();
        }
    }

    fn flush_live_sessions_now(&mut self) {
        if let Ok(mut sessions) = self.sessions.lock() {
            let now = Instant::now();
            for sess in sessions.iter_mut() {
                let delta = (now - sess.last_tick_at).as_secs();
                if delta > 0 {
                    sess.last_tick_at = now;
                    sess.unflushed_secs = sess.unflushed_secs.saturating_add(delta);
                }
                if sess.unflushed_secs > 0 {
                    let secs = std::mem::take(&mut sess.unflushed_secs);
                    if let Some(entry) =
                        self.config.entries.iter_mut().find(|e| e.id == sess.entry_id)
                    {
                        entry.total_play_secs = entry.total_play_secs.saturating_add(secs);
                        entry.last_played_unix = Some(now_unix());
                    }
                }
            }
        }
        let _ = save_config(&self.config);
    }

    fn target_pill_size(&self) -> (f32, f32) {
        if self.launching.is_some() {
            return if is_vertical_edge(self.dock_edge) {
                (210.0, 94.0)
            } else {
                (380.0, 70.0)
            };
        }

        let games = self.visible_games().len();
        let launchers = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Launcher)
            .count();

        if games == 0 && launchers == 0 {
            return if is_vertical_edge(self.dock_edge) {
                (PILL_THICKNESS, 180.0)
            } else if self.hotkey_warning {
                (450.0, PILL_THICKNESS)
            } else {
                (420.0, PILL_THICKNESS)
            };
        }

        let g_len = if games > 0 {
            games as f32 * ICON_STEP
        } else {
            34.0
        };
        let l_len = launchers as f32 * ICON_STEP;
        let div_len = if launchers > 0 { DIVIDER_SPAN } else { 0.0 };
        let roulette_len = if games >= 2 { ACTION_BTN_SPAN } else { 0.0 };
        let add_len = ACTION_BTN_SPAN;
        let span = g_len + div_len + l_len + roulette_len + add_len + 36.0;

        if is_vertical_edge(self.dock_edge) {
            (PILL_THICKNESS, span.clamp(190.0, VP_VERT_H - 60.0))
        } else {
            (span.clamp(250.0, VP_HORIZ_W - 60.0), PILL_THICKNESS)
        }
    }

    fn current_pill_rect(&self) -> Rect {
        let (vp_w, vp_h) = self.vp_size();
        let w = self.width.max(30.0);
        let h = self.height.max(30.0);
        match self.dock_edge {
            DockEdge::Bottom => {
                let cx = vp_w * 0.5;
                let bottom = vp_h - PILL_EDGE_PAD + self.edge_slide;
                Rect::from_min_max(Pos2::new(cx - w * 0.5, bottom - h), Pos2::new(cx + w * 0.5, bottom))
            }
            DockEdge::Left => {
                let cy = vp_h * 0.5;
                let left = PILL_EDGE_PAD - self.edge_slide;
                Rect::from_min_max(Pos2::new(left, cy - h * 0.5), Pos2::new(left + w, cy + h * 0.5))
            }
            DockEdge::Right => {
                let cy = vp_h * 0.5;
                let right = vp_w - PILL_EDGE_PAD + self.edge_slide;
                Rect::from_min_max(Pos2::new(right - w, cy - h * 0.5), Pos2::new(right, cy + h * 0.5))
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &Context) {
        if !self.is_open {
            return;
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            if let Some(path) = file.path {
                self.add_entry_from_path(ctx, &path);
            }
        }
    }

    fn launch_by_id_or_title(&mut self, query: &str, ctx: &Context) {
        let q = query.trim();
        if q.is_empty() {
            return;
        }
        let found_id = self
            .config
            .entries
            .iter()
            .find(|e| e.id.eq_ignore_ascii_case(q))
            .or_else(|| {
                self.config
                    .entries
                    .iter()
                    .find(|e| e.title.eq_ignore_ascii_case(q))
            })
            .map(|e| e.id.clone());

        if let Some(id) = found_id {
            if !self.is_open {
                self.set_open(true, ctx);
            }
            let origin = self.current_pill_rect().center();
            self.launch_game(&id, origin);
        } else {
            if !self.is_open {
                self.set_open(true, ctx);
            }
            self.toast = Some((format!("Game not found: {q}"), Instant::now()));
        }
        ctx.request_repaint();
    }

    fn launch_game(&mut self, entry_id: &str, click_origin: Pos2) {
        let Some(entry_idx) = self.config.entries.iter().position(|e| e.id == entry_id) else {
            return;
        };
        let entry = self.config.entries[entry_idx].clone();
        let accent =
            Color32::from_rgb(entry.accent_rgb[0], entry.accent_rgb[1], entry.accent_rgb[2]);
        let accent_f = [
            f32::from(entry.accent_rgb[0]) / 255.0,
            f32::from(entry.accent_rgb[1]) / 255.0,
            f32::from(entry.accent_rgb[2]) / 255.0,
        ];

        self.ripple = Some(RippleInfo {
            origin: [click_origin.x, click_origin.y],
            accent: accent_f,
            started: Instant::now(),
        });
        self.roulette = None;
        self.pending_sweeps.retain(|(id, _, _)| id != entry_id);

        if let Some(ref pre_cmd) = entry.pre_launch_cmd {
            if !pre_cmd.trim().is_empty() {
                run_hook_command_async(pre_cmd.clone(), entry.working_dir.clone());
            }
        }
        let power_activated = if entry.auto_high_perf_power {
            activate_high_perf_power_plan(&entry.id)
        } else {
            false
        };
        let audio_switched = if let Some(ref dev_id) = entry.audio_output_device_id {
            if !dev_id.trim().is_empty() {
                activate_game_audio_device(&entry.id, dev_id)
            } else {
                false
            }
        } else {
            false
        };

        match launch_entry(&entry) {
            Ok(result) => {
                let start_unix = now_unix();
                if let Some(e) = self.config.entries.get_mut(entry_idx) {
                    e.last_played_unix = Some(start_unix);
                    e.launch_count = e.launch_count.saturating_add(1);
                }
                let _ = save_config(&self.config);

                let now = Instant::now();
                let should_track = result.job.is_some() || result.tracked_exe.is_some();
                if should_track {
                    if let Ok(mut s) = self.shared.lock() {
                        if let Some(ref exe) = result.tracked_exe {
                            if !s.active_game_exes.contains(exe) {
                                s.active_game_exes.push(exe.clone());
                            }
                        }
                        s.running_entry_ids.insert(entry.id.clone());
                        s.session_started_unix.insert(entry.id.clone(), start_unix);
                        s.launched_game_focused = false;
                    }

                    let seen_alive = result.job.is_some();
                    if let Ok(mut sess) = self.sessions.lock() {
                        sess.retain(|x| x.entry_id != entry.id);
                        sess.push(TrackedSession {
                            entry_id: entry.id.clone(),
                            job: result.job,
                            tracked_exe: result.tracked_exe,
                            post_exit_cmd: entry.post_exit_cmd.clone(),
                            working_dir: entry.working_dir.clone(),
                            high_perf_power: power_activated,
                            custom_audio_device: audio_switched,
                            seen_process_alive: seen_alive,
                            started_at: now,
                            started_unix: start_unix,
                            last_tick_at: now,
                            unflushed_secs: 0,
                        });
                    }
                    self.running_ids_cache.insert(entry.id.clone());
                    self.session_unix_cache.insert(entry.id.clone(), start_unix);
                } else {
                    if power_activated {
                        release_high_perf_power_plan(&entry.id);
                    }
                    if audio_switched {
                        release_game_audio_device(&entry.id);
                    }
                }

                self.launching = Some(LaunchingInfo {
                    title: entry.title,
                    accent,
                    started: now,
                });
                self.entry_menu = None;
                self.dock_menu_pos = None;
            }
            Err(_) => {
                if power_activated {
                    release_high_perf_power_plan(&entry.id);
                }
                if audio_switched {
                    release_game_audio_device(&entry.id);
                }
                self.launching = Some(LaunchingInfo {
                    title: format!("Failed: {}", entry.title),
                    accent: Color32::from_rgb(248, 113, 113),
                    started: Instant::now(),
                });
            }
        }
    }

    fn set_open(&mut self, open: bool, ctx: &Context) {
        self.is_open = open;
        if let Ok(mut s) = self.shared.lock() {
            s.is_open = open;
            s.launched_game_focused = false;
        }
        if open {
            self.window_hidden = false;
            self.open_anim_start = Instant::now();
            self.launching = None;
            self.roulette = None;
            self.search_query.clear();
            self.last_passthrough = None;
            self.capture_backdrop_now();
            self.apply_window_geometry(ctx, false);
            raise_topmost(self.hwnd_raw.load(Ordering::Relaxed), true);
        } else {
            self.entry_menu = None;
            self.entry_menu_closing = false;
            self.dock_menu_pos = None;
            self.dock_menu_closing = false;
            self.dock_menu_glass_mode = false;
            self.dock_menu_collections_mode = false;
            self.dock_menu_sgdb_mode = false;
            self.recording_hotkey = false;
            self.launching = None;
            self.roulette = None;
            self.ripple = None;
            self.aura_target_str = 0.0;
            self.search_query.clear();
            self.dragging_anchor = false;
            self.gamepad_selected_idx = None;
        }
    }

    fn drain_gamepad_events(&mut self, ctx: &Context) {
        let events: Vec<gamepad::GamepadEvent> = match self.shared.lock() {
            Ok(mut s) => s.gamepad_events.drain(..).collect(),
            Err(_) => return,
        };
        if events.is_empty() || !self.is_open {
            return;
        }

        let games = self.visible_games();
        for ev in events {
            match ev {
                gamepad::GamepadEvent::Back => {
                    if self.scan_picker.is_some() {
                        self.scan_picker = None;
                    } else if self.entry_menu.is_some() {
                        self.entry_menu = None;
                        self.entry_menu_closing = false;
                    } else if self.dock_menu_pos.is_some() {
                        self.dock_menu_pos = None;
                        self.dock_menu_closing = false;
                    } else if !self.search_query.is_empty() {
                        self.search_query.clear();
                    } else {
                        self.set_open(false, ctx);
                    }
                }
                gamepad::GamepadEvent::PrevTab => {
                    self.cycle_collection(-1);
                }
                gamepad::GamepadEvent::NextTab => {
                    self.cycle_collection(1);
                }
                gamepad::GamepadEvent::PrevGame => {
                    if !games.is_empty() {
                        let cur = self.gamepad_selected_idx.unwrap_or(0);
                        let next = if cur == 0 { games.len() - 1 } else { cur - 1 };
                        self.gamepad_selected_idx = Some(next);
                        self.scroll_target = ((next as f32 * ICON_STEP) - ICON_STEP * 2.0).max(0.0);
                    }
                }
                gamepad::GamepadEvent::NextGame => {
                    if !games.is_empty() {
                        let next = match self.gamepad_selected_idx {
                            None => 0,
                            Some(cur) => (cur + 1) % games.len(),
                        };
                        self.gamepad_selected_idx = Some(next);
                        self.scroll_target = ((next as f32 * ICON_STEP) - ICON_STEP * 2.0).max(0.0);
                    }
                }
                gamepad::GamepadEvent::Launch => {
                    if self.entry_menu.is_none()
                        && self.dock_menu_pos.is_none()
                        && self.scan_picker.is_none()
                        && self.launching.is_none()
                    {
                        let idx = self.gamepad_selected_idx.unwrap_or(0);
                        if let Some(target) = games.get(idx) {
                            let origin = self.current_pill_rect().center();
                            self.launch_game(&target.id, origin);
                        }
                    }
                }
            }
        }
        ctx.request_repaint();
    }

    fn update_toggle_and_roulette(&mut self, ctx: &Context) -> bool {
        let mut anim = false;
        let game_focused = match self.shared.lock() {
            Ok(mut s) => {
                let gf = s.launched_game_focused;
                if gf {
                    s.launched_game_focused = false;
                }
                gf
            }
            Err(_) => false,
        };

        if self.is_open
            && self.entry_menu.is_none()
            && self.dock_menu_pos.is_none()
            && self.scan_picker.is_none()
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            if !self.search_query.is_empty() {
                self.search_query.clear();
            } else if self.roulette.is_some() {
                self.roulette = None;
            } else {
                self.set_open(false, ctx);
            }
        }

        if let Some(ref info) = self.launching {
            let elapsed = info.started.elapsed().as_secs_f32();
            if elapsed >= LAUNCH_PULSE_SECS || game_focused {
                self.launching = None;
                self.set_open(false, ctx);
            } else {
                anim = true;
            }
        }

        if let Some(ref rip) = self.ripple {
            if rip.started.elapsed().as_secs_f32() >= RIPPLE_SECS {
                self.ripple = None;
            } else {
                anim = true;
            }
        }

        // Decelerating prism roulette animation!
        let mut landed_accent: Option<[f32; 3]> = None;
        if let Some(ref mut r) = self.roulette {
            if !r.landed {
                let t = (r.started.elapsed().as_secs_f32() / ROULETTE_SPIN_SECS).clamp(0.0, 1.0);
                // Ease-out decelerating step cadence
                let eased = 1.0 - (1.0 - t).powi(3);
                let bucket = (eased * 14.0).floor() as u32;
                if bucket != r.last_step_bucket {
                    r.last_step_bucket = bucket;
                    r.display_idx = (r.display_idx + 1) % r.game_ids.len();
                }
                if t >= 1.0 {
                    r.display_idx = r.target_idx;
                    r.landed = true;
                    r.landed_at = Some(Instant::now());
                    if let Some(e) = self.config.entries.iter().find(|e| e.id == r.game_ids[r.target_idx]) {
                        landed_accent = Some([
                            f32::from(e.accent_rgb[0]) / 255.0,
                            f32::from(e.accent_rgb[1]) / 255.0,
                            f32::from(e.accent_rgb[2]) / 255.0,
                        ]);
                    }
                }
                anim = true;
            } else if let Some(lat) = r.landed_at {
                if lat.elapsed().as_secs_f32() >= ROULETTE_HOLD_SECS {
                    self.roulette = None;
                }
            }
        }
        if let Some(ac) = landed_accent {
            let pill = self.current_pill_rect();
            self.ripple = Some(RippleInfo {
                origin: [pill.center().x, pill.center().y],
                accent: ac,
                started: Instant::now(),
            });
            anim = true;
        }

        anim
    }

    fn step_springs(&mut self, dt: f32) -> bool {
        let (target_w, target_h, target_a, target_slide, stiffness, damping) = if !self.is_open {
            let (cw, ch) = if is_vertical_edge(self.dock_edge) {
                (PILL_COLLAPSED_THICK, PILL_COLLAPSED_LEN)
            } else {
                (PILL_COLLAPSED_LEN, PILL_COLLAPSED_THICK)
            };
            (cw, ch, 0.0, 28.0, 310.0, 30.0)
        } else {
            let (tw, th) = self.target_pill_size();
            (tw, th, 1.0, 0.0, 260.0, 21.0)
        };

        let w_m = spring_step(&mut self.width, &mut self.width_vel, target_w, stiffness, damping, dt);
        let h_m = spring_step(&mut self.height, &mut self.height_vel, target_h, stiffness, damping, dt);
        let a_m = spring_step(&mut self.opacity, &mut self.opacity_vel, target_a, 240.0, 24.0, dt);
        let s_m = spring_step(&mut self.edge_slide, &mut self.edge_slide_vel, target_slide, 280.0, 21.0, dt);

        // Smoothly cross-fade Adaptive Prism Aura toward hovered / roulette game color
        let lerp_k = (dt * 8.5).clamp(0.0, 1.0);
        let mut aura_moving = false;
        for i in 0..3 {
            let diff = self.aura_target_rgb[i] - self.aura_rgb[i];
            if diff.abs() > 0.006 {
                self.aura_rgb[i] += diff * lerp_k;
                aura_moving = true;
            } else {
                self.aura_rgb[i] = self.aura_target_rgb[i];
            }
        }
        let s_diff = self.aura_target_str - self.aura_strength;
        if s_diff.abs() > 0.006 {
            self.aura_strength += s_diff * lerp_k;
            aura_moving = true;
        } else {
            self.aura_strength = self.aura_target_str;
        }

        self.opacity = self.opacity.clamp(0.0, 1.0);
        w_m || h_m || a_m || s_m || aura_moving
    }

    fn sync_passthrough(&mut self, ctx: &Context) {
        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        let active =
            if self.entry_menu.is_some() || self.dock_menu_pos.is_some() || self.scan_picker.is_some() {
                Rect::from_min_max(Pos2::ZERO, Pos2::new(vp_w, vp_h))
            } else {
                pill.expand(18.0)
            };

        let visible_interactive = self.is_open || self.opacity > 0.02;
        if let Ok(mut s) = self.shared.lock() {
            s.viewport_logical = [vp_w, vp_h];
            s.is_dragging = self.dragging_anchor;
            s.pill_rect_local = if visible_interactive {
                Some([pill.min.x, pill.min.y, pill.max.x, pill.max.y])
            } else {
                None
            };
            s.interactive_rect_local = if visible_interactive {
                Some([active.min.x, active.min.y, active.max.x, active.max.y])
            } else {
                None
            };
        }

        let cursor_inside = self.cursor_inside_local.load(Ordering::Relaxed);
        let passthrough = if self.dragging_anchor
            || self.entry_menu.is_some()
            || self.dock_menu_pos.is_some()
            || self.scan_picker.is_some()
        {
            false
        } else if !self.is_open {
            true
        } else {
            !cursor_inside
        };

        if self.last_passthrough != Some(passthrough) {
            self.last_passthrough = Some(passthrough);
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(passthrough));
        }
    }

    fn handle_drag_reposition(&mut self, ctx: &Context, bg_resp: &egui::Response) {
        if bg_resp.double_clicked() {
            self.center_dock(ctx);
            return;
        }

        if bg_resp.drag_started_by(egui::PointerButton::Secondary) {
            self.dock_menu_pos = None;
            self.entry_menu = None;
            if let Some(pt) = cursor_pos() {
                self.dragging_anchor = true;
                self.drag_snapped_center = false;
                self.drag_start_cursor = Some(pt);
                self.drag_start_anchor = Some((self.anchor_center_x, self.anchor_center_y));
            }
        }
        if self.dragging_anchor {
            let right_down = ctx.input(|i| i.pointer.secondary_down());
            if let (Some(start_c), Some((start_cx, start_cy)), Some(now_c)) =
                (self.drag_start_cursor, self.drag_start_anchor, cursor_pos())
            {
                let work = work_area_for_point(now_c.x, now_c.y);

                // Automatic edge morphing! Drag near left/right edge -> vertical column; near bottom -> horizontal pill!
                let desired_edge = if now_c.x <= work.left + EDGE_MORPH_ZONE_PX {
                    DockEdge::Left
                } else if now_c.x >= work.right - EDGE_MORPH_ZONE_PX {
                    DockEdge::Right
                } else if now_c.y >= work.bottom - 200 {
                    DockEdge::Bottom
                } else {
                    self.dock_edge
                };

                if desired_edge != self.dock_edge {
                    self.switch_dock_edge(ctx, desired_edge, Some(now_c));
                    self.drag_start_cursor = Some(now_c);
                    self.drag_start_anchor = Some((self.anchor_center_x, self.anchor_center_y));
                } else {
                    let dpi = ctx.pixels_per_point().max(1.0);
                    let (vp_w, vp_h) = self.vp_size();
                    let win_w = (vp_w * dpi).round() as i32;
                    let win_h = (vp_h * dpi).round() as i32;
                    let gap_phys = (SCREEN_GAP_LOGICAL * dpi).round() as i32;

                    match self.dock_edge {
                        DockEdge::Bottom => {
                            let center_x = (work.left + work.right) / 2;
                            let raw_cx = start_cx + (now_c.x - start_c.x);
                            let raw_by = start_cy + (now_c.y - start_c.y);
                            let (cl_cx, cl_by) = clamp_bottom_anchor(raw_cx, raw_by, win_w, win_h);
                            let final_cx = if (cl_cx - center_x).abs() <= CENTER_SNAP_PX {
                                self.drag_snapped_center = true;
                                center_x
                            } else {
                                self.drag_snapped_center = false;
                                cl_cx
                            };
                            self.anchor_center_x = final_cx;
                            self.anchor_center_y = cl_by;
                        }
                        DockEdge::Left | DockEdge::Right => {
                            let center_y = (work.top + work.bottom) / 2;
                            let raw_cy = start_cy + (now_c.y - start_c.y);
                            let half = (win_h / 4).max(160);
                            let cl_cy = raw_cy.clamp(work.top + half, (work.bottom - half).max(work.top + half));
                            let final_cy = if (cl_cy - center_y).abs() <= CENTER_SNAP_PX {
                                self.drag_snapped_center = true;
                                center_y
                            } else {
                                self.drag_snapped_center = false;
                                cl_cy
                            };
                            self.anchor_center_x = if self.dock_edge == DockEdge::Left {
                                work.left + gap_phys
                            } else {
                                work.right - gap_phys
                            };
                            self.anchor_center_y = final_cy;
                        }
                    }

                    self.apply_window_geometry(ctx, false);
                    if !self.config.show_in_streams {
                        self.capture_backdrop_now();
                    }
                }
            }
            if !right_down {
                self.dragging_anchor = false;
                self.drag_snapped_center = false;
                self.drag_start_cursor = None;
                self.drag_start_anchor = None;
                self.config.dock_edge = self.dock_edge;
                self.config.bottom_anchor = Some(BottomAnchor {
                    center_x: self.anchor_center_x,
                    bottom_y: self.anchor_center_y,
                });
                let _ = save_config(&self.config);
            }
        }
    }

    fn move_entry_in_category(&mut self, id: &str, dir: isize) -> bool {
        let Some(pos) = self.config.entries.iter().position(|e| e.id == id) else {
            return false;
        };
        let cat = self.config.entries[pos].category;
        let same_cat: Vec<usize> = self
            .config
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.category == cat)
            .map(|(i, _)| i)
            .collect();
        let Some(rel) = same_cat.iter().position(|&i| i == pos) else {
            return false;
        };
        let target_rel = rel as isize + dir;
        if target_rel < 0 || target_rel >= same_cat.len() as isize {
            return false;
        }
        self.config.entries.swap(pos, same_cat[target_rel as usize]);
        true
    }

    fn paint_liquid_glass_shader(&self, ui: &mut egui::Ui, pill: Rect, local_ptr: Option<Pos2>) {
        let (vp_w, vp_h) = self.vp_size();
        let (accent_rgb, accent_strength) = if let Some(ref info) = self.launching {
            let t = info.started.elapsed().as_secs_f32();
            let pulse = (t * 4.5).sin() * 0.25 + 0.75;
            (
                [
                    f32::from(info.accent.r()) / 255.0,
                    f32::from(info.accent.g()) / 255.0,
                    f32::from(info.accent.b()) / 255.0,
                ],
                pulse,
            )
        } else if let Some(ref rip) = self.ripple {
            let p = (rip.started.elapsed().as_secs_f32() / RIPPLE_SECS).clamp(0.0, 1.0);
            let rip_str = (1.0 - p) * 0.92;
            if rip_str >= self.aura_strength {
                (rip.accent, rip_str)
            } else {
                (self.aura_rgb, self.aura_strength)
            }
        } else {
            (self.aura_rgb, self.aura_strength)
        };

        let (ripple_origin, ripple_progress) = match self.ripple {
            Some(ref r) => {
                let p = (r.started.elapsed().as_secs_f32() / RIPPLE_SECS).clamp(0.0, 1.0);
                (r.origin, p)
            }
            None => ([pill.center().x, pill.center().y], 0.0),
        };

        let (cursor_local, cursor_active) = match local_ptr {
            Some(p) if pill.expand(36.0).contains(p) => ([p.x, p.y], 1.0),
            Some(p) => ([p.x, p.y], 0.0),
            None => ([pill.center().x, pill.center().y], 0.0),
        };

        let backdrop_subrect = {
            let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
            match (
                window_rect_physical(hwnd),
                self.backdrop_slot.lock().ok().and_then(|g| {
                    g.as_ref()
                        .map(|f| (f.screen_x, f.screen_y, f.screen_w, f.screen_h))
                }),
            ) {
                (Some(wrc), Some((bx, by, bw, bh))) if bw > 0 && bh > 0 => [
                    (wrc.0 - bx) as f32 / bw as f32,
                    (wrc.1 - by) as f32 / bh as f32,
                    (wrc.2 - wrc.0).max(1) as f32 / bw as f32,
                    (wrc.3 - wrc.1).max(1) as f32 / bh as f32,
                ],
                _ => [0.0, 0.0, 1.0, 1.0],
            }
        };

        let theme = self.config.glass_theme;
        let tint_rgb = theme.rgb(self.config.glass_custom_hue);
        let tint_amount = match theme {
            GlassTheme::Adaptive => self.config.glass_tint * 0.25,
            GlassTheme::Aurora => self.config.glass_tint.max(0.45),
            _ => self.config.glass_tint,
        };
        let uniforms = GlassUniforms {
            rect: pill,
            radius: 30.0_f32.min(pill.width().min(pill.height()) * 0.48),
            opacity: self.opacity,
            time: self.app_start.elapsed().as_secs_f32(),
            cursor_local,
            cursor_active,
            accent_rgb,
            accent_strength,
            ripple_origin,
            ripple_progress,
            snapped_center: if self.drag_snapped_center { 1.0 } else { 0.0 },
            backdrop_subrect,
            tint_rgb,
            tint_amount,
            frost: self.config.glass_frost,
            is_light: if theme == GlassTheme::Frost { 1.0 } else { 0.0 },
            aurora: if theme == GlassTheme::Aurora { 1.0 } else { 0.0 },
        };

        let renderer = Arc::clone(&self.glass_renderer);
        let backdrop = Arc::clone(&self.backdrop_slot);
        let cb = PaintCallback {
            rect: Rect::from_min_max(Pos2::ZERO, Pos2::new(vp_w, vp_h)),
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                if let Ok(mut guard) = renderer.lock() {
                    if let Some(ref mut r) = *guard {
                        r.paint(painter.gl(), &info, &uniforms, &backdrop);
                    }
                }
            })),
        };
        ui.painter().add(cb);
    }

    fn draw_pill(&mut self, ctx: &Context, ui: &mut egui::Ui, dt: f32) -> bool {
        let mut needs_anim = false;
        if self.opacity <= 0.005 {
            return false;
        }
        let pill = self.current_pill_rect();
        let alpha = (self.opacity * 255.0).round() as u8;
        let vertical = is_vertical_edge(self.dock_edge);

        let local_ptr = ui.input(|i| i.pointer.hover_pos()).or_else(|| {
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
        if has_shader {
            self.paint_liquid_glass_shader(ui, pill, local_ptr);
        } else {
            ui.painter().rect_filled(
                pill,
                CornerRadius::same(28),
                Color32::from_rgba_unmultiplied(16, 20, 34, (195.0 * self.opacity) as u8),
            );
        }

        let menu_open = self.entry_menu.is_some() || self.dock_menu_pos.is_some();
        if self.is_open && !self.dragging_anchor {
            let bg_resp = ui.interact(pill, ui.id().with("pill_bg"), Sense::click_and_drag());
            if bg_resp.secondary_clicked() {
                // Right-click again on dock background smoothly toggles the menu closed!
                if self.dock_menu_pos.is_some() && !self.dock_menu_closing {
                    self.dock_menu_closing = true;
                } else {
                    self.entry_menu = None;
                    self.entry_menu_closing = false;
                    self.dock_menu_pos = local_ptr.or(Some(pill.center()));
                    self.dock_menu_just_opened = true;
                    self.dock_menu_glass_mode = false;
                    self.dock_menu_collections_mode = false;
                    self.dock_menu_sgdb_mode = false;
                    self.dock_menu_closing = false;
                    self.dock_menu_anim = 0.0;
                }
                ctx.request_repaint();
            }
            if !menu_open {
                self.handle_drag_reposition(ctx, &bg_resp);
            }
        } else if self.dragging_anchor {
            let bg_resp = ui.interact(pill, ui.id().with("pill_bg"), Sense::click_and_drag());
            self.handle_drag_reposition(ctx, &bg_resp);
        }

        // Launching neon pulse view
        if let Some(ref info) = self.launching {
            if self.width > 120.0 && self.height > 56.0 {
                let painter = ui.painter();
                let elapsed = info.started.elapsed().as_secs_f32();
                let progress = (elapsed / LAUNCH_PULSE_SECS).clamp(0.0, 1.0);
                let text = format!("Launching\n{}", info.title);
                let flat_text = format!("Launching {}...", info.title);
                let pulse = (elapsed * 6.0).sin() * 0.5 + 0.5;
                if vertical {
                    painter.circle_filled(
                        Pos2::new(pill.center().x, pill.min.y + 20.0),
                        4.5 + pulse * 1.5,
                        Color32::from_rgba_unmultiplied(info.accent.r(), info.accent.g(), info.accent.b(), alpha),
                    );
                    painter.text(
                        Pos2::new(pill.center().x, pill.center().y + 6.0),
                        Align2::CENTER_CENTER,
                        text,
                        FontId::proportional(13.0),
                        Color32::from_rgba_unmultiplied(245, 248, 255, alpha),
                    );
                } else {
                    painter.circle_filled(
                        Pos2::new(pill.min.x + 28.0, pill.center().y - 3.0),
                        4.5 + pulse * 1.5,
                        Color32::from_rgba_unmultiplied(info.accent.r(), info.accent.g(), info.accent.b(), alpha),
                    );
                    painter.text(
                        Pos2::new(pill.center().x + 8.0, pill.center().y - 3.0),
                        Align2::CENTER_CENTER,
                        flat_text,
                        FontId::proportional(14.0),
                        Color32::from_rgba_unmultiplied(245, 248, 255, alpha),
                    );
                }
                let bar_w = (pill.width() - 48.0).max(20.0);
                let track = Rect::from_min_size(Pos2::new(pill.min.x + 24.0, pill.max.y - 12.0), Vec2::new(bar_w, 2.5));
                let bar = Rect::from_min_size(Pos2::new(pill.min.x + 24.0, pill.max.y - 12.0), Vec2::new(bar_w * progress, 2.5));
                painter.rect_filled(track, CornerRadius::same(2), Color32::from_rgba_unmultiplied(255, 255, 255, (38.0 * self.opacity) as u8));
                painter.rect_filled(bar, CornerRadius::same(2), Color32::from_rgba_unmultiplied(info.accent.r(), info.accent.g(), info.accent.b(), alpha));
                return true;
            }
        }

        if !self.is_open || (vertical && self.height < 130.0) || (!vertical && self.width < 180.0) {
            return needs_anim;
        }

        if self.open_anim_start.elapsed().as_secs_f32() < 0.85 {
            needs_anim = true;
        }
        // Throttle Aurora shimmer to ~8 fps instead of spinning 60 fps forever (~8x less GPU!)
        if self.config.glass_theme == GlassTheme::Aurora && self.is_open && self.opacity > 0.02 {
            ctx.request_repaint_after(Duration::from_millis(125));
        }

        let games = self.visible_games();
        let launchers: Vec<GameEntry> = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Launcher)
            .cloned()
            .collect();

        if games.is_empty() && launchers.is_empty() {
            let hk_str = self.config.hotkey.display();
            let msg = if vertical {
                "+"
            } else if self.hotkey_warning {
                return {
                    let msg_w = format!("{hk_str} busy  |  Click or right-click to add a game");
                    let empty_resp = ui.interact(pill, ui.id().with("empty_add"), Sense::click());
                    ui.painter().text(
                        pill.center(),
                        Align2::CENTER_CENTER,
                        msg_w,
                        FontId::proportional(13.0),
                        Color32::from_rgba_unmultiplied(235, 242, 255, alpha),
                    );
                    if empty_resp.clicked() && !menu_open {
                        self.pending_browse = true;
                    } else if empty_resp.secondary_clicked() {
                        self.dock_menu_pos = local_ptr.or(Some(pill.center()));
                        self.dock_menu_just_opened = true;
                        ctx.request_repaint();
                    }
                    needs_anim
                };
            } else {
                return {
                    let msg_w = format!("+  Click to browse or drop .exe / .lnk / .url   |   {hk_str} toggle");
                    let empty_resp = ui.interact(pill, ui.id().with("empty_add"), Sense::click());
                    ui.painter().text(
                        pill.center(),
                        Align2::CENTER_CENTER,
                        msg_w,
                        FontId::proportional(13.0),
                        Color32::from_rgba_unmultiplied(235, 242, 255, alpha),
                    );
                    if empty_resp.clicked() && !menu_open {
                        self.pending_browse = true;
                    } else if empty_resp.secondary_clicked() {
                        self.dock_menu_pos = local_ptr.or(Some(pill.center()));
                        self.dock_menu_just_opened = true;
                        ctx.request_repaint();
                    }
                    needs_anim
                };
            };
            let empty_resp = ui.interact(pill, ui.id().with("empty_add"), Sense::click());
            ui.painter().text(
                pill.center(),
                Align2::CENTER_CENTER,
                msg,
                FontId::proportional(if vertical { 24.0 } else { 13.0 }),
                Color32::from_rgba_unmultiplied(235, 242, 255, alpha),
            );
            if empty_resp.clicked() && !menu_open {
                self.pending_browse = true;
            } else if empty_resp.secondary_clicked() {
                self.dock_menu_pos = local_ptr.or(Some(pill.center()));
                self.dock_menu_just_opened = true;
                ctx.request_repaint();
            }
            return needs_anim;
        }

        let g_len = if games.is_empty() {
            34.0
        } else {
            games.len() as f32 * ICON_STEP
        };
        let l_len = launchers.len() as f32 * ICON_STEP;
        let div_len = if launchers.is_empty() { 0.0 } else { DIVIDER_SPAN };
        let show_roulette = games.len() >= 2;
        let roulette_len = if show_roulette { ACTION_BTN_SPAN } else { 0.0 };
        let total_span = g_len + div_len + l_len + roulette_len + ACTION_BTN_SPAN;

        // Smooth mouse-wheel scroll overflow for 20+ games!
        let inner_avail = (if vertical { pill.height() } else { pill.width() } - 28.0).max(60.0);
        let max_scroll = (total_span - inner_avail).max(0.0);
        if max_scroll > 1.0 && !menu_open {
            if let Some(p) = local_ptr {
                if pill.expand(12.0).contains(p) {
                    let sd = ui.input(|i| i.smooth_scroll_delta);
                    let delta = if sd.y.abs() >= sd.x.abs() { sd.y } else { sd.x };
                    if delta.abs() > 0.1 {
                        self.scroll_target = (self.scroll_target - delta * 1.4).clamp(0.0, max_scroll);
                        needs_anim = true;
                    }
                }
            }
        }
        self.scroll_target = self.scroll_target.clamp(0.0, max_scroll);
        let s_diff = self.scroll_target - self.scroll_offset;
        if s_diff.abs() > 0.4 {
            self.scroll_offset += s_diff * (dt * 14.0).clamp(0.0, 1.0);
            needs_anim = true;
        } else {
            self.scroll_offset = self.scroll_target;
        }

        let mut cursor = if max_scroll > 1.0 {
            (if vertical { pill.min.y } else { pill.min.x }) + 14.0 - self.scroll_offset
        } else if vertical {
            pill.center().y - total_span * 0.5
        } else {
            pill.center().x - total_span * 0.5
        };
        let fixed_axis = if vertical { pill.center().x } else { pill.center().y };
        let open_elapsed = self.open_anim_start.elapsed().as_secs_f32();
        let crown_id = self.most_played_game_id();
        let roulette_highlight_id = self
            .roulette
            .as_ref()
            .and_then(|r| r.game_ids.get(r.display_idx).cloned());

        let mut clicked_launch: Option<(String, Pos2)> = None;
        let mut open_entry_menu: Option<(String, Pos2, String)> = None;
        let mut hovered_aura: Option<[f32; 3]> = None;
        let mut slot_index: usize = 0;

        // Subtle glass scroll-overflow indicators when more icons exist off-screen
        if max_scroll > 1.0 {
            let ind_col = Color32::from_rgba_unmultiplied(210, 232, 255, (155.0 * self.opacity) as u8);
            if self.scroll_offset > 4.0 {
                let pt = if vertical {
                    Pos2::new(pill.center().x, pill.min.y + 8.0)
                } else {
                    Pos2::new(pill.min.x + 8.0, pill.center().y)
                };
                ui.painter().circle_filled(pt, 2.6, ind_col);
            }
            if self.scroll_offset < max_scroll - 4.0 {
                let pt = if vertical {
                    Pos2::new(pill.center().x, pill.max.y - 8.0)
                } else {
                    Pos2::new(pill.max.x - 8.0, pill.center().y)
                };
                ui.painter().circle_filled(pt, 2.6, ind_col);
            }
        }

        let clip_rect = if vertical {
            Rect::from_min_max(
                Pos2::new(0.0, pill.min.y + 6.0),
                Pos2::new(self.vp_size().0, pill.max.y - 6.0),
            )
        } else {
            Rect::from_min_max(
                Pos2::new(pill.min.x + 6.0, 0.0),
                Pos2::new(pill.max.x - 6.0, self.vp_size().1),
            )
        };
        let _clip_guard_used = max_scroll > 1.0;
        let prev_clip = ui.clip_rect();
        if _clip_guard_used {
            ui.set_clip_rect(clip_rect);
        }

        if games.is_empty() {
            cursor += 34.0;
        } else {
            for entry in &games {
                let (cx, cy) = if vertical {
                    (fixed_axis, cursor + ICON_STEP * 0.5)
                } else {
                    (cursor + ICON_STEP * 0.5, fixed_axis)
                };
                let is_crowned = crown_id.as_deref() == Some(entry.id.as_str());
                let is_r_pick = roulette_highlight_id.as_deref() == Some(entry.id.as_str())
                    || self.gamepad_selected_idx == Some(slot_index);
                let (m, c, r, hov) = self.draw_icon_slot(
                    ui,
                    entry,
                    slot_index,
                    open_elapsed,
                    cx,
                    cy,
                    pill,
                    local_ptr,
                    dt,
                    is_crowned,
                    is_r_pick,
                );
                needs_anim |= m;
                if hov || is_r_pick {
                    hovered_aura = Some([
                        f32::from(entry.accent_rgb[0]) / 255.0,
                        f32::from(entry.accent_rgb[1]) / 255.0,
                        f32::from(entry.accent_rgb[2]) / 255.0,
                    ]);
                }
                if c {
                    clicked_launch = Some((entry.id.clone(), Pos2::new(cx, cy)));
                }
                if r {
                    self.dock_menu_pos = None;
                    open_entry_menu = Some((entry.id.clone(), Pos2::new(cx, cy), entry.title.clone()));
                }
                cursor += ICON_STEP;
                slot_index += 1;
            }
        }

        if !launchers.is_empty() {
            let d = cursor + div_len * 0.5;
            if vertical {
                ui.painter().line_segment(
                    [Pos2::new(pill.min.x + 18.0, d), Pos2::new(pill.max.x - 18.0, d)],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, (64.0 * self.opacity) as u8)),
                );
            } else {
                ui.painter().line_segment(
                    [Pos2::new(d, pill.min.y + 18.0), Pos2::new(d, pill.max.y - 18.0)],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, (64.0 * self.opacity) as u8)),
                );
            }
            cursor += div_len;

            for entry in &launchers {
                let (cx, cy) = if vertical {
                    (fixed_axis, cursor + ICON_STEP * 0.5)
                } else {
                    (cursor + ICON_STEP * 0.5, fixed_axis)
                };
                let (m, c, r, hov) = self.draw_icon_slot(
                    ui,
                    entry,
                    slot_index,
                    open_elapsed,
                    cx,
                    cy,
                    pill,
                    local_ptr,
                    dt,
                    false,
                    false,
                );
                needs_anim |= m;
                if hov {
                    hovered_aura = Some([
                        f32::from(entry.accent_rgb[0]) / 255.0,
                        f32::from(entry.accent_rgb[1]) / 255.0,
                        f32::from(entry.accent_rgb[2]) / 255.0,
                    ]);
                }
                if c {
                    clicked_launch = Some((entry.id.clone(), Pos2::new(cx, cy)));
                }
                if r {
                    self.dock_menu_pos = None;
                    open_entry_menu = Some((entry.id.clone(), Pos2::new(cx, cy), entry.title.clone()));
                }
                cursor += ICON_STEP;
                slot_index += 1;
            }
        }

        // Vector-drawn 4-point Prism Star Game Roulette button (zero tofu glyphs!)
        if show_roulette {
            let center = if vertical {
                Pos2::new(fixed_axis, cursor + ACTION_BTN_SPAN * 0.5)
            } else {
                Pos2::new(cursor + ACTION_BTN_SPAN * 0.5, fixed_axis)
            };
            let resp = ui.interact(Rect::from_center_size(center, Vec2::splat(36.0)), ui.id().with("roulette_btn"), Sense::click());
            let hov = resp.hovered();
            let spinning = self.roulette.is_some();
            let btn_r = if resp.is_pointer_button_down_on() {
                13.0
            } else if hov || spinning {
                15.5
            } else {
                14.0
            };
            ui.painter().circle_filled(
                center,
                btn_r,
                Color32::from_rgba_unmultiplied(
                    if spinning { 90 } else { 255 },
                    if spinning { 190 } else { 255 },
                    255,
                    ((if hov || spinning { 68.0 } else { 28.0 }) * self.opacity) as u8,
                ),
            );
            ui.painter().circle_stroke(
                center,
                btn_r,
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(
                        210,
                        230,
                        255,
                        ((if hov || spinning { 150.0 } else { 58.0 }) * self.opacity) as u8,
                    ),
                ),
            );
            let spin_angle = if spinning {
                self.roulette
                    .as_ref()
                    .filter(|r| !r.landed)
                    .map(|r| r.started.elapsed().as_secs_f32() * 9.0)
                    .unwrap_or(0.0)
            } else if hov {
                0.32
            } else {
                0.0
            };
            let star_col = if spinning {
                Color32::from_rgba_unmultiplied(250, 224, 96, alpha)
            } else {
                Color32::from_rgba_unmultiplied(238, 246, 255, alpha)
            };
            draw_prism_star(ui.painter(), center, 7.6, spin_angle, star_col);
            if hov && !menu_open {
                self.draw_inward_label(ui.painter(), center, pill, "Surprise Me (Random Game)");
            }
            if resp.clicked() && !menu_open {
                self.start_roulette();
                needs_anim = true;
            }
            cursor += ACTION_BTN_SPAN;
        }

        // Vector-drawn '+' browse & add button (crisp at every DPI!)
        let add_center = if vertical {
            Pos2::new(fixed_axis, cursor + ACTION_BTN_SPAN * 0.5)
        } else {
            Pos2::new(cursor + ACTION_BTN_SPAN * 0.5, fixed_axis)
        };
        let add_resp = ui.interact(Rect::from_center_size(add_center, Vec2::splat(36.0)), ui.id().with("quick_add_btn"), Sense::click());
        let add_hover = add_resp.hovered();
        let add_r = if add_resp.is_pointer_button_down_on() {
            13.0
        } else if add_hover {
            15.5
        } else {
            14.0
        };
        ui.painter().circle_filled(
            add_center,
            add_r,
            Color32::from_rgba_unmultiplied(255, 255, 255, ((if add_hover { 62.0 } else { 26.0 }) * self.opacity) as u8),
        );
        ui.painter().circle_stroke(
            add_center,
            add_r,
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, ((if add_hover { 120.0 } else { 52.0 }) * self.opacity) as u8)),
        );
        let plus_col = Color32::from_rgba_unmultiplied(245, 248, 255, alpha);
        let arm = 5.4;
        ui.painter().line_segment(
            [Pos2::new(add_center.x - arm, add_center.y), Pos2::new(add_center.x + arm, add_center.y)],
            Stroke::new(1.9_f32, plus_col),
        );
        ui.painter().line_segment(
            [Pos2::new(add_center.x, add_center.y - arm), Pos2::new(add_center.x, add_center.y + arm)],
            Stroke::new(1.9_f32, plus_col),
        );
        if add_hover && !menu_open {
            self.draw_inward_label(ui.painter(), add_center, pill, "Add Game / Launcher");
        }
        if add_resp.clicked() && !menu_open {
            self.pending_browse = true;
        } else if add_resp.secondary_clicked() {
            self.dock_menu_pos = local_ptr.or(Some(add_center));
            self.dock_menu_just_opened = true;
            ctx.request_repaint();
        }

        if _clip_guard_used {
            ui.set_clip_rect(prev_clip);
        }

        // Update Adaptive Prism Aura target smoothly
        if let Some(rgb) = hovered_aura {
            self.aura_target_rgb = rgb;
            self.aura_target_str = if self.roulette.is_some() { 0.85 } else { 0.44 };
        } else {
            self.aura_target_str = 0.0;
        }

        if let Some((id, origin)) = clicked_launch {
            if !menu_open {
                self.launch_game(&id, origin);
            }
        }
        if let Some((id, pos, title)) = open_entry_menu {
            // Right-clicking the SAME icon again smoothly closes its menu; a different icon switches to it!
            let same_open = self
                .entry_menu
                .as_ref()
                .map(|m| m.entry_id == id && !self.entry_menu_closing)
                .unwrap_or(false);
            if same_open {
                self.entry_menu_closing = true;
            } else {
                self.dock_menu_pos = None;
                self.dock_menu_closing = false;
                self.entry_menu_closing = false;
                self.entry_menu_anim = 0.0;
                self.entry_menu = Some(EntryMenuState {
                    entry_id: id,
                    pos,
                    mode: MenuMode::Main,
                    input_buf: title,
                    just_entered_edit: false,
                    just_opened: true,
                });
            }
            ctx.request_repaint();
        }

        needs_anim
    }

    fn draw_inward_label(&self, painter: &egui::Painter, slot: Pos2, pill: Rect, text: &str) {
        let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(12.0), Color32::WHITE);
        let box_size = galley.size() + Vec2::new(22.0, 12.0);
        let bg = self.inward_tooltip_rect(slot, pill, box_size);
        painter.rect_filled(bg, CornerRadius::same(10), Color32::from_rgba_unmultiplied(15, 20, 34, (216.0 * self.opacity) as u8));
        painter.rect_stroke(bg, CornerRadius::same(10), Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, (72.0 * self.opacity) as u8)), StrokeKind::Inside);
        painter.galley(bg.center() - galley.size() * 0.5, galley, Color32::WHITE);
    }

    fn inward_tooltip_rect(&self, slot: Pos2, pill: Rect, box_size: Vec2) -> Rect {
        let (vp_w, vp_h) = self.vp_size();
        match self.dock_edge {
            DockEdge::Bottom => {
                let cx = slot.x.clamp(box_size.x * 0.5 + 12.0, vp_w - box_size.x * 0.5 - 12.0);
                Rect::from_center_size(Pos2::new(cx, pill.min.y - 12.0 - box_size.y * 0.5), box_size)
            }
            DockEdge::Left => {
                let cy = slot.y.clamp(box_size.y * 0.5 + 12.0, vp_h - box_size.y * 0.5 - 12.0);
                Rect::from_center_size(Pos2::new(pill.max.x + 12.0 + box_size.x * 0.5, cy), box_size)
            }
            DockEdge::Right => {
                let cy = slot.y.clamp(box_size.y * 0.5 + 12.0, vp_h - box_size.y * 0.5 - 12.0);
                Rect::from_center_size(Pos2::new(pill.min.x - 12.0 - box_size.x * 0.5, cy), box_size)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_icon_slot(
        &mut self,
        ui: &mut egui::Ui,
        entry: &GameEntry,
        slot_index: usize,
        open_elapsed: f32,
        cx: f32,
        cy: f32,
        pill: Rect,
        ptr: Option<Pos2>,
        dt: f32,
        is_crowned: bool,
        is_roulette_pick: bool,
    ) -> (bool, bool, bool, bool) {
        let stagger_t = ((open_elapsed - slot_index as f32 * 0.028) / 0.24).clamp(0.0, 1.0);
        let entrance = ease_out_back(stagger_t).clamp(0.0, 1.15);
        let slot_alpha = (self.opacity * stagger_t.clamp(0.0, 1.0) * 255.0).round() as u8;

        let slide_off = (1.0 - entrance) * 14.0;
        let base_center = match self.dock_edge {
            DockEdge::Bottom => Pos2::new(cx, cy + slide_off),
            DockEdge::Left => Pos2::new(cx - slide_off, cy),
            DockEdge::Right => Pos2::new(cx + slide_off, cy),
        };

        let hit_size = if is_vertical_edge(self.dock_edge) {
            Vec2::new(PILL_THICKNESS - 10.0, ICON_STEP - 4.0)
        } else {
            Vec2::new(ICON_STEP - 4.0, PILL_THICKNESS - 10.0)
        };
        let resp = ui.interact(Rect::from_center_size(Pos2::new(cx, cy), hit_size), ui.id().with(&entry.id), Sense::click());

        let dist = ptr
            .map(|p| {
                if is_vertical_edge(self.dock_edge) {
                    (p.y - cy).abs().hypot((p.x - cx).abs() * 0.7)
                } else {
                    (p.x - cx).abs().hypot((p.y - cy).abs() * 0.7)
                }
            })
            .unwrap_or(999.0);
        let mut hover_mag = if dist < 96.0 {
            1.0 + 0.36 * (1.0 - dist / 96.0).powi(2)
        } else {
            1.0
        };
        if is_roulette_pick {
            hover_mag = hover_mag.max(1.28);
        }
        let target_scale = if resp.is_pointer_button_down_on() {
            hover_mag * 0.85
        } else {
            hover_mag
        };

        let (scale, vel) = self.icon_scales.entry(entry.id.clone()).or_insert((1.0, 0.0));
        let moving = spring_step(scale, vel, target_scale, 340.0, 21.0, dt);
        let s = *scale * entrance.max(0.6);

        let size = ICON_BASE * s;
        let lift = (s - 1.0).max(0.0) * 18.0;
        let icon_center = match self.dock_edge {
            DockEdge::Bottom => Pos2::new(base_center.x, base_center.y - lift * 0.38),
            DockEdge::Left => Pos2::new(base_center.x + lift * 0.38, base_center.y),
            DockEdge::Right => Pos2::new(base_center.x - lift * 0.38, base_center.y),
        };
        let icon_rect = Rect::from_center_size(icon_center, Vec2::splat(size));

        let is_running = self.running_ids_cache.contains(&entry.id);
        let painter = ui.painter();

        if s > 1.04 || is_roulette_pick {
            let glow_a = (((s - 1.0) / 0.36).clamp(0.0, 1.0) * 95.0 * self.opacity) as u8;
            let accent = Color32::from_rgba_unmultiplied(entry.accent_rgb[0], entry.accent_rgb[1], entry.accent_rgb[2], glow_a);
            painter.circle_filled(icon_rect.center(), size * 0.58, accent);
        }

        if is_running {
            painter.circle_stroke(
                icon_rect.center(),
                size * 0.54,
                Stroke::new(1.8_f32, Color32::from_rgba_unmultiplied(52, 211, 153, (175.0 * self.opacity) as u8)),
            );
        }

        if is_roulette_pick {
            painter.rect_stroke(
                icon_rect.expand(3.0),
                CornerRadius::same(12),
                Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, slot_alpha)),
                StrokeKind::Outside,
            );
        }

        if let Some(tex) = self.textures.get(&entry.id) {
            painter.image(
                tex.id(),
                icon_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::from_rgba_unmultiplied(255, 255, 255, slot_alpha),
            );
        }

        // Golden Playtime Crown diamond on the user's #1 most-played game!
        if is_crowned {
            let cp = Pos2::new(icon_rect.center().x, icon_rect.min.y - 4.0);
            let pts = vec![
                Pos2::new(cp.x, cp.y - 3.6),
                Pos2::new(cp.x + 3.6, cp.y),
                Pos2::new(cp.x, cp.y + 3.6),
                Pos2::new(cp.x - 3.6, cp.y),
            ];
            painter.add(egui::Shape::convex_polygon(
                pts,
                Color32::from_rgba_unmultiplied(250, 204, 21, slot_alpha),
                Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(120, 70, 0, slot_alpha)),
            ));
        }

        // Emerald live dot anchored to outer edge
        if is_running {
            let dot_pos = match self.dock_edge {
                DockEdge::Bottom => Pos2::new(cx, pill.max.y - 7.5),
                DockEdge::Left => Pos2::new(pill.min.x + 7.5, cy),
                DockEdge::Right => Pos2::new(pill.max.x - 7.5, cy),
            };
            painter.circle_filled(dot_pos, 3.0, Color32::from_rgba_unmultiplied(52, 211, 153, slot_alpha));
        }

        let show_roulette_tip = is_roulette_pick
            && self.roulette.as_ref().map(|r| r.landed).unwrap_or(false)
            && self.entry_menu.is_none()
            && self.dock_menu_pos.is_none();

        if (resp.hovered() || show_roulette_tip) && self.entry_menu.is_none() && self.dock_menu_pos.is_none() {
            if resp.hovered() && ui.input(|i| i.key_pressed(egui::Key::F2)) {
                self.entry_menu = Some(EntryMenuState {
                    entry_id: entry.id.clone(),
                    pos: Pos2::new(cx, cy),
                    mode: MenuMode::Rename,
                    input_buf: entry.title.clone(),
                    just_entered_edit: true,
                    just_opened: true,
                });
                ui.ctx().request_repaint();
            }

            let title_text = if show_roulette_tip {
                format!("Tonight's Pick: {}", entry.title)
            } else {
                entry.title.clone()
            };
            let title_galley = painter.layout_no_wrap(title_text, FontId::proportional(12.5), Color32::WHITE);

            let sub_text = if show_roulette_tip {
                "Click to launch now".to_string()
            } else if is_running {
                let elapsed_sess = self
                    .session_unix_cache
                    .get(&entry.id)
                    .map(|s| now_unix().saturating_sub(*s))
                    .unwrap_or(0);
                format!(
                    "{}  |  Playing {}",
                    format_playtime(entry.total_play_secs),
                    format_session_timer(elapsed_sess)
                )
            } else if entry.category == EntryCategory::Game || entry.total_play_secs > 0 {
                let tag_part = entry
                    .tag
                    .as_deref()
                    .filter(|t| !t.trim().is_empty())
                    .map(|t| format!("  |  {t}"))
                    .unwrap_or_default();
                format!(
                    "{}  |  {}{}",
                    format_playtime(entry.total_play_secs),
                    format_last_played(entry.last_played_unix, false),
                    tag_part
                )
            } else {
                "Launcher".to_string()
            };
            let sub_color = if show_roulette_tip {
                Color32::from_rgb(250, 204, 21)
            } else if is_running {
                Color32::from_rgb(52, 211, 153)
            } else {
                Color32::from_rgb(190, 206, 234)
            };
            let sub_galley = painter.layout_no_wrap(sub_text, FontId::proportional(11.0), sub_color);

            let box_size = Vec2::new(
                title_galley.size().x.max(sub_galley.size().x) + 24.0,
                title_galley.size().y + sub_galley.size().y + 14.0,
            );
            let bg = self.inward_tooltip_rect(Pos2::new(cx, cy), pill, box_size);

            painter.rect_filled(bg.translate(Vec2::new(0.0, 2.0)).expand(2.5), CornerRadius::same(12), Color32::from_rgba_unmultiplied(4, 6, 14, (36.0 * self.opacity) as u8));
            painter.rect_filled(bg, CornerRadius::same(11), Color32::from_rgba_unmultiplied(15, 20, 34, (216.0 * self.opacity) as u8));
            painter.rect_stroke(
                bg,
                CornerRadius::same(11),
                Stroke::new(
                    1.0_f32,
                    if show_roulette_tip {
                        Color32::from_rgba_unmultiplied(250, 204, 21, (140.0 * self.opacity) as u8)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, (72.0 * self.opacity) as u8)
                    },
                ),
                StrokeKind::Inside,
            );
            painter.galley(Pos2::new(bg.center().x - title_galley.size().x * 0.5, bg.min.y + 6.0), title_galley, Color32::WHITE);
            painter.galley(Pos2::new(bg.center().x - sub_galley.size().x * 0.5, bg.max.y - sub_galley.size().y - 6.0), sub_galley, sub_color);
        }

        (moving || stagger_t < 1.0, resp.clicked(), resp.secondary_clicked(), resp.hovered())
    }

    fn menu_anchor(&self, slot: Pos2) -> (Align2, Pos2) {
        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        match self.dock_edge {
            DockEdge::Bottom => {
                (Align2::CENTER_BOTTOM, Pos2::new(slot.x.clamp(138.0, vp_w - 138.0), (pill.min.y - 10.0).clamp(24.0, vp_h - 24.0)))
            }
            DockEdge::Left => {
                (Align2::LEFT_CENTER, Pos2::new(pill.max.x + 10.0, slot.y.clamp(215.0, vp_h - 215.0)))
            }
            DockEdge::Right => {
                (Align2::RIGHT_CENTER, Pos2::new(pill.min.x - 10.0, slot.y.clamp(215.0, vp_h - 215.0)))
            }
        }
    }

    fn menu_slide_offset(&self, t: f32) -> Vec2 {
        let dist = (1.0 - t) * 14.0;
        match self.dock_edge {
            DockEdge::Bottom => Vec2::new(0.0, dist),
            DockEdge::Left => Vec2::new(-dist, 0.0),
            DockEdge::Right => Vec2::new(dist, 0.0),
        }
    }

    fn glass_menu_style(&self) -> GlassMenuStyle {
        let time = self.app_start.elapsed().as_secs_f32();
        GlassMenuStyle::from_config(&self.config, time)
    }

    fn draw_dock_menu(&mut self, ctx: &Context) {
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

        let area_resp = egui::Area::new(egui::Id::new("prismdeck_dock_menu"))
            .pivot(pivot)
            .fixed_pos(anchor)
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
                        ui.set_width(244.0);
                        paint_glass_menu_sheen(ui, style.sheen);

                        egui::ScrollArea::vertical()
                            .max_height(max_scroll_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                if self.dock_menu_glass_mode {
                                    if menu_row(ui, "< Back", "", style.muted) {
                                        self.dock_menu_glass_mode = false;
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    glass_divider(ui);
                                    ui.label(
                                        egui::RichText::new("Glass Color & Style")
                                            .strong()
                                            .size(12.5)
                                            .color(style.text),
                                    );
                                    ui.add_space(4.0);

                                    for chunk in GlassTheme::ALL.chunks(3) {
                                        ui.horizontal(|ui| {
                                            for &theme in chunk {
                                                let active = self.config.glass_theme == theme;
                                                if theme_chip(ui, theme, self.config.glass_custom_hue, active, 74.0) {
                                                    new_theme = Some(theme);
                                                    menu_btn_clicked = true;
                                                }
                                            }
                                        });
                                    }

                                    glass_divider(ui);
                                    let mut changed = false;

                                    ui.label(
                                        egui::RichText::new(format!("Custom Hue: {:.0} deg", self.config.glass_custom_hue))
                                            .size(10.5)
                                            .color(style.muted),
                                    );
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut self.config.glass_custom_hue, 0.0..=360.0)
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
                                    ui.label(
                                        egui::RichText::new(format!("Color Tint: {:.0}%", self.config.glass_tint * 100.0))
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
                                    ui.label(
                                        egui::RichText::new(format!("Blur Frost: {:.0}%", self.config.glass_frost * 100.0))
                                            .size(10.5)
                                            .color(style.muted),
                                    );
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut self.config.glass_frost, 0.15..=1.0)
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
                                    if menu_row(ui, "Reset Glass", "Default", style.text) {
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

                                if self.dock_menu_collections_mode {
                                    if menu_row(ui, "< Back", "", style.muted) {
                                        self.dock_menu_collections_mode = false;
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    glass_divider(ui);
                                    ui.label(
                                        egui::RichText::new("Collections / Tabs")
                                            .strong()
                                            .size(12.5)
                                            .color(style.text),
                                    );
                                    ui.label(
                                        egui::RichText::new("Switch with Tab or Ctrl+1..9")
                                            .size(9.8)
                                            .color(style.muted),
                                    );
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_collection_buf)
                                                .hint_text("New collection...")
                                                .desired_width(164.0),
                                        );
                                        if side_chip(ui, "Add", false, 48.0)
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
                                    return;
                                }

                                if self.dock_menu_sgdb_mode {
                                    if menu_row(ui, "< Back", "", style.muted) {
                                        self.dock_menu_sgdb_mode = false;
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    glass_divider(ui);
                                    ui.label(
                                        egui::RichText::new("SteamGridDB API Key")
                                            .strong()
                                            .size(12.5)
                                            .color(style.text),
                                    );
                                    ui.label(
                                        egui::RichText::new("100% offline unless you enter a key & click Fetch Icon")
                                            .size(9.5)
                                            .color(style.muted),
                                    );
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.sgdb_key_buf)
                                            .password(true)
                                            .hint_text("Paste SteamGridDB API key...")
                                            .desired_width(220.0),
                                    );
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        if side_chip(ui, "Save Key", false, 108.0) {
                                            let k = self.sgdb_key_buf.trim().to_string();
                                            self.config.steamgriddb_api_key = if k.is_empty() { None } else { Some(k) };
                                            let _ = save_config(&self.config);
                                            self.dock_menu_sgdb_mode = false;
                                            self.toast = Some(("SteamGridDB key saved".to_string(), Instant::now()));
                                            menu_btn_clicked = true;
                                            ctx.request_repaint();
                                        }
                                        if side_chip(ui, "Clear (Offline)", false, 108.0) {
                                            self.config.steamgriddb_api_key = None;
                                            self.sgdb_key_buf.clear();
                                            let _ = save_config(&self.config);
                                            self.dock_menu_sgdb_mode = false;
                                            self.toast = Some(("SteamGridDB disabled (offline)".to_string(), Instant::now()));
                                            menu_btn_clicked = true;
                                            ctx.request_repaint();
                                        }
                                    });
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
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "v1.3.0  |  {}g / {}l / {}",
                                                games_count,
                                                launchers_count,
                                                format_playtime(total_secs)
                                            ))
                                            .size(10.0)
                                            .color(style.muted),
                                        );
                                    });
                                });
                                glass_divider(ui);

                                if menu_row(ui, "Add Game / Launcher...", "", style.text) {
                                    self.pending_browse = true;
                                    menu_btn_clicked = true;
                                    instant_close = true;
                                    keep_open = false;
                                }
                                if menu_row(ui, "Scan PC for Games...", "All", style.scan_accent) {
                                    self.run_library_scan(ctx);
                                    menu_btn_clicked = true;
                                    instant_close = true;
                                    keep_open = false;
                                }
                                if let Some((last_id, last_title)) = last_played_entry {
                                    if menu_row(
                                        ui,
                                        &format!("Resume {}", truncate_str(&last_title, 20)),
                                        "Last",
                                        style.title_accent,
                                    ) {
                                        self.launch_game(&last_id, self.current_pill_rect().center());
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                }
                                if games_count >= 2
                                    && menu_row(ui, "Surprise Me", "Spin", style.text)
                                {
                                    self.start_roulette();
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }

                                glass_divider(ui);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("Glass Color")
                                            .size(10.0)
                                            .color(style.muted),
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(
                                            egui::RichText::new(self.config.glass_theme.label())
                                                .size(10.0)
                                                .color(style.text),
                                        );
                                    });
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
                                        if color_swatch_dot(ui, theme, self.config.glass_custom_hue, active) {
                                            new_theme = Some(theme);
                                            menu_btn_clicked = true;
                                        }
                                    }
                                });
                                if menu_row(ui, "Glass Style & Blur...", ">", style.text) {
                                    self.dock_menu_glass_mode = true;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                if menu_row(ui, "Manage Collections...", ">", style.text) {
                                    self.dock_menu_collections_mode = true;
                                    menu_btn_clicked = true;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    ctx.request_repaint();
                                }
                                let sgdb_hint = if self
                                    .config
                                    .steamgriddb_api_key
                                    .as_deref()
                                    .map(|k| !k.trim().is_empty())
                                    .unwrap_or(false)
                                {
                                    "Key Set"
                                } else {
                                    "Offline"
                                };
                                if menu_row(ui, "SteamGridDB API Key...", sgdb_hint, style.text) {
                                    self.sgdb_key_buf = self
                                        .config
                                        .steamgriddb_api_key
                                        .clone()
                                        .unwrap_or_default();
                                    self.dock_menu_sgdb_mode = true;
                                    menu_btn_clicked = true;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    ctx.request_repaint();
                                }

                                glass_divider(ui);
                                ui.horizontal(|ui| {
                                    let w = 75.0;
                                    if side_chip(ui, "Left", self.dock_edge == DockEdge::Left, w) {
                                        switch_edge = Some(DockEdge::Left);
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                    if side_chip(ui, "Bottom", self.dock_edge == DockEdge::Bottom, w) {
                                        switch_edge = Some(DockEdge::Bottom);
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                    if side_chip(ui, "Right", self.dock_edge == DockEdge::Right, w) {
                                        switch_edge = Some(DockEdge::Right);
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                });

                                glass_divider(ui);
                                let mut autostart_val = self.autostart_cached;
                                if ui.checkbox(&mut autostart_val, egui::RichText::new("Start with Windows").color(style.text)).changed() {
                                    if set_autostart_enabled(autostart_val).is_ok() {
                                        self.autostart_cached = autostart_val;
                                    }
                                    menu_btn_clicked = true;
                                }
                                let mut uri_val = self.uri_protocol_cached;
                                if ui
                                    .checkbox(
                                        &mut uri_val,
                                        egui::RichText::new("Register prismdeck:// URI").color(style.text),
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
                                                    "Registered prismdeck:// protocol".to_string()
                                                } else {
                                                    "Unregistered prismdeck:// protocol".to_string()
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
                                let mut stream_val = self.config.show_in_streams;
                                if ui.checkbox(&mut stream_val, egui::RichText::new("Appear in Live Streams").color(style.text)).changed() {
                                    self.config.show_in_streams = stream_val;
                                    apply_stream_visibility(self.hwnd_raw.load(Ordering::Relaxed), stream_val);
                                    if let Ok(mut s) = self.shared.lock() {
                                        s.show_in_streams = stream_val;
                                    }
                                    self.capture_backdrop_now();
                                    let _ = save_config(&self.config);
                                    menu_btn_clicked = true;
                                }
                                let blur_hint = if self.config.show_in_streams {
                                    "Live tab blur: PrintWindow (off = live capture)"
                                } else if self.config.capture_backend == CaptureBackend::Wgc {
                                    "Live tab blur: WGC (GPU capture, hidden from streams)"
                                } else {
                                    "Live tab blur: 4fps BitBlt (hidden from streams)"
                                };
                                ui.label(
                                    egui::RichText::new(blur_hint)
                                        .size(9.5)
                                        .color(style.muted),
                                );
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    let w = 115.0;
                                    if side_chip(
                                        ui,
                                        "BitBlt (Default)",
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
                                        "WGC (GPU)",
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
                                        egui::RichText::new("Fullscreen Guard (DND)").color(style.text),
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
                                            egui::RichText::new("  Suppress Hotkey in Fullscreen")
                                                .size(10.8)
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

                                // Customizable Global Hotkey Recorder
                                if self.recording_hotkey {
                                    ui.label(
                                        egui::RichText::new("Press Ctrl/Alt/Shift + Key (Esc cancel)")
                                            .size(10.5)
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
                                                        if modifiers.ctrl || modifiers.alt || modifiers.shift || is_fn {
                                                            captured = Some(HotkeyConfig {
                                                                ctrl: modifiers.ctrl || modifiers.command,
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
                                            format!("Hotkey set to {}", new_hk.display()),
                                            Instant::now(),
                                        ));
                                        menu_btn_clicked = true;
                                    }
                                } else {
                                    let hk_label = format!("Hotkey: {}", self.config.hotkey.display());
                                    let hint_txt = if self.hotkey_warning { "Busy!" } else { "Rebind" };
                                    let hk_col = if self.hotkey_warning {
                                        Color32::from_rgb(248, 113, 113)
                                    } else {
                                        style.text
                                    };
                                    if menu_row(ui, &hk_label, hint_txt, hk_col) {
                                        self.recording_hotkey = true;
                                        menu_btn_clicked = true;
                                        focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                        ctx.request_repaint();
                                    }
                                }

                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    let w = 115.0;
                                    if side_chip(ui, "Export Backup", false, w) {
                                        self.pending_export_backup = true;
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                    if side_chip(ui, "Import Backup", false, w) {
                                        self.pending_import_backup = true;
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                });

                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    let w = 75.0;
                                    if side_chip(ui, "Data", false, w) {
                                        open_data_folder();
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if side_chip(ui, "Updates", false, w) {
                                        open_releases_page();
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if side_chip(ui, "Hide", false, w) {
                                        self.set_open(false, ctx);
                                        menu_btn_clicked = true;
                                        instant_close = true;
                                        keep_open = false;
                                    }
                                });

                                glass_divider(ui);
                                if menu_row(ui, "Quit PrismDeck", "", Color32::from_rgb(248, 113, 113)) {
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
            } else if self.dock_menu_glass_mode {
                self.dock_menu_glass_mode = false;
            } else if self.dock_menu_collections_mode {
                self.dock_menu_collections_mode = false;
            } else if self.dock_menu_sgdb_mode {
                self.dock_menu_sgdb_mode = false;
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
            } else if !self.dock_menu_closing {
                self.dock_menu_closing = true;
                ctx.request_repaint();
            }
        }
    }

    fn draw_entry_menu(&mut self, ctx: &Context) {
        let Some(menu) = self.entry_menu.take() else {
            return;
        };
        let Some(idx) = self.config.entries.iter().position(|e| e.id == menu.entry_id) else {
            return;
        };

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
                                ui.label(
                                    egui::RichText::new(&entry.title)
                                        .strong()
                                        .size(13.0)
                                        .color(Color32::from_rgb(242, 246, 255)),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{}  |  {} launches",
                                        format_playtime(entry.total_play_secs),
                                        entry.launch_count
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
                                        if menu_row(ui, "Force Kill", "Running", Color32::from_rgb(248, 113, 113)) {
                                            let _ = force_kill_by_exe_name(&exe);
                                            menu_btn_clicked = true;
                                            keep_open = false;
                                        }
                                    }
                                } else if menu_row(ui, "Launch", "Click", Color32::from_rgb(125, 211, 252)) {
                                    launch_now_id = Some(entry.id.clone());
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }

                                if menu_row(ui, "Rename Icon...", "F2", Color32::from_rgb(230, 238, 252)) {
                                    menu.mode = MenuMode::Rename;
                                    menu.input_buf = entry.title.clone();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if menu_row(ui, "Open Install Folder", "", Color32::from_rgb(210, 222, 242)) {
                                    if !open_install_folder(entry) {
                                        self.toast = Some(("Install folder not found".to_string(), Instant::now()));
                                    }
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                                if let Some(ref save_d) = entry.save_dir {
                                    if !save_d.trim().is_empty()
                                        && menu_row(ui, "Open Save Folder", "", Color32::from_rgb(210, 222, 242))
                                    {
                                        if !open_folder_path(save_d) {
                                            self.toast = Some(("Save folder not found".to_string(), Instant::now()));
                                        }
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                }
                                if menu_row(ui, "Options", ">", Color32::from_rgb(210, 222, 242)) {
                                    menu.mode = MenuMode::Options;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                glass_divider(ui);
                                if menu_row(ui, "Remove", "", Color32::from_rgb(248, 113, 113)) {
                                    remove_id = Some(entry.id.clone());
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                            }
                            MenuMode::Options => {
                                if menu_row(ui, "< Back", "", Color32::from_rgb(160, 178, 210)) {
                                    menu.mode = MenuMode::Main;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                glass_divider(ui);

                                let toggle_label = match entry.category {
                                    EntryCategory::Game => "Move to Launchers",
                                    EntryCategory::Launcher => "Move to Games",
                                };
                                if menu_row(ui, toggle_label, "", Color32::from_rgb(230, 238, 252)) {
                                    entry.category = match entry.category {
                                        EntryCategory::Game => EntryCategory::Launcher,
                                        EntryCategory::Launcher => EntryCategory::Game,
                                    };
                                    dirty = true;
                                    menu_btn_clicked = true;
                                    keep_open = false;
                                }
                                if menu_row(ui, "Launch Arguments...", "", Color32::from_rgb(220, 230, 246)) {
                                    menu.mode = MenuMode::EditArgs;
                                    menu.input_buf = entry.args.clone();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if menu_row(ui, "Tracked Process (.exe)...", "", Color32::from_rgb(220, 230, 246)) {
                                    menu.mode = MenuMode::EditTrackedExe;
                                    menu.input_buf = entry.tracked_process.clone().unwrap_or_default();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if menu_row(ui, "Genre Tag...", "", Color32::from_rgb(220, 230, 246)) {
                                    menu.mode = MenuMode::EditTag;
                                    menu.input_buf = entry.tag.clone().unwrap_or_default();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                if menu_row(ui, "Save Folder...", "", Color32::from_rgb(220, 230, 246)) {
                                    menu.mode = MenuMode::EditSaveDir;
                                    menu.input_buf = entry.save_dir.clone().unwrap_or_default();
                                    menu.just_entered_edit = true;
                                    menu_btn_clicked = true;
                                    focus_window(hwnd_owner);
                                    ctx.request_repaint();
                                }
                                let sweeper_hint = entry
                                    .auto_close_launcher
                                    .as_deref()
                                    .filter(|s| !s.trim().is_empty())
                                    .unwrap_or("Off");
                                if menu_row(
                                    ui,
                                    "Auto-close Launcher...",
                                    sweeper_hint,
                                    Color32::from_rgb(220, 230, 246),
                                ) {
                                    menu.mode = MenuMode::EditSweeper;
                                    menu.input_buf = entry
                                        .auto_close_launcher
                                        .clone()
                                        .or_else(|| guess_companion_launcher(entry).map(str::to_string))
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
                                    .map(|_| "Set")
                                    .unwrap_or("Off");
                                if menu_row(ui, "Pre-Launch Command...", pre_hint, Color32::from_rgb(220, 230, 246)) {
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
                                    .map(|_| "Set")
                                    .unwrap_or("Off");
                                if menu_row(ui, "Post-Exit Command...", post_hint, Color32::from_rgb(220, 230, 246)) {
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
                                        egui::RichText::new("Auto High Perf Power Plan")
                                            .size(11.3)
                                            .color(Color32::from_rgb(220, 230, 246)),
                                    )
                                    .changed()
                                {
                                    dirty = true;
                                    menu_btn_clicked = true;
                                }
                                let audio_hint = entry
                                    .audio_output_device_name
                                    .as_deref()
                                    .map(|n| truncate_str(n, 14))
                                    .unwrap_or_else(|| "Default".to_string());
                                if menu_row(ui, "Audio Output...", &audio_hint, Color32::from_rgb(220, 230, 246)) {
                                    self.audio_devices_cache = list_audio_output_devices();
                                    menu.mode = MenuMode::EditAudioDevice;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                if let Some(ref api_key) = self.config.steamgriddb_api_key {
                                    if !api_key.trim().is_empty()
                                        && menu_row(
                                            ui,
                                            "Fetch Icon from SteamGridDB",
                                            "Online",
                                            Color32::from_rgb(125, 211, 252),
                                        )
                                    {
                                        let key_c = api_key.clone();
                                        let title_c = entry.title.clone();
                                        let id_c = entry.id.clone();
                                        let slot = Arc::clone(&self.sgdb_fetch_result);
                                        let ctx_bg = ctx.clone();
                                        self.toast = Some((
                                            format!("Fetching icon for {title_c}..."),
                                            Instant::now(),
                                        ));
                                        std::thread::Builder::new()
                                            .name("prismdeck-sgdb".to_string())
                                            .spawn(move || {
                                                let res = steamgriddb::fetch_game_icon(
                                                    &key_c, &title_c, &id_c,
                                                );
                                                if let Ok(mut g) = slot.lock() {
                                                    *g = Some((id_c, res));
                                                }
                                                ctx_bg.request_repaint();
                                            })
                                            .ok();
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                }
                                ui.horizontal(|ui| {
                                    if side_chip(ui, "Custom Icon...", false, 118.0) {
                                        if let Some(icon_file) = browse_icon_file(hwnd_owner) {
                                            if let Some(extracted) = icons::apply_custom_icon(&entry.id, &icon_file) {
                                                entry.accent_rgb = extracted.accent;
                                                let tex = icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
                                                self.textures.insert(entry.id.clone(), tex);
                                                dirty = true;
                                                self.toast = Some((
                                                    format!("Updated icon for {}", entry.title),
                                                    Instant::now(),
                                                ));
                                            }
                                        }
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                    if side_chip(ui, "Reset Icon", false, 90.0) {
                                        let extracted = icons::extract_icon_fresh(entry);
                                        entry.accent_rgb = extracted.accent;
                                        let tex = icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
                                        self.textures.insert(entry.id.clone(), tex);
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        ctx.request_repaint();
                                    }
                                });
                                glass_divider(ui);
                                ui.horizontal(|ui| {
                                    if ui.checkbox(&mut entry.run_as_admin, "Admin").changed() {
                                        dirty = true;
                                        menu_btn_clicked = true;
                                    }
                                    if ui.checkbox(&mut entry.high_priority, "High CPU").changed() {
                                        dirty = true;
                                        menu_btn_clicked = true;
                                    }
                                });
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    let (prev_lbl, next_lbl) = if vertical {
                                        ("Up", "Down")
                                    } else {
                                        ("Move Left", "Move Right")
                                    };
                                    if side_chip(ui, prev_lbl, false, 104.0) {
                                        reorder_dir = Some(-1);
                                        dirty = true;
                                        menu_btn_clicked = true;
                                    }
                                    if side_chip(ui, next_lbl, false, 104.0) {
                                        reorder_dir = Some(1);
                                        dirty = true;
                                        menu_btn_clicked = true;
                                    }
                                });
                                glass_divider(ui);
                                if menu_row(ui, "Reset Playtime...", "", Color32::from_rgb(252, 211, 77)) {
                                    menu.mode = MenuMode::ConfirmReset;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                            }
                            MenuMode::Rename => {
                                ui.label(egui::RichText::new("Rename Icon (Enter to save)").size(11.5).color(Color32::from_gray(205)));
                                let te = ui.add(egui::TextEdit::singleline(&mut menu.input_buf).desired_width(196.0));
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    te.request_focus();
                                    let len = menu.input_buf.chars().count();
                                    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), te.id) {
                                        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                            egui::text::CCursor::new(0),
                                            egui::text::CCursor::new(len),
                                        )));
                                        state.store(ui.ctx(), te.id);
                                    }
                                }
                                ui.horizontal(|ui| {
                                    if ui.button("Save").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                        let t = menu.input_buf.trim();
                                        if !t.is_empty() {
                                            entry.title = t.to_string();
                                            dirty = true;
                                        }
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button("Cancel").clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditArgs => {
                                ui.label(egui::RichText::new("Launch Args (e.g. -dx11 -novid)").size(11.5).color(Color32::from_gray(190)));
                                let te = ui.add(egui::TextEdit::singleline(&mut menu.input_buf).desired_width(196.0));
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button("Save").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                        entry.args = menu.input_buf.trim().to_string();
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button("Cancel").clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditTrackedExe => {
                                ui.label(egui::RichText::new("Process Name (e.g. Cyberpunk2077.exe)").size(11.5).color(Color32::from_gray(190)));
                                let te = ui.add(egui::TextEdit::singleline(&mut menu.input_buf).desired_width(196.0));
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button("Save").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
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
                                    if ui.button("Cancel").clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditTag => {
                                ui.label(egui::RichText::new("Collection / Tag").size(11.5).color(Color32::from_gray(190)));
                                let quick_cols = self.config.collections.clone();
                                if !quick_cols.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        for col in &quick_cols {
                                            let active = entry
                                                .tag
                                                .as_deref()
                                                .map(|t| t.eq_ignore_ascii_case(col))
                                                .unwrap_or(false);
                                            if side_chip(ui, col, active, 96.0) {
                                                entry.tag = if active { None } else { Some(col.clone()) };
                                                dirty = true;
                                                menu_btn_clicked = true;
                                                keep_open = false;
                                            }
                                        }
                                    });
                                    ui.add_space(3.0);
                                }
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut menu.input_buf)
                                        .hint_text("Or custom tag...")
                                        .desired_width(196.0),
                                );
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(self.hwnd_raw.load(Ordering::Relaxed));
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button("Save").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                        let val = menu.input_buf.trim();
                                        entry.tag = if val.is_empty() {
                                            None
                                        } else {
                                            let s = val.to_string();
                                            if !self
                                                .config
                                                .collections
                                                .iter()
                                                .any(|c| c.eq_ignore_ascii_case(&s))
                                            {
                                                self.config.collections.push(s.clone());
                                            }
                                            Some(s)
                                        };
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button("Clear").clicked() {
                                        entry.tag = None;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button("Cancel").clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditSaveDir => {
                                ui.label(egui::RichText::new("Save / Config Folder").size(11.5).color(Color32::from_gray(190)));
                                let te = ui.add(egui::TextEdit::singleline(&mut menu.input_buf).desired_width(204.0));
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button("Browse...").clicked() {
                                        if let Some(folder) = browse_folder(hwnd_owner, "Select Save / Config Folder") {
                                            menu.input_buf = folder.to_string_lossy().to_string();
                                        }
                                        menu_btn_clicked = true;
                                    }
                                    if ui.button("Save").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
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
                                    if ui.button("Cancel").clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditSweeper => {
                                ui.label(
                                    egui::RichText::new("Auto-close Launcher 15s after exit")
                                        .size(11.5)
                                        .color(Color32::from_gray(205)),
                                );
                                ui.label(
                                    egui::RichText::new("e.g. epicgameslauncher.exe, eadesktop.exe, upc.exe")
                                        .size(9.5)
                                        .color(Color32::from_rgb(138, 152, 182)),
                                );
                                let te = ui.add(egui::TextEdit::singleline(&mut menu.input_buf).desired_width(204.0));
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button("Save").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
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
                                    if ui.button("Disable").clicked() {
                                        entry.auto_close_launcher = None;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button("Cancel").clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditPreLaunch => {
                                ui.label(
                                    egui::RichText::new("Pre-Launch Command / Script")
                                        .size(11.5)
                                        .color(Color32::from_gray(205)),
                                );
                                ui.label(
                                    egui::RichText::new("Runs asynchronously via cmd /C before launch")
                                        .size(9.5)
                                        .color(Color32::from_rgb(138, 152, 182)),
                                );
                                let te = ui.add(egui::TextEdit::singleline(&mut menu.input_buf).desired_width(204.0));
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button("Save").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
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
                                    if ui.button("Clear").clicked() {
                                        entry.pre_launch_cmd = None;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button("Cancel").clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditPostExit => {
                                ui.label(
                                    egui::RichText::new("Post-Exit Command / Script")
                                        .size(11.5)
                                        .color(Color32::from_gray(205)),
                                );
                                ui.label(
                                    egui::RichText::new("Runs asynchronously via cmd /C after game exits")
                                        .size(9.5)
                                        .color(Color32::from_rgb(138, 152, 182)),
                                );
                                let te = ui.add(egui::TextEdit::singleline(&mut menu.input_buf).desired_width(204.0));
                                if menu.just_entered_edit {
                                    menu.just_entered_edit = false;
                                    focus_window(hwnd_owner);
                                    te.request_focus();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button("Save").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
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
                                    if ui.button("Clear").clicked() {
                                        entry.post_exit_cmd = None;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button("Cancel").clicked() {
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                });
                            }
                            MenuMode::EditAudioDevice => {
                                if menu_row(ui, "< Back", "", Color32::from_rgb(160, 178, 210)) {
                                    menu.mode = MenuMode::Options;
                                    menu_btn_clicked = true;
                                    ctx.request_repaint();
                                }
                                glass_divider(ui);
                                ui.label(
                                    egui::RichText::new("Per-Game Audio Output")
                                        .strong()
                                        .size(11.5)
                                        .color(Color32::from_rgb(230, 238, 252)),
                                );
                                ui.add_space(2.0);
                                let is_def = entry.audio_output_device_id.is_none();
                                if menu_row(
                                    ui,
                                    "System Default",
                                    if is_def { "Active" } else { "" },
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
                                                &truncate_str(&dev.name, 26),
                                                if active { "Active" } else { "" },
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
                            MenuMode::ConfirmReset => {
                                ui.label(
                                    egui::RichText::new(format!("Reset {} playtime?", entry.title))
                                        .color(Color32::from_rgb(252, 211, 77)),
                                );
                                ui.horizontal(|ui| {
                                    if ui
                                        .button(egui::RichText::new("Confirm Reset").color(Color32::from_rgb(248, 113, 113)))
                                        .clicked()
                                    {
                                        entry.total_play_secs = 0;
                                        entry.last_played_unix = None;
                                        dirty = true;
                                        menu_btn_clicked = true;
                                        keep_open = false;
                                    }
                                    if ui.button("Cancel").clicked() {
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
    fn draw_scan_picker(&mut self, ctx: &Context) {
        let Some(mut items) = self.scan_picker.take() else {
            return;
        };

        let mut keep_open = true;
        let mut import_now = false;
        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));
        let style = self.glass_menu_style();
        let (pivot, anchor) = match self.dock_edge {
            DockEdge::Bottom => (Align2::CENTER_BOTTOM, Pos2::new(vp_w * 0.5, (pill.min.y - 12.0).clamp(24.0, vp_h - 24.0))),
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
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("Found {} Items - Choose to Add", items.len()))
                                    .strong()
                                    .size(13.0)
                                    .color(Color32::from_rgb(236, 244, 255)),
                            );
                        });
                        ui.add_space(4.0);

                        let filter_edit = ui.add(
                            egui::TextEdit::singleline(&mut self.scan_filter)
                                .hint_text("Filter results (e.g. Steam, Hollow, Valorant)...")
                                .desired_width(panel_w - 8.0),
                        );
                        if self.scan_picker_focus {
                            self.scan_picker_focus = false;
                            filter_edit.request_focus();
                        }

                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if side_chip(ui, "Select Visible", false, 92.0) {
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
                            if side_chip(ui, "Clear All", false, 72.0) {
                                for c in &mut items {
                                    c.selected = false;
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(format!("{} selected", selected_count))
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
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let badge = format!(
                                                "{} | {}",
                                                cand.source,
                                                match cand.entry.category {
                                                    EntryCategory::Game => "Game",
                                                    EntryCategory::Launcher => "Launcher",
                                                }
                                            );
                                            ui.label(
                                                egui::RichText::new(badge)
                                                    .size(10.0)
                                                    .color(Color32::from_rgb(138, 154, 188)),
                                            );
                                        });
                                    });
                                }
                            });

                        glass_divider(ui);
                        ui.horizontal(|ui| {
                            let add_label = format!("Add Selected ({})", selected_count);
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
                            if ui.button("Cancel").clicked() {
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
                    continue;
                }
                let mut entry = cand.entry;
                let extracted = icons::load_or_extract_icon(&entry);
                entry.accent_rgb = extracted.accent;
                let tex = icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
                self.textures.insert(entry.id.clone(), tex);
                self.config.entries.push(entry);
                added += 1;
            }
            if added > 0 {
                let _ = save_config(&self.config);
                self.toast = Some((
                    format!("Added {} selected game{}!", added, if added == 1 { "" } else { "s" }),
                    Instant::now(),
                ));
            }
            self.scan_filter.clear();
        } else if keep_open {
            self.scan_picker = Some(items);
        } else {
            self.scan_filter.clear();
        }
    }

    fn draw_auxiliary_strips(&mut self, ctx: &Context) {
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

        let (vp_w, vp_h) = self.vp_size();
        let constrain = Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(vp_w - 8.0, vp_h - 8.0));
        let style = self.glass_menu_style();
        let pill = self.current_pill_rect();
        let is_vert = is_vertical_edge(self.dock_edge);
        let (pivot, base_pos) = match self.dock_edge {
            DockEdge::Bottom => (Align2::CENTER_BOTTOM, Pos2::new(vp_w * 0.5, (pill.min.y - 10.0).max(28.0))),
            DockEdge::Left => (Align2::LEFT_TOP, Pos2::new(pill.max.x + 10.0, pill.min.y)),
            DockEdge::Right => (Align2::RIGHT_TOP, Pos2::new(pill.min.x - 10.0, pill.min.y)),
        };

        let mut next_collection_sel: Option<Option<String>> = None;
        let has_any_game = self
            .config
            .entries
            .iter()
            .any(|e| e.category == EntryCategory::Game);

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
                                        format!("{} match{}  |  Enter to launch", match_count, if match_count == 1 { "" } else { "es" })
                                    } else {
                                        "No matches".to_string()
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

                    // Transient status toast (e.g. Steam / Epic import summary)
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

                    // Active-Session "Now Playing" HUD Strip with safe Force Kill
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
                                        let mute_lbl = if is_muted { "Unmute" } else { "Mute" };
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
                                                    self.toast = Some((format!("Muted {title}"), Instant::now()));
                                                }
                                                Some(false) => {
                                                    self.muted_entry_ids.remove(id);
                                                    self.toast = Some((format!("Unmuted {title}"), Instant::now()));
                                                }
                                                None => {
                                                    let cur = is_exe_muted(exe);
                                                    if cur == Some(true) {
                                                        self.muted_entry_ids.insert(id.clone());
                                                    } else {
                                                        self.toast = Some(("No audio stream active yet".to_string(), Instant::now()));
                                                    }
                                                }
                                            }
                                        }

                                        let confirming = self.confirm_kill_id.as_deref() == Some(id.as_str());
                                        let btn_txt = if confirming { "Confirm?" } else { "Kill" };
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

                    // Quick Collection Tabs (Tab / Shift+Tab / Ctrl+1..9)
                    if !tags.is_empty() && has_any_game {
                        Frame::new()
                            .fill(style.fill)
                            .stroke(Stroke::new(1.0_f32, style.border))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(
                                            self.active_tag.is_none(),
                                            egui::RichText::new("All").size(11.0).color(style.text),
                                        )
                                        .clicked()
                                    {
                                        next_collection_sel = Some(None);
                                    }
                                    for tag in &tags {
                                        let selected = self
                                            .active_tag
                                            .as_deref()
                                            .map(|a| a.eq_ignore_ascii_case(tag))
                                            .unwrap_or(false);
                                        if ui
                                            .selectable_label(
                                                selected,
                                                egui::RichText::new(tag).size(11.0).color(style.text),
                                            )
                                            .clicked()
                                        {
                                            next_collection_sel = Some(if selected {
                                                None
                                            } else {
                                                Some(tag.clone())
                                            });
                                        }
                                    }
                                });
                            });
                    }
                });
            });

        if let Some(sel) = next_collection_sel {
            self.set_active_collection(sel);
        }
    }
}

impl Drop for PrismDeckApp {
    fn drop(&mut self) {
        restore_power_plan_if_active();
        restore_audio_device_if_active();
        self.flush_live_sessions_now();
    }
}

impl eframe::App for PrismDeckApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        restore_power_plan_if_active();
        restore_audio_device_if_active();
        self.flush_live_sessions_now();
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if !self.positioned_hwnd {
            let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
            if hwnd != 0 {
                apply_tool_window_style(hwnd, self.config.show_in_streams);
                self.apply_window_geometry(ctx, true);
                raise_topmost(hwnd, false);
                self.capture_backdrop_now();
                self.positioned_hwnd = true;
            }
        }

        let now = Instant::now();
        let dt = (now - self.last_frame_time).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame_time = now;

        self.drain_shell_and_playtime(ctx);
        self.drain_scan_results(ctx);
        self.drain_gamepad_events(ctx);

        if let Some(cli_target) = self.pending_cli_launch.take() {
            self.launch_by_id_or_title(&cli_target, ctx);
        }

        if self.pending_browse {
            self.pending_browse = false;
            self.open_file_browser(ctx);
        }
        if self.pending_export_backup {
            self.pending_export_backup = false;
            self.export_backup_flow(ctx);
        }
        if self.pending_import_backup {
            self.pending_import_backup = false;
            self.import_backup_flow(ctx);
        }

        if self.pending_quit {
            self.flush_live_sessions_now();
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        // Once completely faded out, truly SW_HIDE the OS window so DWM/OpenGL
        // unmaps the transparent swapchain completely -> literal 0.0% GPU usage!
        if !self.is_open && self.opacity <= 0.015 {
            if !self.window_hidden {
                self.opacity = 0.0;
                self.opacity_vel = 0.0;
                self.width_vel = 0.0;
                self.height_vel = 0.0;
                self.edge_slide_vel = 0.0;
                self.aura_strength = 0.0;
                self.ripple = None;
                self.window_hidden = true;
                hide_window_for_capture(self.hwnd_raw.load(Ordering::Relaxed));
                if let Ok(mut s) = self.shared.lock() {
                    s.interactive_rect_local = None;
                }
            }
            return;
        }

        self.handle_dropped_files(ctx);
        // Raycast-style Instant Type-to-Launch + Collection Tabs (Tab / Ctrl+1..9) + 1..9 quick-launch!
        if self.is_open
            && self.entry_menu.is_none()
            && self.dock_menu_pos.is_none()
            && self.scan_picker.is_none()
            && self.launching.is_none()
        {
            let mut enter_launch = false;
            let mut tab_delta: isize = 0;
            let mut ctrl_num_slot: Option<usize> = None;
            let num_keys = [
                egui::Key::Num1, egui::Key::Num2, egui::Key::Num3,
                egui::Key::Num4, egui::Key::Num5, egui::Key::Num6,
                egui::Key::Num7, egui::Key::Num8, egui::Key::Num9,
            ];
            ctx.input(|i| {
                if i.key_pressed(egui::Key::Tab) {
                    tab_delta = if i.modifiers.shift { -1 } else { 1 };
                }
                if i.modifiers.ctrl || i.modifiers.command {
                    ctrl_num_slot = num_keys.iter().position(|k| i.key_pressed(*k));
                } else {
                    for ev in &i.events {
                        if let egui::Event::Text(txt) = ev {
                            for ch in txt.chars() {
                                if ch.is_ascii_alphabetic() || ch == ' ' || (ch.is_ascii_digit() && !self.search_query.is_empty()) {
                                    if self.search_query.len() < 32 {
                                        self.search_query.push(ch);
                                    }
                                }
                            }
                        }
                    }
                }
                if i.key_pressed(egui::Key::Backspace) {
                    self.search_query.pop();
                }
                if i.key_pressed(egui::Key::Enter) && !self.search_query.trim().is_empty() {
                    enter_launch = true;
                }
            });

            if tab_delta != 0 {
                self.cycle_collection(tab_delta);
            } else if let Some(slot) = ctrl_num_slot {
                if slot == 0 {
                    self.set_active_collection(None);
                } else {
                    let tags = self.unique_tags();
                    if let Some(tag) = tags.get(slot - 1) {
                        self.set_active_collection(Some(tag.clone()));
                    }
                }
            } else if enter_launch {
                let games = self.visible_games();
                if let Some(target) = games.first() {
                    let origin = self.current_pill_rect().center();
                    let id = target.id.clone();
                    self.search_query.clear();
                    self.launch_game(&id, origin);
                }
            } else if self.search_query.is_empty() {
                let pressed_slot = ctx.input(|i| {
                    if i.modifiers.ctrl || i.modifiers.command {
                        None
                    } else {
                        num_keys.iter().position(|k| i.key_pressed(*k))
                    }
                });
                if let Some(slot) = pressed_slot {
                    let games = self.visible_games();
                    if let Some(target) = games.get(slot) {
                        let origin = self.current_pill_rect().center();
                        self.launch_game(&target.id, origin);
                    }
                }
            }
        }
        let state_anim = self.update_toggle_and_roulette(ctx);
        let spring_anim = self.step_springs(dt);

        let mut ui_anim = false;
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                ui_anim = self.draw_pill(ctx, ui, dt);
            });

        // Update menu open / close animations smoothly!
        let mut menu_anim = false;
        if self.dock_menu_pos.is_some() {
            let speed = if self.dock_menu_closing { 7.8 } else { 5.8 };
            let target = if self.dock_menu_closing { 0.0 } else { 1.0 };
            if self.dock_menu_anim < target {
                self.dock_menu_anim = (self.dock_menu_anim + dt * speed).min(target);
                menu_anim = true;
            } else if self.dock_menu_anim > target {
                self.dock_menu_anim = (self.dock_menu_anim - dt * speed).max(target);
                menu_anim = true;
            }
            if self.dock_menu_closing && self.dock_menu_anim <= 0.01 {
                self.dock_menu_pos = None;
                self.dock_menu_closing = false;
                self.dock_menu_glass_mode = false;
                self.dock_menu_collections_mode = false;
                self.dock_menu_sgdb_mode = false;
                self.recording_hotkey = false;
            }
        } else {
            self.dock_menu_anim = 0.0;
            self.dock_menu_closing = false;
        }

        if self.entry_menu.is_some() {
            let speed = if self.entry_menu_closing { 7.8 } else { 5.8 };
            let target = if self.entry_menu_closing { 0.0 } else { 1.0 };
            if self.entry_menu_anim < target {
                self.entry_menu_anim = (self.entry_menu_anim + dt * speed).min(target);
                menu_anim = true;
            } else if self.entry_menu_anim > target {
                self.entry_menu_anim = (self.entry_menu_anim - dt * speed).max(target);
                menu_anim = true;
            }
            if self.entry_menu_closing && self.entry_menu_anim <= 0.01 {
                self.entry_menu = None;
                self.entry_menu_closing = false;
            }
        } else {
            self.entry_menu_anim = 0.0;
            self.entry_menu_closing = false;
        }

        if self.scan_picker.is_some() {
            self.draw_scan_picker(ctx);
        } else if self.entry_menu.is_some() {
            self.draw_entry_menu(ctx);
        } else if self.dock_menu_pos.is_some() {
            self.draw_dock_menu(ctx);
        } else if self.is_open && self.opacity > 0.5 && self.launching.is_none() {
            self.draw_auxiliary_strips(ctx);
        }

        if self.config.glass_theme == GlassTheme::Aurora
            && (self.dock_menu_pos.is_some() || self.entry_menu.is_some())
        {
            ctx.request_repaint_after(Duration::from_millis(125));
        }

        self.sync_passthrough(ctx);

        if state_anim || spring_anim || ui_anim || menu_anim {
            ctx.request_repaint();
        }
    }
}

fn window_top_left_for(
    edge: DockEdge,
    anchor_x: i32,
    anchor_y: i32,
    win_w: i32,
    win_h: i32,
) -> (i32, i32) {
    match edge {
        DockEdge::Bottom => (anchor_x - win_w / 2, anchor_y - win_h),
        DockEdge::Left => (anchor_x, anchor_y - win_h / 2),
        DockEdge::Right => (anchor_x - win_w, anchor_y - win_h / 2),
    }
}

fn poll_tracked_sessions(
    sessions_arc: &Arc<Mutex<Vec<TrackedSession>>>,
    shared_arc: &Arc<Mutex<SharedState>>,
) -> bool {
    let Ok(mut sessions) = sessions_arc.lock() else {
        return false;
    };
    if sessions.is_empty() {
        return false;
    }

    let need_snap = sessions.iter().any(|s| s.tracked_exe.is_some());
    let snap = if need_snap {
        Some(snapshot_running_exes())
    } else {
        None
    };

    let now = Instant::now();
    let mut still_running = Vec::new();
    let mut active_exes = Vec::new();
    let mut running_ids = HashSet::new();
    let mut session_started = HashMap::new();
    let mut deltas: HashMap<String, u64> = HashMap::new();
    let mut ended_ids = Vec::new();
    let mut changed = false;

    for mut sess in sessions.drain(..) {
        let job_alive = sess
            .job
            .as_ref()
            .map(|j| j.active_process_count() > 0)
            .unwrap_or(false);
        let proc_alive = match (&sess.tracked_exe, &snap) {
            (Some(exe), Some(set)) => set.contains(exe),
            _ => false,
        };
        let alive = job_alive || proc_alive;
        if alive {
            sess.seen_process_alive = true;
        }

        let grace_active =
            !sess.seen_process_alive && sess.started_at.elapsed() < Duration::from_secs(25);

        if alive || grace_active {
            if alive {
                let elapsed_secs = (now - sess.last_tick_at).as_secs();
                if elapsed_secs > 0 {
                    sess.last_tick_at = now;
                    sess.unflushed_secs = sess.unflushed_secs.saturating_add(elapsed_secs);
                }
                if sess.unflushed_secs >= 10 {
                    let flush = std::mem::take(&mut sess.unflushed_secs);
                    *deltas.entry(sess.entry_id.clone()).or_insert(0) += flush;
                }
            }
            if let Some(ref exe) = sess.tracked_exe {
                if !active_exes.contains(exe) {
                    active_exes.push(exe.clone());
                }
            }
            running_ids.insert(sess.entry_id.clone());
            session_started.insert(sess.entry_id.clone(), sess.started_unix);
            still_running.push(sess);
        } else {
            let final_delta = (now - sess.last_tick_at).as_secs();
            let total = sess.unflushed_secs.saturating_add(if sess.seen_process_alive {
                final_delta.min(5)
            } else {
                0
            });
            if total > 0 {
                *deltas.entry(sess.entry_id.clone()).or_insert(0) += total;
            }
            if sess.high_perf_power {
                release_high_perf_power_plan(&sess.entry_id);
            }
            if sess.custom_audio_device {
                release_game_audio_device(&sess.entry_id);
            }
            if let Some(ref post_cmd) = sess.post_exit_cmd {
                if !post_cmd.trim().is_empty() {
                    run_hook_command_async(post_cmd.clone(), sess.working_dir.clone());
                }
            }
            ended_ids.push(sess.entry_id);
            changed = true;
        }
    }

    *sessions = still_running;

    if let Ok(mut shared) = shared_arc.lock() {
        if shared.running_entry_ids != running_ids {
            changed = true;
        }
        shared.running_entry_ids = running_ids;
        shared.session_started_unix = session_started;
        shared.active_game_exes = active_exes;
        for (id, secs) in deltas {
            *shared.playtime_deltas.entry(id).or_insert(0) += secs;
        }
        shared.ended_entry_ids.extend(ended_ids);
    }

    changed
}

struct GlassMenuStyle {
    fill: Color32,
    border: Color32,
    halo: Color32,
    sheen: Color32,
    text: Color32,
    muted: Color32,
    title_accent: Color32,
    scan_accent: Color32,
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
            let br = to_u8(mix(0.82, tint_rgb[0], if theme == GlassTheme::Adaptive { 0.0 } else { 0.62 }));
            let bg = to_u8(mix(0.90, tint_rgb[1], if theme == GlassTheme::Adaptive { 0.0 } else { 0.62 }));
            let bb = to_u8(mix(1.0, tint_rgb[2], if theme == GlassTheme::Adaptive { 0.0 } else { 0.62 }));
            let hr = to_u8(tint_rgb[0]);
            let hg = to_u8(tint_rgb[1]);
            let hb = to_u8(tint_rgb[2]);
            Self {
                fill: Color32::from_rgba_unmultiplied(fr, fg, fb, 232),
                border: Color32::from_rgba_unmultiplied(br, bg, bb, 108),
                halo: Color32::from_rgba_unmultiplied(hr, hg, hb, if theme == GlassTheme::Adaptive { 55 } else { 80 }),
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

fn paint_glass_menu_sheen(ui: &egui::Ui, sheen: Color32) {
    let rect = ui.max_rect().expand(6.0);
    // Subtle translucent curved specular lip only at the top edge — never cuts across header text!
    let soft_alpha = sheen.a().min(20);
    let top_band = Rect::from_min_max(
        Pos2::new(rect.min.x + 1.0, rect.min.y + 1.0),
        Pos2::new(rect.max.x - 1.0, (rect.min.y + 14.0).min(rect.max.y)),
    );
    ui.painter().rect_filled(
        top_band,
        CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 },
        Color32::from_rgba_unmultiplied(sheen.r(), sheen.g(), sheen.b(), soft_alpha),
    );
    ui.painter().line_segment(
        [Pos2::new(rect.min.x + 18.0, rect.min.y + 0.5), Pos2::new(rect.max.x - 18.0, rect.min.y + 0.5)],
        Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 58)),
    );
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn glass_divider(ui: &mut egui::Ui) {
    ui.add_space(3.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(255, 255, 255, 30));
    ui.add_space(3.0);
}

fn menu_row(ui: &mut egui::Ui, label: &str, hint: &str, color: Color32) -> bool {
    let desired = Vec2::new(ui.available_width(), 21.5);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(7),
            Color32::from_rgba_unmultiplied(255, 255, 255, 30),
        );
    }
    ui.painter().text(
        Pos2::new(rect.min.x + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.8),
        color,
    );
    if !hint.is_empty() {
        ui.painter().text(
            Pos2::new(rect.max.x - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            hint,
            FontId::proportional(10.0),
            Color32::from_rgb(138, 154, 184),
        );
    }
    resp.clicked()
}

fn color_swatch_dot(ui: &mut egui::Ui, theme: GlassTheme, custom_hue: f32, active: bool) -> bool {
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
        ui.painter().circle_filled(c, r, Color32::from_rgb(96, 165, 250));
        ui.painter().circle_filled(Pos2::new(c.x + r * 0.25, c.y + r * 0.2), r * 0.62, Color32::from_rgb(232, 121, 249));
        ui.painter().circle_filled(Pos2::new(c.x - r * 0.28, c.y - r * 0.22), r * 0.45, Color32::from_rgb(56, 224, 210));
    } else if theme == GlassTheme::Adaptive {
        ui.painter().circle_filled(c, r, Color32::from_rgb(42, 54, 78));
        ui.painter().circle_filled(Pos2::new(c.x - 1.5, c.y - 1.5), r * 0.48, Color32::from_rgb(180, 200, 232));
    } else {
        let rgb = theme.swatch_rgb(custom_hue);
        ui.painter().circle_filled(c, r, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    }
    let stroke = if active {
        Stroke::new(1.8_f32, Color32::WHITE)
    } else if resp.hovered() {
        Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 190))
    } else {
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 70))
    };
    ui.painter().circle_stroke(c, r, stroke);
    resp.on_hover_text(theme.label()).clicked()
}

fn theme_chip(ui: &mut egui::Ui, theme: GlassTheme, custom_hue: f32, active: bool, width: f32) -> bool {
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
    ui.painter().rect_stroke(rect, CornerRadius::same(7), Stroke::new(1.0_f32, stroke_col), StrokeKind::Inside);
    ui.painter().circle_filled(
        Pos2::new(rect.min.x + 11.0, rect.center().y),
        4.2,
        Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
    );
    ui.painter().text(
        Pos2::new(rect.min.x + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        theme.label(),
        FontId::proportional(10.8),
        if active {
            Color32::WHITE
        } else {
            Color32::from_rgb(206, 220, 242)
        },
    );
    resp.clicked()
}

fn side_chip(ui: &mut egui::Ui, label: &str, active: bool, width: f32) -> bool {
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
    ui.painter().rect_stroke(rect, CornerRadius::same(7), Stroke::new(1.0_f32, stroke_col), StrokeKind::Inside);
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

fn truncate_str(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}

fn egui_key_to_vk(key: egui::Key) -> Option<u32> {
    use egui::Key;
    let vk = match key {
        Key::A => 0x41, Key::B => 0x42, Key::C => 0x43, Key::D => 0x44,
        Key::E => 0x45, Key::F => 0x46, Key::G => 0x47, Key::H => 0x48,
        Key::I => 0x49, Key::J => 0x4A, Key::K => 0x4B, Key::L => 0x4C,
        Key::M => 0x4D, Key::N => 0x4E, Key::O => 0x4F, Key::P => 0x50,
        Key::Q => 0x51, Key::R => 0x52, Key::S => 0x53, Key::T => 0x54,
        Key::U => 0x55, Key::V => 0x56, Key::W => 0x57, Key::X => 0x58,
        Key::Y => 0x59, Key::Z => 0x5A,
        Key::Num0 => 0x30, Key::Num1 => 0x31, Key::Num2 => 0x32, Key::Num3 => 0x33,
        Key::Num4 => 0x34, Key::Num5 => 0x35, Key::Num6 => 0x36, Key::Num7 => 0x37,
        Key::Num8 => 0x38, Key::Num9 => 0x39,
        Key::F1 => 0x70, Key::F2 => 0x71, Key::F3 => 0x72, Key::F4 => 0x73,
        Key::F5 => 0x74, Key::F6 => 0x75, Key::F7 => 0x76, Key::F8 => 0x77,
        Key::F9 => 0x78, Key::F10 => 0x79, Key::F11 => 0x7A, Key::F12 => 0x7B,
        Key::Space => 0x20,
        Key::Tab => 0x09,
        Key::Backtick => 0xC0,
        Key::Semicolon => 0xBA,
        Key::Comma => 0xBC,
        Key::Period => 0xBE,
        Key::Slash => 0xBF,
        Key::OpenBracket => 0xDB,
        Key::CloseBracket => 0xDD,
        _ => return None,
    };
    Some(vk)
}

fn draw_prism_star(painter: &egui::Painter, center: Pos2, outer_r: f32, angle: f32, color: Color32) {
    let inner_r = outer_r * 0.36;
    let mut pts = Vec::with_capacity(8);
    for i in 0..8 {
        let a = angle - std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::FRAC_PI_4;
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        pts.push(Pos2::new(center.x + a.cos() * r, center.y + a.sin() * r));
    }
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn ease_out_back(t: f32) -> f32 {
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

fn spring_step(
    value: &mut f32,
    vel: &mut f32,
    target: f32,
    stiffness: f32,
    damping: f32,
    dt: f32,
) -> bool {
    let force = (target - *value) * stiffness;
    let damp = *vel * damping;
    *vel += (force - damp) * dt;
    *value += *vel * dt;
    let settled = (target - *value).abs() < 0.15 && vel.abs() < 0.4;
    if settled {
        *value = target;
        *vel = 0.0;
        false
    } else {
        true
    }
}

fn main() -> eframe::Result<()> {
    let cli_launch = parse_cli_launch_arg();
    // Prevent duplicate instances; forwards CLI/URI launch or toggles the active dock!
    if !acquire_single_instance_or_wake(cli_launch.as_deref()) {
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
        Box::new(move |cc| Ok(Box::new(PrismDeckApp::new(cc, config, cli_launch)))),
    )
}
