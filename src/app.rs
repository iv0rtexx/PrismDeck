use crate::gamepad::{self, GamepadAction};
use crate::i18n;
use crate::icons;
use crate::liquid_glass::{
    capture_screen_rect_rgba, capture_window_region_rgba, BackdropFrame, LiquidGlassRenderer,
};
use crate::scanner;
use crate::storage::{
    now_unix, save_config, AppConfig, BottomAnchor, DockEdge, EntryCategory, GameEntry, GlassTheme,
};
use crate::ui::helpers::{
    is_vertical_edge, spring_step, viewport_logical_for_work_area, window_top_left_for, ACTION_BTN_SPAN,
    AUTOSAVE_SECS, CENTER_SNAP_PX, DIVIDER_SPAN, EDGE_MORPH_ZONE_PX, ICON_STEP, LAUNCH_PULSE_SECS,
    MAX_PILL_HORIZ_LEN, MAX_PILL_VERT_LEN, PILL_COLLAPSED_LEN, PILL_COLLAPSED_THICK,
    PILL_EDGE_PAD, PILL_THICKNESS, RIPPLE_SECS, ROULETTE_HOLD_SECS, ROULETTE_SPIN_SECS,
    SCREEN_GAP_LOGICAL, VP_HORIZ_H, VP_HORIZ_W,
};
use crate::win_utils::{
    apply_tool_window_style, browse_game_file, clamp_bottom_anchor, cursor_pos,
    find_window_under_rect, focus_window, force_kill_by_exe_name, foreground_exe_name,
    hide_window_for_capture, is_autostart_enabled,
    launch_entry, monitor_bounds_for_point, primary_work_area, raise_topmost,
    resolve_dropped_path, set_autostart_enabled, set_window_bounds_physical,
    set_window_pos_physical, show_window_after_capture, snapshot_running_exes, start_shell_thread,
    system_dpi_scale, window_rect_physical, work_area_for_point, JobTracker, ScreenPoint,
    ShellAction,
};
use egui::{Color32, Context, Frame, Pos2, Rect, TextureHandle, Vec2, ViewportCommand};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Default)]
pub(crate) struct SharedState {
    pub(crate) actions: VecDeque<ShellAction>,
    pub(crate) hotkey_ok: bool,
    pub(crate) hotkey_ready: bool,
    pub(crate) is_open: bool,
    pub(crate) show_in_streams: bool,
    pub(crate) is_dragging: bool,
    pub(crate) viewport_logical: [f32; 2],
    pub(crate) interactive_rect_local: Option<[f32; 4]>,
    pub(crate) pill_rect_local: Option<[f32; 4]>,
    pub(crate) active_game_exes: Vec<String>,
    pub(crate) running_entry_ids: HashSet<String>,
    pub(crate) session_started_unix: HashMap<String, u64>,
    pub(crate) playtime_deltas: HashMap<String, u64>,
    pub(crate) ended_entry_ids: Vec<String>,
    pub(crate) launched_game_focused: bool,
}

pub(crate) struct TrackedSession {
    pub(crate) entry_id: String,
    pub(crate) job: Option<JobTracker>,
    pub(crate) tracked_exe: Option<String>,
    pub(crate) seen_process_alive: bool,
    pub(crate) started_at: Instant,
    pub(crate) started_unix: u64,
    pub(crate) last_tick_at: Instant,
    pub(crate) unflushed_secs: u64,
}

pub(crate) struct LaunchingInfo {
    pub(crate) title: String,
    pub(crate) accent: Color32,
    pub(crate) started: Instant,
}

pub(crate) struct RippleInfo {
    pub(crate) origin: [f32; 2],
    pub(crate) accent: [f32; 3],
    pub(crate) started: Instant,
}

pub(crate) struct RouletteState {
    pub(crate) game_ids: Vec<String>,
    pub(crate) target_idx: usize,
    pub(crate) display_idx: usize,
    pub(crate) started: Instant,
    pub(crate) last_step_bucket: u32,
    pub(crate) landed: bool,
    pub(crate) landed_at: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuMode {
    Main,
    Options,
    Rename,
    EditArgs,
    EditTrackedExe,
    EditTag,
    EditSaveDir,
    EditSweeper,
    ConfirmReset,
}

pub(crate) struct EntryMenuState {
    pub(crate) entry_id: String,
    pub(crate) pos: Pos2,
    pub(crate) mode: MenuMode,
    pub(crate) input_buf: String,
    pub(crate) just_entered_edit: bool,
    pub(crate) just_opened: bool,
}

pub(crate) struct PrismDeckApp {
    pub(crate) config: AppConfig,
    pub(crate) textures: HashMap<String, TextureHandle>,
    pub(crate) shared: Arc<Mutex<SharedState>>,
    pub(crate) sessions: Arc<Mutex<Vec<TrackedSession>>>,
    pub(crate) hwnd_raw: Arc<AtomicIsize>,
    pub(crate) cursor_inside_local: Arc<AtomicBool>,
    pub(crate) cursor_local: Arc<Mutex<Option<[f32; 2]>>>,
    pub(crate) backdrop_slot: Arc<Mutex<Option<BackdropFrame>>>,
    pub(crate) base_monitor_slot: Arc<Mutex<Option<BackdropFrame>>>,
    pub(crate) backdrop_ver: Arc<AtomicU64>,
    pub(crate) glass_renderer: Arc<Mutex<Option<LiquidGlassRenderer>>>,
    pub(crate) running_ids_cache: HashSet<String>,
    pub(crate) session_unix_cache: HashMap<String, u64>,
    pub(crate) muted_entry_ids: HashSet<String>,
    pub(crate) pending_sweeps: Vec<(String, String, Instant)>,
    pub(crate) active_tag: Option<String>,
    pub(crate) confirm_kill_id: Option<String>,
    pub(crate) search_query: String,
    pub(crate) scroll_offset: f32,
    pub(crate) scroll_target: f32,
    pub(crate) recording_hotkey: bool,
    pub(crate) toast: Option<(String, Instant)>,
    pub(crate) scan_results: Arc<Mutex<Option<Vec<scanner::ScannedCandidate>>>>,
    pub(crate) scan_picker: Option<Vec<scanner::ScannedCandidate>>,
    pub(crate) scan_filter: String,
    pub(crate) scan_picker_focus: bool,
    pub(crate) scanning_pc: Arc<AtomicBool>,
    pub(crate) gamepad_queue: Arc<Mutex<Vec<GamepadAction>>>,
    pub(crate) is_open_flag: Arc<AtomicBool>,
    pub(crate) is_vertical_flag: Arc<AtomicBool>,
    pub(crate) gamepad_focus_idx: Option<usize>,
    pub(crate) cover_art_result: Arc<Mutex<Option<(String, Result<Vec<u8>, String>)>>>,
    pub(crate) dock_menu_sgdb_mode: bool,
    pub(crate) sgdb_key_buf: String,

    // Toggle-only visibility state
    pub(crate) dock_edge: DockEdge,
    pub(crate) is_open: bool,
    pub(crate) window_hidden: bool,
    pub(crate) open_anim_start: Instant,
    pub(crate) app_start: Instant,
    pub(crate) launching: Option<LaunchingInfo>,
    pub(crate) ripple: Option<RippleInfo>,
    pub(crate) roulette: Option<RouletteState>,
    pub(crate) last_passthrough: Option<bool>,
    pub(crate) positioned_hwnd: bool,
    pub(crate) hotkey_warning: bool,
    pub(crate) autostart_cached: bool,
    pub(crate) last_autosave: Instant,

    // Smooth springs
    pub(crate) width: f32,
    pub(crate) width_vel: f32,
    pub(crate) height: f32,
    pub(crate) height_vel: f32,
    pub(crate) opacity: f32,
    pub(crate) opacity_vel: f32,
    pub(crate) edge_slide: f32,
    pub(crate) edge_slide_vel: f32,
    pub(crate) aura_rgb: [f32; 3],
    pub(crate) aura_strength: f32,
    pub(crate) aura_target_rgb: [f32; 3],
    pub(crate) aura_target_str: f32,
    pub(crate) icon_scales: HashMap<String, (f32, f32)>,

    // Menus & drag
    pub(crate) entry_menu: Option<EntryMenuState>,
    pub(crate) entry_menu_anim: f32,
    pub(crate) entry_menu_closing: bool,
    pub(crate) dock_menu_pos: Option<Pos2>,
    pub(crate) dock_menu_just_opened: bool,
    pub(crate) dock_menu_glass_mode: bool,
    pub(crate) dock_menu_anim: f32,
    pub(crate) dock_menu_closing: bool,
    pub(crate) dragging_anchor: bool,
    pub(crate) drag_snapped_center: bool,
    pub(crate) drag_start_cursor: Option<ScreenPoint>,
    pub(crate) drag_start_anchor: Option<(i32, i32)>,
    pub(crate) anchor_center_x: i32,
    pub(crate) anchor_center_y: i32,
    pub(crate) last_frame_time: Instant,
    pub(crate) pending_quit: bool,
    pub(crate) pending_browse: bool,
}

impl PrismDeckApp {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>, mut config: AppConfig) -> Self {
        i18n::setup_fonts(&cc.egui_ctx);
        let hwnd_val = cc
            .window_handle()
            .ok()
            .and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                _ => None,
            })
            .unwrap_or(0);

        let edge = config.dock_edge;
        let dpi = system_dpi_scale();
        let work = match config.bottom_anchor {
            Some(ref a) => work_area_for_point(a.center_x, a.bottom_y),
            None => primary_work_area(),
        };
        let (vp_w, vp_h) = viewport_logical_for_work_area(
            edge,
            (work.right - work.left) as f32 / dpi,
            (work.bottom - work.top) as f32 / dpi,
        );
        let win_w_phys = (vp_w * dpi).round() as i32;
        let win_h_phys = (vp_h * dpi).round() as i32;
        let gap_phys = (SCREEN_GAP_LOGICAL * dpi).round() as i32;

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
        let shared = Arc::new(Mutex::new(SharedState {
            is_open: true,
            show_in_streams: config.show_in_streams,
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

                    loop {
                        let (is_open, show_in_streams, is_dragging, vp_log, rect_opt, pill_opt, active_exes) =
                            match shared_bg.lock() {
                                Ok(s) => (
                                    s.is_open,
                                    s.show_in_streams,
                                    s.is_dragging,
                                    s.viewport_logical,
                                    s.interactive_rect_local,
                                    s.pill_rect_local,
                                    s.active_game_exes.clone(),
                                ),
                                Err(_) => (false, true, false, [VP_HORIZ_W, VP_HORIZ_H], None, None, Vec::new()),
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
                            let hwnd = hwnd_bg.load(Ordering::Relaxed);
                            if let Some(win_rc) = window_rect_physical(hwnd) {
                                let win_w_phys = (win_rc.2 - win_rc.0).max(1);
                                let win_h_phys = (win_rc.3 - win_rc.1).max(1);

                                if !show_in_streams {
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
        let gamepad_queue: Arc<Mutex<Vec<GamepadAction>>> = Arc::new(Mutex::new(Vec::new()));
        let is_open_flag = Arc::new(AtomicBool::new(true));
        let is_vertical_flag = Arc::new(AtomicBool::new(is_vertical_edge(edge)));
        gamepad::start_gamepad_thread(
            Arc::clone(&is_open_flag),
            Arc::clone(&is_vertical_flag),
            Arc::clone(&hwnd_raw),
            Arc::clone(&gamepad_queue),
            cc.egui_ctx.clone(),
        );
        let sgdb_key_buf = String::new();
        let (init_w, init_h) = if is_vertical_edge(edge) {
            (PILL_COLLAPSED_THICK, PILL_COLLAPSED_LEN)
        } else {
            (PILL_COLLAPSED_LEN, PILL_COLLAPSED_THICK)
        };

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
            active_tag: None,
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
            gamepad_queue,
            is_open_flag,
            is_vertical_flag,
            gamepad_focus_idx: None,
            cover_art_result: Arc::new(Mutex::new(None)),
            dock_menu_sgdb_mode: false,
            sgdb_key_buf,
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
        }
    }

    pub(crate) fn vp_size(&self) -> (f32, f32) {
        if let Ok(s) = self.shared.lock() {
            if s.viewport_logical[0] >= 100.0 && s.viewport_logical[1] >= 100.0 {
                return (s.viewport_logical[0], s.viewport_logical[1]);
            }
        }
        let dpi = system_dpi_scale();
        let work = work_area_for_point(self.anchor_center_x, self.anchor_center_y);
        viewport_logical_for_work_area(
            self.dock_edge,
            (work.right - work.left) as f32 / dpi,
            (work.bottom - work.top) as f32 / dpi,
        )
    }

    pub(crate) fn apply_window_geometry(&self, ctx: &Context, resize: bool) {
        let dpi = ctx.pixels_per_point().max(1.0);
        let work = work_area_for_point(self.anchor_center_x, self.anchor_center_y);
        let (vp_w, vp_h) = viewport_logical_for_work_area(
            self.dock_edge,
            (work.right - work.left) as f32 / dpi,
            (work.bottom - work.top) as f32 / dpi,
        );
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

    pub(crate) fn switch_dock_edge(&mut self, ctx: &Context, new_edge: DockEdge, ref_cursor: Option<ScreenPoint>) {
        if self.dock_edge == new_edge {
            return;
        }
        let dpi = ctx.pixels_per_point().max(1.0);
        let gap_phys = (SCREEN_GAP_LOGICAL * dpi).round() as i32;
        let work = match ref_cursor {
            Some(pt) => work_area_for_point(pt.x, pt.y),
            None => work_area_for_point(self.anchor_center_x, self.anchor_center_y),
        };
        let (vp_w, vp_h) = viewport_logical_for_work_area(
            new_edge,
            (work.right - work.left) as f32 / dpi,
            (work.bottom - work.top) as f32 / dpi,
        );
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
        self.is_vertical_flag.store(is_vertical_edge(new_edge), Ordering::Relaxed);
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

    pub(crate) fn capture_backdrop_now(&self) {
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

    pub(crate) fn apply_glass_theme(&mut self, theme: GlassTheme, ctx: &Context) {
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

    pub(crate) fn center_dock(&mut self, ctx: &Context) {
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

    pub(crate) fn add_entry_from_path(&mut self, ctx: &Context, path: &Path) -> bool {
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

    pub(crate) fn open_file_browser(&mut self, ctx: &Context) {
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

    pub(crate) fn run_library_scan(&mut self, ctx: &Context) {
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

    pub(crate) fn drain_scan_results(&mut self, ctx: &Context) {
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

    pub(crate) fn visible_games(&self) -> Vec<GameEntry> {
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

    pub(crate) fn unique_tags(&self) -> Vec<String> {
        let mut out = Vec::new();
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

    pub(crate) fn start_roulette(&mut self) {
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

    pub(crate) fn most_played_game_id(&self) -> Option<String> {
        self.config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game && e.total_play_secs >= 60)
            .max_by_key(|e| e.total_play_secs)
            .map(|e| e.id.clone())
    }

    pub(crate) fn drain_shell_and_playtime(&mut self, ctx: &Context) {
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

    pub(crate) fn flush_live_sessions_now(&mut self) {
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

    pub(crate) fn target_pill_size(&self) -> (f32, f32) {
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
            (PILL_THICKNESS, span.clamp(190.0, MAX_PILL_VERT_LEN))
        } else {
            (span.clamp(250.0, MAX_PILL_HORIZ_LEN), PILL_THICKNESS)
        }
    }

    pub(crate) fn current_pill_rect(&self) -> Rect {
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

    pub(crate) fn handle_dropped_files(&mut self, ctx: &Context) {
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

    pub(crate) fn launch_game(&mut self, entry_id: &str, click_origin: Pos2) {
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
                            seen_process_alive: seen_alive,
                            started_at: now,
                            started_unix: start_unix,
                            last_tick_at: now,
                            unflushed_secs: 0,
                        });
                    }
                    self.running_ids_cache.insert(entry.id.clone());
                    self.session_unix_cache.insert(entry.id.clone(), start_unix);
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
                self.launching = Some(LaunchingInfo {
                    title: format!("Failed: {}", entry.title),
                    accent: Color32::from_rgb(248, 113, 113),
                    started: Instant::now(),
                });
            }
        }
    }

    pub(crate) fn set_open(&mut self, open: bool, ctx: &Context) {
        self.is_open = open;
        self.is_open_flag.store(open, Ordering::Relaxed);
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
            self.dock_menu_sgdb_mode = false;
            self.recording_hotkey = false;
            self.gamepad_focus_idx = None;
            self.launching = None;
            self.roulette = None;
            self.ripple = None;
            self.aura_target_str = 0.0;
            self.search_query.clear();
            self.dragging_anchor = false;
        }
    }

    pub(crate) fn update_toggle_and_roulette(&mut self, ctx: &Context) -> bool {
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

    pub(crate) fn step_springs(&mut self, dt: f32) -> bool {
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

    pub(crate) fn sync_passthrough(&mut self, ctx: &Context) {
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

    pub(crate) fn handle_drag_reposition(&mut self, ctx: &Context, bg_resp: &egui::Response) {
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

    pub(crate) fn move_entry_in_category(&mut self, id: &str, dir: isize) -> bool {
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
}

impl Drop for PrismDeckApp {
    fn drop(&mut self) {
        self.flush_live_sessions_now();
    }
}

impl eframe::App for PrismDeckApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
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

        // Drain opt-in SteamGridDB cover art fetch result
        let fetched_art = self.cover_art_result.lock().ok().and_then(|mut g| g.take());
        if let Some((eid, res)) = fetched_art {
            match res {
                Ok(bytes) => {
                    if let Some(extracted) = icons::apply_custom_icon_bytes(&eid, &bytes) {
                        if let Some(entry) = self.config.entries.iter_mut().find(|e| e.id == eid) {
                            entry.accent_rgb = extracted.accent;
                            let tex = icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
                            self.textures.insert(entry.id.clone(), tex);
                            self.toast = Some((format!("Cover art applied: {}", entry.title), Instant::now()));
                            let _ = save_config(&self.config);
                        }
                    } else {
                        self.toast = Some(("Downloaded image could not be decoded".into(), Instant::now()));
                    }
                }
                Err(msg) => {
                    self.toast = Some((msg, Instant::now()));
                }
            }
            ctx.request_repaint();
        }

        // Drain XInput gamepad actions (LB+RB+Back summon, D-pad/stick nav, A launch, B close, Y spin)
        let gp_actions: Vec<GamepadAction> = self
            .gamepad_queue
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        if !gp_actions.is_empty() {
            let mut order_ids: Vec<String> = self.visible_games().into_iter().map(|e| e.id).collect();
            for e in &self.config.entries {
                if e.category == EntryCategory::Launcher {
                    order_ids.push(e.id.clone());
                }
            }
            let total = order_ids.len();
            for act in gp_actions {
                match act {
                    GamepadAction::Toggle => self.set_open(!self.is_open, ctx),
                    GamepadAction::Prev if total > 0 => {
                        let next = match self.gamepad_focus_idx {
                            Some(i) => (i + total - 1) % total,
                            None => 0,
                        };
                        self.gamepad_focus_idx = Some(next);
                        self.scroll_target = ((next as f32 * ICON_STEP) - ICON_STEP * 2.0).max(0.0);
                    }
                    GamepadAction::Next if total > 0 => {
                        let next = match self.gamepad_focus_idx {
                            Some(i) => (i + 1) % total,
                            None => 0,
                        };
                        self.gamepad_focus_idx = Some(next);
                        self.scroll_target = ((next as f32 * ICON_STEP) - ICON_STEP * 2.0).max(0.0);
                    }
                    GamepadAction::Launch if total > 0 => {
                        let idx = self.gamepad_focus_idx.unwrap_or(0).min(total - 1);
                        let target_id = order_ids[idx].clone();
                        self.gamepad_focus_idx = None;
                        self.launch_game(&target_id, self.current_pill_rect().center());
                    }
                    GamepadAction::Close => {
                        if self.entry_menu.is_some() {
                            self.entry_menu_closing = true;
                        } else if self.dock_menu_pos.is_some() {
                            self.dock_menu_closing = true;
                        } else {
                            self.set_open(false, ctx);
                        }
                    }
                    GamepadAction::Roulette => {
                        self.start_roulette();
                    }
                    _ => {}
                }
            }
            ctx.request_repaint();
        }

        if self.pending_browse {
            self.pending_browse = false;
            self.open_file_browser(ctx);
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
        // Raycast-style Instant Type-to-Launch + 1..9 quick-launch when dock is open & no menu is open!
        if self.is_open
            && self.entry_menu.is_none()
            && self.dock_menu_pos.is_none()
            && self.scan_picker.is_none()
            && self.launching.is_none()
        {
            let mut enter_launch = false;
            ctx.input(|i| {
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
                if i.key_pressed(egui::Key::Backspace) {
                    self.search_query.pop();
                }
                if i.key_pressed(egui::Key::Enter) && !self.search_query.trim().is_empty() {
                    enter_launch = true;
                }
            });

            if enter_launch {
                let games = self.visible_games();
                if let Some(target) = games.first() {
                    let origin = self.current_pill_rect().center();
                    let id = target.id.clone();
                    self.search_query.clear();
                    self.launch_game(&id, origin);
                }
            } else if self.search_query.is_empty() {
                let num_keys = [
                    egui::Key::Num1, egui::Key::Num2, egui::Key::Num3,
                    egui::Key::Num4, egui::Key::Num5, egui::Key::Num6,
                    egui::Key::Num7, egui::Key::Num8, egui::Key::Num9,
                ];
                let pressed_slot = ctx.input(|i| num_keys.iter().position(|k| i.key_pressed(*k)));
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

pub(crate) fn poll_tracked_sessions(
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