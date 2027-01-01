use crate::capture::{self, BgThreadHandles};
use crate::gamepad::{self, GamepadAction, GamepadBridge};
use crate::i18n;
use crate::icons;
use crate::liquid_glass::{capture_screen_rect_rgba, BackdropFrame, LiquidGlassRenderer};
use crate::scanner;
use crate::sessions::{SweepCoordinator, TrackedSession};
use crate::storage::{
    now_unix, save_config, unix_to_date_key, AppConfig, BottomAnchor, DockEdge, EntryCategory,
    GameEntry, GlassTheme, SortOrder,
};
use crate::ui::helpers::{
    is_cursor_in_auto_hide_keep_zone, is_vertical_edge, spring_step,
    viewport_logical_for_work_area, window_top_left_for, ACTION_BTN_SPAN, AUTOSAVE_SECS,
    CENTER_SNAP_PX, DIVIDER_SPAN, EDGE_MORPH_ZONE_PX, ICON_STEP, LAUNCH_PULSE_SECS,
    MAX_PILL_HORIZ_LEN, MAX_PILL_VERT_LEN, PILL_COLLAPSED_LEN, PILL_COLLAPSED_THICK, PILL_EDGE_PAD,
    PILL_THICKNESS, RIPPLE_SECS, ROULETTE_HOLD_SECS, ROULETTE_SPIN_SECS, SCREEN_GAP_LOGICAL,
};
use crate::win_utils::{
    apply_tool_window_style, browse_game_file, clamp_bottom_anchor, cursor_pos, focus_window,
    hide_window_for_capture, is_autostart_enabled, is_window_visible, launch_entry,
    monitor_bounds_for_point,
    monitor_dpi_scale_for_point, primary_work_area, raise_topmost, resolve_dropped_path,
    set_autostart_enabled, set_mouse_passthrough, set_window_bounds_physical,
    set_window_pos_physical,
    show_window_after_capture, start_shell_thread, window_rect_physical, work_area_for_point,
    ScreenPoint, ShellAction,
};

pub(crate) fn collect_kill_hints(entry: &GameEntry, extra_exe: Option<&str>) -> (Vec<String>, Option<String>) {
    let mut exes: Vec<String> = Vec::new();
    let mut push_exe = |raw: &str| {
        let clean = raw.trim().to_ascii_lowercase();
        if clean.ends_with(".exe") && !exes.contains(&clean) {
            exes.push(clean);
        }
    };
    if let Some(ex) = extra_exe {
        push_exe(ex);
    }
    if let Some(ref tp) = entry.tracked_process {
        push_exe(tp);
    }
    if let Some(ref ex) = entry.exe_name {
        push_exe(ex);
    }
    if !entry.is_uri {
        if let Some(fname) = Path::new(&entry.target).file_name().and_then(|n| n.to_str()) {
            push_exe(fname);
        }
    }
    if let Some(ref ip) = entry.icon_path {
        if let Some(fname) = Path::new(ip).file_name().and_then(|n| n.to_str()) {
            push_exe(fname);
        }
    }

    // Pick a verified game-specific install directory so detached child binaries
    // (e.g. `*-Win64-Shipping.exe`) spawned by bootstrappers/launchers are also ended.
    let mut dir_candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Some(ref wd) = entry.working_dir {
        let trimmed = wd.trim();
        if !trimmed.is_empty() {
            dir_candidates.push(std::path::PathBuf::from(trimmed));
        }
    }
    if !entry.is_uri {
        if let Some(parent) = Path::new(&entry.target).parent() {
            dir_candidates.push(parent.to_path_buf());
        }
    }
    if let Some(ref ip) = entry.icon_path {
        if let Some(parent) = Path::new(ip).parent() {
            // For Unreal layouts (`...\GameName\Binaries\Win64\Launcher.exe`), check the game root too.
            let mut cur = parent;
            for _ in 0..3 {
                let leaf = cur
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if matches!(leaf.as_str(), "win64" | "win32" | "binaries" | "bin" | "x64") {
                    if let Some(up) = cur.parent() {
                        cur = up;
                        continue;
                    }
                }
                break;
            }
            dir_candidates.push(cur.to_path_buf());
            dir_candidates.push(parent.to_path_buf());
        }
    }
    let install_dir = dir_candidates
        .into_iter()
        .find(|p| crate::win_utils::is_safe_game_install_dir(p))
        .map(|p| p.to_string_lossy().to_string());

    (exes, install_dir)
}

pub(crate) fn force_kill_entry_in_sessions(
    sessions: &Arc<Mutex<Vec<TrackedSession>>>,
    shared: &Arc<Mutex<SharedState>>,
    entry: Option<&GameEntry>,
    entry_id: &str,
    fallback_exe: Option<&str>,
) -> crate::win_utils::KillOutcome {
    let mut job_killed: u32 = 0;
    let mut session_exes: Vec<String> = Vec::new();
    if let Ok(sess) = sessions.lock() {
        for s in sess.iter() {
            if s.entry_id == entry_id {
                if let Some(ref te) = s.tracked_exe {
                    let clean = te.trim().to_ascii_lowercase();
                    if clean.ends_with(".exe") && !session_exes.contains(&clean) {
                        session_exes.push(clean);
                    }
                }
                if let Some(ref job) = s.job {
                    // Only count TerminateJobObject when the Job actually has active processes;
                    // Windows returns Ok(()) even for an empty Job after a bootstrapper hands off.
                    let active = job.active_process_count();
                    if active > 0 && job.terminate() {
                        job_killed = job_killed.saturating_add(active);
                    }
                }
            }
        }
    }

    let (mut exe_candidates, install_dir) = match entry {
        Some(e) => collect_kill_hints(e, fallback_exe),
        None => {
            let mut v = Vec::new();
            if let Some(ex) = fallback_exe {
                let c = ex.trim().to_ascii_lowercase();
                if !c.is_empty() {
                    v.push(c);
                }
            }
            (v, None)
        }
    };
    for ex in session_exes {
        if !exe_candidates.contains(&ex) {
            exe_candidates.push(ex);
        }
    }

    // Always sweep matching exe names / verified game install dir too so detached child
    // processes spawned outside the Job Object are terminated cleanly like End Task.
    let proc_outcome =
        crate::win_utils::force_kill_entry_processes(&exe_candidates, install_dir.as_deref());

    let final_outcome = match proc_outcome {
        crate::win_utils::KillOutcome::Killed(n) => {
            crate::win_utils::KillOutcome::Killed(job_killed.saturating_add(n))
        }
        crate::win_utils::KillOutcome::AccessDenied => {
            if job_killed > 0 {
                crate::win_utils::KillOutcome::Killed(job_killed)
            } else {
                crate::win_utils::KillOutcome::AccessDenied
            }
        }
        crate::win_utils::KillOutcome::NotFound => {
            if job_killed > 0 {
                crate::win_utils::KillOutcome::Killed(job_killed)
            } else {
                crate::win_utils::KillOutcome::NotFound
            }
        }
    };

    if matches!(final_outcome, crate::win_utils::KillOutcome::Killed(_)) {
        if let Ok(mut sess) = sessions.lock() {
            sess.retain(|s| s.entry_id != entry_id);
        }
        if let Ok(mut sh) = shared.lock() {
            sh.running_entry_ids.remove(entry_id);
            sh.session_started_unix.remove(entry_id);
        }
    }

    final_outcome
}

pub(crate) type CoverArtResult = Arc<Mutex<Option<(String, Result<Vec<u8>, String>)>>>;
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
    pub(crate) window_hidden: bool,
    pub(crate) ambient_pill_active: bool,
    pub(crate) ambient_want_pill: bool,
    pub(crate) ambient_pill_suppressed: bool,
    pub(crate) ambient_pill_trigger: crate::storage::AmbientPillTrigger,
    pub(crate) ambient_trigger_half_px: u32,
    pub(crate) ambient_pill_show: crate::storage::AmbientPillShow,
    pub(crate) ambient_spot_hovered: bool,
    pub(crate) heavy_gpu_active: bool,
    pub(crate) tracked_game_exes: Vec<String>,
    pub(crate) hidden_at: Option<Instant>,
    pub(crate) show_in_streams: bool,
    pub(crate) auto_hide_edge: bool,
    pub(crate) auto_hide_delay_ms: u32,
    pub(crate) auto_game_mode: bool,
    pub(crate) suppress_edge_in_fullscreen: bool,
    pub(crate) game_mode_active: bool,
    pub(crate) dock_edge: DockEdge,
    pub(crate) anchor_phys: (i32, i32),
    pub(crate) discord_rpc_enabled: bool,
    pub(crate) is_dragging: bool,
    pub(crate) overlay_open: bool,
    pub(crate) backdrop_dirty: bool,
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
    EditNotes,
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

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SettingsTab {
    #[default]
    Appearance,
    Display,
    Controls,
    Library,
    Discord,
    About,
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
    pub(crate) sweeper: SweepCoordinator,
    pub(crate) active_tag: Option<String>,
    pub(crate) confirm_kill_id: Option<String>,
    pub(crate) search_query: String,
    pub(crate) scroll_offset: f32,
    pub(crate) scroll_target: f32,
    pub(crate) scroll_vel: f32,
    pub(crate) anim_preview_start: Option<Instant>,
    pub(crate) recording_hotkey: bool,
    pub(crate) toast: Option<(String, Instant)>,
    pub(crate) scan_results: Arc<Mutex<Option<Vec<scanner::ScannedCandidate>>>>,
    pub(crate) scan_picker: Option<Vec<scanner::ScannedCandidate>>,
    pub(crate) scan_filter: String,
    pub(crate) scan_picker_focus: bool,
    pub(crate) scanning_pc: Arc<AtomicBool>,
    pub(crate) scan_progress: Arc<Mutex<(u8, String)>>,
    pub(crate) scan_kind_apps: bool,
    pub(crate) gamepad: GamepadBridge,
    pub(crate) is_open_flag: Arc<AtomicBool>,
    pub(crate) is_vertical_flag: Arc<AtomicBool>,
    pub(crate) gamepad_focus_idx: Option<usize>,
    pub(crate) cover_art_result: CoverArtResult,
    pub(crate) dock_menu_sgdb_mode: bool,
    pub(crate) sgdb_key_buf: String,
    pub(crate) settings_tab: SettingsTab,
    pub(crate) settings_search: String,
    pub(crate) settings_sgdb_open: bool,
    pub(crate) new_preset_buf: String,
    pub(crate) broken_entry_ids: HashSet<String>,
    pub(crate) playtime_dashboard_open: bool,
    pub(crate) collections_pill_anim: f32,
    pub(crate) collections_pill_hovered: bool,
    pub(crate) collections_pill_reveal_until: Option<Instant>,
    pub(crate) pending_detected_games: Vec<scanner::ScannedCandidate>,
    pub(crate) detected_games_slot: Arc<Mutex<Option<Vec<scanner::ScannedCandidate>>>>,
    pub(crate) scan_picker_from_autodetect: bool,

    // Toggle-only visibility state
    pub(crate) dock_edge: DockEdge,
    pub(crate) is_open: bool,
    pub(crate) window_hidden: bool,
    pub(crate) open_anim_start: Instant,
    pub(crate) app_start: Instant,
    pub(crate) launching: Option<LaunchingInfo>,
    pub(crate) ripple: Option<RippleInfo>,
    pub(crate) roulette: Option<RouletteState>,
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
    pub(crate) icon_hold_state: Option<(String, EntryCategory, Instant, Pos2)>,
    pub(crate) icon_drag_reorder: Option<(String, EntryCategory)>,
    pub(crate) suppress_launch_id: Option<String>,
    pub(crate) drag_start_cursor: Option<ScreenPoint>,
    pub(crate) drag_start_anchor: Option<(i32, i32)>,
    pub(crate) anchor_center_x: i32,
    pub(crate) anchor_center_y: i32,
    pub(crate) last_frame_time: Instant,
    pub(crate) pending_quit: bool,
    pub(crate) pending_browse: bool,
    pub(crate) pending_browse_folder: bool,
    pub(crate) paste_path_buf: String,
    pub(crate) separator_label_buf: String,
    pub(crate) new_profile_buf: String,
    pub(crate) new_stack_buf: String,
    pub(crate) open_stack: Option<(String, Pos2)>,
    #[allow(dead_code)]
    pub(crate) discord_app_id_buf: String,
    pub(crate) discord_voice_id_buf: String,
    pub(crate) discord_voice_secret_buf: String,
    pub(crate) discord_bot_token_buf: String,
    pub(crate) auto_hide_leave_since: Option<Instant>,
    pub(crate) opened_by_edge: bool,
    pub(crate) cursor_entered_since_open: bool,
    pub(crate) was_focused: bool,
    pub(crate) now_playing_rect: Option<Rect>,
    pub(crate) aux_strip_rect: Option<Rect>,
    pub(crate) tile_monitor: crate::tiles::TileMonitor,
    pub(crate) running_windows: crate::dwm_preview::RunningWindowIndex,
    pub(crate) dwm_thumb: crate::dwm_preview::DwmThumbnailController,
    pub(crate) hover_preview_target: Option<(String, Pos2, isize, String, usize)>,
    pub(crate) last_hover_sound_id: Option<String>,
    pub(crate) game_mode_active: bool,
    pub(crate) last_game_mode_check: Instant,
    pub(crate) audio_monitor: crate::audio_react::AudioReactMonitor,
    pub(crate) hub: crate::hub_engine::HubEngine,
    pub(crate) telemetry: crate::motion::MotionTelemetry,
    pub(crate) notch_native: crate::notch_native::NotchServiceHandle,
    pub(crate) ambient_pill_active: bool,
    pub(crate) ambient_window_flushed: bool,
    pub(crate) ambient_reveal_at: Option<Instant>,
    pub(crate) ambient_pill_alpha: f32,
    pub(crate) ambient_hover_t: f32,
    pub(crate) last_ambient_fs_check: Instant,
    pub(crate) ambient_fs_suppressed: bool,
    pub(crate) update_status: crate::updater::UpdateStatus,
    pub(crate) update_result_slot: Arc<Mutex<Option<(crate::updater::UpdateStatus, bool)>>>,
    pub(crate) update_auto_checked: bool,
}

impl PrismDeckApp {
    pub(crate) fn new_with_bench(
        cc: &eframe::CreationContext<'_>,
        config: AppConfig,
        bench_notch: bool,
    ) -> Self {
        Self::new_inner(cc, config, bench_notch)
    }

    #[allow(dead_code)]
    pub(crate) fn new(cc: &eframe::CreationContext<'_>, config: AppConfig) -> Self {
        Self::new_inner(cc, config, false)
    }

    fn new_inner(
        cc: &eframe::CreationContext<'_>,
        mut config: AppConfig,
        bench_notch: bool,
    ) -> Self {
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
        let work = match config.bottom_anchor {
            Some(ref a) => work_area_for_point(a.center_x, a.bottom_y),
            None => primary_work_area(),
        };
        let dpi = match config.bottom_anchor {
            Some(ref a) => monitor_dpi_scale_for_point(a.center_x, a.bottom_y),
            None => monitor_dpi_scale_for_point((work.left + work.right) / 2, (work.top + work.bottom) / 2),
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
            crate::win_utils::apply_native_dwm_backdrop(hwnd_val, false);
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
        let cursor_inside_local = Arc::new(AtomicBool::new(false));
        let cursor_local = Arc::new(Mutex::new(None));
        let sessions: Arc<Mutex<Vec<TrackedSession>>> = Arc::new(Mutex::new(Vec::new()));
        let shared = Arc::new(Mutex::new(SharedState {
            is_open: true,
            show_in_streams: config.show_in_streams,
            auto_hide_edge: config.auto_hide_edge,
            auto_hide_delay_ms: config.auto_hide_delay_ms,
            ambient_pill_trigger: config.ambient_pill_trigger,
            ambient_trigger_half_px: config.ambient_trigger_half_px.clamp(40, 600),
            ambient_pill_show: config.ambient_pill_show,
            auto_game_mode: config.auto_game_mode,
            suppress_edge_in_fullscreen: config.suppress_edge_in_fullscreen,
            game_mode_active: false,
            dock_edge: config.dock_edge,
            anchor_phys: (anchor_cx, anchor_cy),
            discord_rpc_enabled: config.discord_rpc_enabled,
            viewport_logical: [vp_w, vp_h],
            ..Default::default()
        }));

        let mut textures = HashMap::new();
        let mut dirty = false;
        for entry in &mut config.entries {
            if !entry.category.is_stack() && !entry.category.is_separator() {
                let extracted = icons::load_or_extract_icon(entry);
                if entry.accent_rgb != extracted.accent {
                    entry.accent_rgb = extracted.accent;
                    dirty = true;
                }
                let tex = icons::rgba_to_texture(&cc.egui_ctx, &entry.id, &extracted.rgba);
                textures.insert(entry.id.clone(), tex);
            }
            for child in &mut entry.stack_items {
                let extracted = icons::load_or_extract_icon(child);
                if child.accent_rgb != extracted.accent {
                    child.accent_rgb = extracted.accent;
                    dirty = true;
                }
                let tex = icons::rgba_to_texture(&cc.egui_ctx, &child.id, &extracted.rgba);
                textures.insert(child.id.clone(), tex);
            }
        }
        if dirty {
            let _ = save_config(&config);
        }

        {
            let shared_sh = Arc::clone(&shared);
            let hwnd_sh = Arc::clone(&hwnd_raw);
            let hwnd_st = Arc::clone(&hwnd_raw);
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
                    // Never call request_repaint() while SW_HIDE (eframe 0.31 ControlFlow::Poll bug #5229).
                    let hw = hwnd_sh.load(Ordering::Relaxed);
                    if wake_window {
                        if hw != 0 {
                            unsafe {
                                let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(
                                    crate::win_utils::hwnd_from_isize(hw),
                                    windows::Win32::Graphics::Gdi::HRGN::default(),
                                    true,
                                );
                            }
                            show_window_after_capture(hw);
                        }
                        ctx_sh.request_repaint();
                    } else if is_window_visible(hw) {
                        ctx_sh.request_repaint();
                    }
                }),
                Arc::new(move |ok| {
                    if let Ok(mut s) = shared_st.lock() {
                        s.hotkey_ok = ok;
                        s.hotkey_ready = true;
                    }
                    if is_window_visible(hwnd_st.load(Ordering::Relaxed)) {
                        ctx_st.request_repaint();
                    }
                }),
            );
        }

        capture::spawn_bg_thread(BgThreadHandles {
            shared: Arc::clone(&shared),
            sessions: Arc::clone(&sessions),
            hwnd_raw: Arc::clone(&hwnd_raw),
            cursor_inside_local: Arc::clone(&cursor_inside_local),
            cursor_local: Arc::clone(&cursor_local),
            backdrop_slot: Arc::clone(&backdrop_slot),
            base_monitor_slot: Arc::clone(&base_monitor_slot),
            backdrop_ver: Arc::clone(&backdrop_ver),
            ctx: cc.egui_ctx.clone(),
        });
        let now = Instant::now();
        let gamepad = GamepadBridge::new(config.gamepad_summon_mask);
        let is_open_flag = Arc::new(AtomicBool::new(true));
        let is_vertical_flag = Arc::new(AtomicBool::new(is_vertical_edge(edge)));
        gamepad::start_gamepad_thread(
            Arc::clone(&is_open_flag),
            Arc::clone(&is_vertical_flag),
            Arc::clone(&hwnd_raw),
            gamepad.clone(),
            cc.egui_ctx.clone(),
        );
        let broken_entry_ids = scanner::detect_broken_entry_ids(&config.entries);
        let detected_games_slot: Arc<Mutex<Option<Vec<scanner::ScannedCandidate>>>> =
            Arc::new(Mutex::new(None));
        if config.auto_detect_games {
            let existing = config.entries.clone();
            let ignored = config.ignored_detected_paths.clone();
            let slot_bg = Arc::clone(&detected_games_slot);
            let hwnd_bg = Arc::clone(&hwnd_raw);
            let ctx_bg = cc.egui_ctx.clone();
            let _ = std::thread::Builder::new()
                .name("prismdeck-autodetect".to_string())
                .spawn(move || {
                    let found = scanner::scan_fast_manifests(&existing, &ignored);
                    if !found.is_empty() {
                        if let Ok(mut g) = slot_bg.lock() {
                            *g = Some(found);
                        }
                        if is_window_visible(hwnd_bg.load(Ordering::Relaxed)) {
                            ctx_bg.request_repaint();
                        }
                    }
                });
        }
        let initial_active_tag = config.active_collection.clone();
        crate::win_utils::sync_autostart_path_if_enabled();
        let initial_auto_hide = config.auto_hide_edge;
        let sgdb_key_buf = String::new();
        let (init_w, init_h) = if is_vertical_edge(edge) {
            (PILL_COLLAPSED_THICK, PILL_COLLAPSED_LEN)
        } else {
            (PILL_COLLAPSED_LEN, PILL_COLLAPSED_THICK)
        };

        let discord_app_id_buf =
            crate::discord_ipc::effective_client_id(&config.discord_client_id);
        let dv_creds = crate::discord_voice::load_creds_info();
        let discord_voice_id_buf = dv_creds.client_id;
        let discord_voice_secret_buf = String::new();
        let discord_bot_token_buf = String::new();
        let notch_native = crate::notch_native::NotchServiceHandle::start(&config, bench_notch);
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
            sweeper: SweepCoordinator::new(),
            active_tag: initial_active_tag,
            confirm_kill_id: None,
            search_query: String::new(),
            scroll_offset: 0.0,
            scroll_target: 0.0,
            scroll_vel: 0.0,
            anim_preview_start: None,
            recording_hotkey: false,
            toast: None,
            scan_results: Arc::new(Mutex::new(None)),
            scan_picker: None,
            scan_filter: String::new(),
            scan_picker_focus: false,
            scanning_pc: Arc::new(AtomicBool::new(false)),
            scan_progress: Arc::new(Mutex::new((0, String::new()))),
            scan_kind_apps: false,
            gamepad,
            is_open_flag,
            is_vertical_flag,
            gamepad_focus_idx: None,
            cover_art_result: Arc::new(Mutex::new(None)),
            dock_menu_sgdb_mode: false,
            sgdb_key_buf,
            settings_tab: SettingsTab::Appearance,
            settings_search: String::new(),
            settings_sgdb_open: false,
            new_preset_buf: String::new(),
            broken_entry_ids,
            playtime_dashboard_open: false,
            collections_pill_anim: 0.0,
            collections_pill_hovered: false,
            collections_pill_reveal_until: None,
            pending_detected_games: Vec::new(),
            detected_games_slot,
            scan_picker_from_autodetect: false,
            dock_edge: edge,
            is_open: true,
            window_hidden: false,
            open_anim_start: now,
            app_start: now,
            launching: None,
            ripple: None,
            roulette: None,
            positioned_hwnd: false,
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
            icon_hold_state: None,
            icon_drag_reorder: None,
            suppress_launch_id: None,
            drag_start_cursor: None,
            drag_start_anchor: None,
            anchor_center_x: anchor_cx,
            anchor_center_y: anchor_cy,
            last_frame_time: now,
            pending_quit: false,
            pending_browse: false,
            pending_browse_folder: false,
            paste_path_buf: String::new(),
            separator_label_buf: String::new(),
            new_profile_buf: String::new(),
            new_stack_buf: String::new(),
            open_stack: None,
            discord_app_id_buf,
            discord_voice_id_buf,
            discord_voice_secret_buf,
            discord_bot_token_buf,
            auto_hide_leave_since: None,
            opened_by_edge: initial_auto_hide,
            cursor_entered_since_open: false,
            was_focused: true,
            now_playing_rect: None,
            aux_strip_rect: None,
            tile_monitor: crate::tiles::TileMonitor::new(),
            running_windows: crate::dwm_preview::RunningWindowIndex::new(),
            dwm_thumb: crate::dwm_preview::DwmThumbnailController::new(),
            hover_preview_target: None,
            last_hover_sound_id: None,
            game_mode_active: false,
            last_game_mode_check: now,
            audio_monitor: crate::audio_react::AudioReactMonitor::new(),
            hub: crate::hub_engine::HubEngine::new(),
            telemetry: crate::motion::MotionTelemetry::new(),
            notch_native,
            ambient_pill_active: false,
            ambient_window_flushed: false,
            ambient_reveal_at: None,
            ambient_pill_alpha: 0.0,
            ambient_hover_t: 0.0,
            last_ambient_fs_check: now,
            ambient_fs_suppressed: false,
            update_status: crate::updater::UpdateStatus::Idle,
            update_result_slot: Arc::new(Mutex::new(None)),
            update_auto_checked: false,
        }
    }

    pub(crate) fn vp_size(&self) -> (f32, f32) {
        if let Ok(s) = self.shared.lock() {
            if s.viewport_logical[0] >= 100.0 && s.viewport_logical[1] >= 100.0 {
                return (s.viewport_logical[0], s.viewport_logical[1]);
            }
        }
        let dpi = monitor_dpi_scale_for_point(self.anchor_center_x, self.anchor_center_y);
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
        capture::capture_backdrop_now(
            self.hwnd_raw.load(Ordering::Relaxed),
            self.config.show_in_streams,
            self.opacity,
            self.anchor_center_x,
            self.anchor_center_y,
            &self.backdrop_ver,
            &self.base_monitor_slot,
            &self.backdrop_slot,
        );
    }
    pub(crate) fn apply_glass_theme(&mut self, theme: GlassTheme, ctx: &Context) {
        self.config.glass_theme = theme;
        // Clear static curated-theme hex overrides so moving/flowing glass themes
        // (Aurora, Nebula, Sunset, Ocean, Sakura) & static swatches always show immediately!
        self.config.appearance.glass_tint_hex.clear();
        self.config.appearance.accent_hex.clear();
        self.config.appearance.rim_glow_hex.clear();
        if theme == GlassTheme::Adaptive {
            self.config.glass_tint = 0.24;
        } else if theme.is_flowing() {
            self.config.glass_tint = self.config.glass_tint.max(0.50);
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
        crate::auto_categorize::categorize_new_entry(&mut entry);
        let extracted = icons::load_or_extract_icon(&entry);
        entry.accent_rgb = extracted.accent;
        let tex = icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
        self.textures.insert(entry.id.clone(), tex);
        if let Some((ref stack_id, _)) = self.open_stack {
            if let Some(stack) = self
                .config
                .entries
                .iter_mut()
                .find(|e| e.id == *stack_id && e.category.is_stack())
            {
                stack.stack_items.push(entry);
                let _ = save_config(&self.config);
                return true;
            }
        }
        let id = entry.id.clone();
        self.config.entries.push(entry);
        self.config.add_entry_to_active_profile(&id);
        let _ = save_config(&self.config);
        true
    }

    pub(crate) fn open_file_browser(&mut self, ctx: &Context) {
        self.entry_menu = None;
        self.dock_menu_pos = None;
        self.auto_hide_leave_since = None;
        self.cursor_entered_since_open = false;
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        if let Some(path) = browse_game_file(hwnd) {
            if !self.is_open {
                self.set_open(true, ctx);
            }
            self.add_entry_from_path(ctx, &path);
        }
        self.auto_hide_leave_since = None;
        self.open_anim_start = Instant::now();
        // Refresh backdrop cleanly after modal Win32 dialog closes
        if self.is_open {
            self.capture_backdrop_now();
            ctx.request_repaint();
        }
    }

    pub(crate) fn open_folder_browser(&mut self, ctx: &Context) {
        self.entry_menu = None;
        self.dock_menu_pos = None;
        self.auto_hide_leave_since = None;
        self.cursor_entered_since_open = false;
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        if let Some(path) = crate::win_utils::browse_folder(hwnd, "Pin Folder to PrismDeck") {
            if !self.is_open {
                self.set_open(true, ctx);
            }
            self.add_entry_from_path(ctx, &path);
        }
        self.auto_hide_leave_since = None;
        self.open_anim_start = Instant::now();
        // Refresh backdrop cleanly after modal Win32 dialog closes
        if self.is_open {
            self.capture_backdrop_now();
            ctx.request_repaint();
        }
    }

    pub(crate) fn add_entry_from_pasted_input(&mut self, ctx: &Context, raw: &str) -> bool {
        let Some(mut entry) = crate::win_utils::resolve_pasted_input(raw) else {
            return false;
        };
        if self
            .config
            .entries
            .iter()
            .any(|e| e.target.eq_ignore_ascii_case(&entry.target))
        {
            return false;
        }
        crate::auto_categorize::categorize_new_entry(&mut entry);
        let extracted = icons::load_or_extract_icon(&entry);
        entry.accent_rgb = extracted.accent;
        let tex = icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
        self.textures.insert(entry.id.clone(), tex);
        self.config.entries.push(entry);
        let _ = save_config(&self.config);
        ctx.request_repaint();
        true
    }

    pub(crate) fn run_nexus_import(&mut self, ctx: &Context) {
        if !self.is_open {
            self.set_open(true, ctx);
        }
        self.auto_hide_leave_since = None;
        self.cursor_entered_since_open = false;
        self.open_anim_start = Instant::now();
        let lang = self.config.language;
        match crate::nexus_import::scan_nexus_items(&self.config.entries) {
            crate::nexus_import::NexusImportOutcome::NotInstalled => {
                self.toast = Some((
                    i18n::tr(
                        lang,
                        "Winstep Nexus was not detected on this PC.",
                        "لم يتم العثور على Winstep Nexus على هذا الجهاز.",
                    ),
                    Instant::now(),
                ));
            }
            crate::nexus_import::NexusImportOutcome::UnreadableOrEmpty => {
                self.toast = Some((
                    i18n::tr(
                        lang,
                        "Nexus found, but no readable items (see %LOCALAPPDATA%\\PrismDeck\\nexus_import.log).",
                        "تم العثور على Nexus لكن لم تُقرأ عناصر صالحة (راجع nexus_import.log).",
                    ),
                    Instant::now(),
                ));
            }
            crate::nexus_import::NexusImportOutcome::Found(cands) => {
                self.scan_picker = Some(cands);
                self.scan_filter.clear();
                self.scan_picker_focus = true;
                self.scan_picker_from_autodetect = false;
                self.dock_menu_pos = None;
                self.entry_menu = None;
                focus_window(self.hwnd_raw.load(Ordering::Relaxed));
            }
        }
        ctx.request_repaint();
    }

    pub(crate) fn run_playnite_import(&mut self, ctx: &Context) {
        if !self.is_open {
            self.set_open(true, ctx);
        }
        self.auto_hide_leave_since = None;
        self.cursor_entered_since_open = false;
        self.open_anim_start = Instant::now();
        let lang = self.config.language;
        match crate::playnite_import::scan_playnite_items(&self.config.entries) {
            crate::playnite_import::PlayniteImportOutcome::NotInstalled => {
                self.toast = Some((
                    i18n::tr(
                        lang,
                        "Playnite library was not detected on this PC.",
                        "لم يتم العثور على مكتبة Playnite على هذا الجهاز.",
                    ),
                    Instant::now(),
                ));
            }
            crate::playnite_import::PlayniteImportOutcome::UnreadableOrEmpty => {
                self.toast = Some((
                    i18n::tr(
                        lang,
                        "Playnite found, but no new installed games to import.",
                        "تم العثور على Playnite لكن لا توجد ألعاب مثبّتة جديدة للاستيراد.",
                    ),
                    Instant::now(),
                ));
            }
            crate::playnite_import::PlayniteImportOutcome::Found(cands) => {
                self.scan_picker = Some(cands);
                self.scan_filter.clear();
                self.scan_picker_focus = true;
                self.scan_picker_from_autodetect = false;
                self.dock_menu_pos = None;
                self.entry_menu = None;
                focus_window(self.hwnd_raw.load(Ordering::Relaxed));
            }
        }
        ctx.request_repaint();
    }

    pub(crate) fn add_separator_entry(&mut self, ctx: &Context, label: &str) {
        let title = label.trim().to_string();
        let id = crate::storage::generate_id(&format!("sep:{}:{}", title, now_unix()));
        let sep = GameEntry {
            id,
            title,
            target: String::new(),
            args: String::new(),
            working_dir: None,
            icon_path: None,
            icon_index: 0,
            category: EntryCategory::Separator,
            accent_rgb: [148, 163, 184],
            is_uri: false,
            exe_name: None,
            tracked_process: None,
            tag: None,
            tags: Vec::new(),
            manual_tags: true,
            pinned: false,
            notes: String::new(),
            run_as_admin: false,
            high_priority: false,
            allow_multi_instance: false,
            save_dir: None,
            auto_close_launcher: None,
            total_play_secs: 0,
            last_played_unix: None,
            launch_count: 0,
            stack_items: Vec::new(),
        };
        let sep_id = sep.id.clone();
        self.config.entries.push(sep);
        self.config.add_entry_to_active_profile(&sep_id);
        let _ = save_config(&self.config);
        ctx.request_repaint();
    }

    pub(crate) fn add_stack_entry(&mut self, ctx: &Context, label: &str) -> String {
        let title = if label.trim().is_empty() {
            "Stack".to_string()
        } else {
            label.trim().to_string()
        };
        let id = crate::storage::generate_id(&format!("stack:{}:{}", title, now_unix()));
        let stack = GameEntry {
            id: id.clone(),
            title,
            target: String::new(),
            args: String::new(),
            working_dir: None,
            icon_path: None,
            icon_index: 0,
            category: EntryCategory::Stack,
            accent_rgb: [56, 189, 248],
            is_uri: false,
            exe_name: None,
            tracked_process: None,
            tag: None,
            tags: Vec::new(),
            manual_tags: true,
            pinned: false,
            notes: String::new(),
            run_as_admin: false,
            high_priority: false,
            allow_multi_instance: false,
            save_dir: None,
            auto_close_launcher: None,
            total_play_secs: 0,
            last_played_unix: None,
            launch_count: 0,
            stack_items: Vec::new(),
        };
        self.config.entries.push(stack);
        self.config.add_entry_to_active_profile(&id);
        let _ = save_config(&self.config);
        ctx.request_repaint();
        id
    }

    pub(crate) fn cycle_dock_profile(&mut self, forward: bool, ctx: &Context) {
        if let Some(name) = self.config.cycle_profile(forward) {
            self.open_stack = None;
            self.scroll_target = 0.0;
            let _ = save_config(&self.config);
            let lang = self.config.language;
            self.toast = Some((
                format!("{} {name}", i18n::tr(lang, "Profile:", "الملف:")),
                Instant::now(),
            ));
            ctx.request_repaint();
        }
    }

    pub(crate) fn run_library_scan(&mut self, ctx: &Context) {
        if self.scanning_pc.swap(true, Ordering::SeqCst) {
            return;
        }
        if !self.is_open {
            self.set_open(true, ctx);
        }
        self.scan_kind_apps = false;
        self.auto_hide_leave_since = None;
        self.cursor_entered_since_open = false;
        self.open_anim_start = Instant::now();
        if let Ok(mut p) = self.scan_progress.lock() {
            *p = (0, "Starting...".to_string());
        }
        let existing = self.config.entries.clone();
        let results_arc = Arc::clone(&self.scan_results);
        let scanning_flag = Arc::clone(&self.scanning_pc);
        let progress_arc = Arc::clone(&self.scan_progress);
        let hwnd_sc = Arc::clone(&self.hwnd_raw);
        let ctx_bg = ctx.clone();

        std::thread::Builder::new()
            .name("prismdeck-scanner".to_string())
            .spawn(move || {
                let found = scanner::scan_installed_games_with_progress(&existing, |pct, stage| {
                    if let Ok(mut p) = progress_arc.lock() {
                        *p = (pct.min(100), stage.to_string());
                    }
                    ctx_bg.request_repaint();
                });
                if let Ok(mut r) = results_arc.lock() {
                    *r = Some(found);
                }
                scanning_flag.store(false, Ordering::SeqCst);
                let hw = hwnd_sc.load(Ordering::Relaxed);
                if hw != 0 && !is_window_visible(hw) {
                    show_window_after_capture(hw);
                }
                ctx_bg.request_repaint();
            })
            .ok();
        ctx.request_repaint();
    }

    pub(crate) fn run_app_scan(&mut self, ctx: &Context) {
        if self.scanning_pc.swap(true, Ordering::SeqCst) {
            return;
        }
        if !self.is_open {
            self.set_open(true, ctx);
        }
        self.scan_kind_apps = true;
        self.auto_hide_leave_since = None;
        self.cursor_entered_since_open = false;
        self.open_anim_start = Instant::now();
        if let Ok(mut p) = self.scan_progress.lock() {
            *p = (0, "Starting...".to_string());
        }
        let existing = self.config.entries.clone();
        let results_arc = Arc::clone(&self.scan_results);
        let scanning_flag = Arc::clone(&self.scanning_pc);
        let progress_arc = Arc::clone(&self.scan_progress);
        let hwnd_sc = Arc::clone(&self.hwnd_raw);
        let ctx_bg = ctx.clone();

        std::thread::Builder::new()
            .name("prismdeck-app-scanner".to_string())
            .spawn(move || {
                let found = scanner::scan_installed_apps_with_progress(&existing, |pct, stage| {
                    if let Ok(mut p) = progress_arc.lock() {
                        *p = (pct.min(100), stage.to_string());
                    }
                    ctx_bg.request_repaint();
                });
                if let Ok(mut r) = results_arc.lock() {
                    *r = Some(found);
                }
                scanning_flag.store(false, Ordering::SeqCst);
                let hw = hwnd_sc.load(Ordering::Relaxed);
                if hw != 0 && !is_window_visible(hw) {
                    show_window_after_capture(hw);
                }
                ctx_bg.request_repaint();
            })
            .ok();
        ctx.request_repaint();
    }

    pub(crate) fn start_update_check(&mut self, ctx: &Context, manual: bool) {
        if matches!(self.update_status, crate::updater::UpdateStatus::Checking) {
            return;
        }
        self.update_status = crate::updater::UpdateStatus::Checking;
        let slot = Arc::clone(&self.update_result_slot);
        let ctx_bg = ctx.clone();
        std::thread::spawn(move || {
            let status = crate::updater::check_latest_release();
            if let Ok(mut g) = slot.lock() {
                *g = Some((status, manual));
            }
            ctx_bg.request_repaint();
        });
        ctx.request_repaint();
    }

    pub(crate) fn drain_update_check(&mut self, ctx: &Context) {
        if !self.update_auto_checked
            && matches!(self.update_status, crate::updater::UpdateStatus::Idle)
            && self.app_start.elapsed() >= Duration::from_secs(4)
        {
            self.update_auto_checked = true;
            self.start_update_check(ctx, false);
        }
        let pending = self.update_result_slot.lock().ok().and_then(|mut g| g.take());
        let Some((status, manual)) = pending else {
            return;
        };
        let lang = self.config.language;
        match status {
            crate::updater::UpdateStatus::UpdateAvailable(info) => {
                let msg = if info.same_tag_rebuild {
                    crate::i18n::tr(
                        lang,
                        &format!("New {} rebuild available — Settings → About", info.display_name),
                        &format!("تحديث جديد متاح ({}) — الإعدادات ← حول", info.display_name),
                    )
                } else {
                    crate::i18n::tr(
                        lang,
                        &format!("Update available: {} — Settings → About", info.display_name),
                        &format!("تحديث متاح: {} — الإعدادات ← حول", info.display_name),
                    )
                };
                self.toast = Some((msg, Instant::now()));
                self.update_status = crate::updater::UpdateStatus::UpdateAvailable(info);
            }
            crate::updater::UpdateStatus::UpToDate {
                checked_tag,
                published_date,
            } => {
                if manual {
                    self.toast = Some((
                        crate::i18n::tr(
                            lang,
                            "You're on the latest version",
                            "أنت على أحدث إصدار",
                        ),
                        Instant::now(),
                    ));
                }
                self.update_status = crate::updater::UpdateStatus::UpToDate {
                    checked_tag,
                    published_date,
                };
            }
            crate::updater::UpdateStatus::Error(err) => {
                if manual {
                    self.update_status = crate::updater::UpdateStatus::Error(err);
                } else {
                    // Stay quiet if offline during the automatic launch check.
                    self.update_status = crate::updater::UpdateStatus::Idle;
                }
            }
            other => {
                self.update_status = other;
            }
        }
        ctx.request_repaint();
    }

    pub(crate) fn drain_scan_results(&mut self, ctx: &Context) {
        let pending = self.scan_results.lock().ok().and_then(|mut r| r.take());
        let Some(found) = pending else {
            return;
        };
        if !self.is_open {
            self.set_open(true, ctx);
        }
        self.auto_hide_leave_since = None;
        self.cursor_entered_since_open = false;
        self.open_anim_start = Instant::now();
        if found.is_empty() {
            self.toast = Some((
                "PC scan complete - no new items found".to_string(),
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

    pub(crate) fn drain_detected_games(&mut self, ctx: &Context) {
        let pending = self.detected_games_slot.lock().ok().and_then(|mut g| g.take());
        if let Some(found) = pending {
            self.pending_detected_games = found;
            if self.is_open || self.opacity > 0.015 {
                ctx.request_repaint();
            }
        }
    }

    pub(crate) fn open_detected_games_picker(&mut self, ctx: &Context) {
        if self.pending_detected_games.is_empty() {
            return;
        }
        if !self.is_open {
            self.set_open(true, ctx);
        }
        self.auto_hide_leave_since = None;
        self.cursor_entered_since_open = false;
        self.open_anim_start = Instant::now();
        let items = std::mem::take(&mut self.pending_detected_games);
        self.entry_menu = None;
        self.dock_menu_pos = None;
        self.playtime_dashboard_open = false;
        self.scan_filter.clear();
        self.scan_picker = Some(items);
        self.scan_picker_from_autodetect = true;
        self.scan_picker_focus = true;
        self.toast = None;
        focus_window(self.hwnd_raw.load(Ordering::Relaxed));
        ctx.request_repaint();
    }

    pub(crate) fn reveal_collections_pill(&mut self) {
        self.collections_pill_reveal_until = Some(Instant::now() + Duration::from_secs(2));
    }

    pub(crate) fn set_active_collection(&mut self, col: Option<String>) {
        self.active_tag = col.clone();
        self.config.active_collection = col;
        self.scroll_target = 0.0;
        let _ = save_config(&self.config);
    }

    pub(crate) fn cycle_collection(&mut self, forward: bool) {
        let tags = self.unique_tags();
        if tags.is_empty() {
            return;
        }
        let mut list: Vec<Option<String>> = Vec::with_capacity(tags.len() + 1);
        list.push(None);
        for t in tags {
            list.push(Some(t));
        }
        let cur = match &self.active_tag {
            None => 0,
            Some(a) => list
                .iter()
                .position(|x| x.as_deref().map(|s| s.eq_ignore_ascii_case(a)).unwrap_or(false))
                .unwrap_or(0),
        };
        let next = if forward {
            (cur + 1) % list.len()
        } else {
            (cur + list.len() - 1) % list.len()
        };
        self.set_active_collection(list[next].clone());
        self.reveal_collections_pill();
    }

    pub(crate) fn visible_games(&self) -> Vec<GameEntry> {
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut out: Vec<GameEntry> = self
            .config
            .entries
            .iter()
            .filter(|e| self.config.active_profile_contains(&e.id))
            .filter(|e| {
                e.category == EntryCategory::Game
                    || (e.category == EntryCategory::Separator
                        && q.is_empty()
                        && self.active_tag.is_none())
            })
            .filter(|e| {
                if e.category == EntryCategory::Separator {
                    return true;
                }
                match self.active_tag.as_deref() {
                    Some(t) => e.matches_collection(t),
                    None => true,
                }
            })
            .filter(|e| {
                e.category == EntryCategory::Separator
                    || q.is_empty()
                    || e.title.to_ascii_lowercase().contains(&q)
            })
            .cloned()
            .collect();

        match self.config.sort_order {
            SortOrder::Custom => {
                out.sort_by_key(|e| !e.pinned);
            }
            SortOrder::RecentlyPlayed => {
                out.sort_by(|a, b| {
                    b.pinned
                        .cmp(&a.pinned)
                        .then_with(|| b.last_played_unix.cmp(&a.last_played_unix))
                        .then_with(|| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase()))
                });
            }
            SortOrder::MostPlayed => {
                out.sort_by(|a, b| {
                    b.pinned
                        .cmp(&a.pinned)
                        .then_with(|| b.total_play_secs.cmp(&a.total_play_secs))
                        .then_with(|| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase()))
                });
            }
            SortOrder::Alphabetical => {
                out.sort_by(|a, b| {
                    b.pinned
                        .cmp(&a.pinned)
                        .then_with(|| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase()))
                });
            }
        }
        out
    }

    pub(crate) fn unique_tags(&self) -> Vec<String> {
        let mut out = Vec::new();
        for c in &self.config.collections {
            let trimmed = c.trim();
            if !trimmed.is_empty()
                && self
                    .config
                    .entries
                    .iter()
                    .any(|e| e.category == EntryCategory::Game && e.matches_collection(trimmed))
                && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(trimmed))
            {
                out.push(trimmed.to_string());
            }
        }
        for e in &self.config.entries {
            if e.category == EntryCategory::Game {
                for t in e.effective_tags() {
                    if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(&t)) {
                        out.push(t);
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
            .filter(|e| e.category.is_game())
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
                let today_key = unix_to_date_key(now_unix());
                for (id, secs) in deltas {
                    if let Some(entry) = self
                        .config
                        .entries
                        .iter_mut()
                        .find(|e| e.id == id && e.category == EntryCategory::Game)
                    {
                        entry.total_play_secs = entry.total_play_secs.saturating_add(secs);
                        entry.last_played_unix = Some(now_unix());
                        *self.config.daily_play_secs.entry(today_key.clone()).or_insert(0) +=
                            secs;
                        dirty = true;
                    }
                }
            }
            if !s.ended_entry_ids.is_empty() {
                ended_ids = std::mem::take(&mut s.ended_entry_ids);
            }
        }

        // Companion Launcher Sweeper: single generation-token coordinator (safe across SW_HIDE & relaunch).
        for eid in &ended_ids {
            self.muted_entry_ids.remove(eid);
            if let Some(entry) = self.config.entries.iter().find(|e| &e.id == eid) {
                if let Some(ref launcher_exe) = entry.auto_close_launcher {
                    let trimmed = launcher_exe.trim();
                    if !trimmed.is_empty() {
                        self.sweeper.schedule(eid, trimmed, &self.shared, Duration::from_secs(15));
                        self.toast = Some((
                            format!("Closing {trimmed} in 15s..."),
                            Instant::now(),
                        ));
                    }
                }
            }
        }

        let ended = !ended_ids.is_empty();

        for act in actions {
            match act {
                ShellAction::Toggle => {
                    let next = !self.is_open;
                    self.opened_by_edge = false;
                    self.cursor_entered_since_open = false;
                    self.auto_hide_leave_since = None;
                    self.set_open(next, ctx);
                }
                ShellAction::EdgeReveal => {
                    if !self.is_open {
                        self.opened_by_edge = true;
                        self.cursor_entered_since_open = false;
                        self.auto_hide_leave_since = None;
                        self.set_open_with_focus(true, false, ctx);
                    }
                }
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
                    if let Some(entry) = self
                        .config
                        .entries
                        .iter_mut()
                        .find(|e| e.id == sess.entry_id && e.category == EntryCategory::Game)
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

        let icon_step = (self.config.appearance.icon_size + self.config.appearance.icon_gap)
            .clamp(40.0, 84.0);
        let dock_pad = self.config.appearance.dock_padding.clamp(8.0, 32.0);
        let games = self.visible_games().len();
        let launchers = self
            .config
            .entries
            .iter()
            .filter(|e| self.config.active_profile_contains(&e.id) && e.category.is_utility())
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
            games as f32 * icon_step
        } else {
            34.0
        };
        let l_len = launchers as f32 * icon_step;
        let _ = dock_pad;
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
        let edge_pad = self
            .config
            .appearance
            .dock_edge_offset
            .clamp(4.0, 48.0)
            .max(PILL_EDGE_PAD * 0.25);
        match self.dock_edge {
            DockEdge::Bottom => {
                let cx = vp_w * 0.5;
                let bottom = vp_h - edge_pad + self.edge_slide;
                Rect::from_min_max(Pos2::new(cx - w * 0.5, bottom - h), Pos2::new(cx + w * 0.5, bottom))
            }
            DockEdge::Left => {
                let cy = vp_h * 0.5;
                let left = edge_pad - self.edge_slide;
                Rect::from_min_max(Pos2::new(left, cy - h * 0.5), Pos2::new(left + w, cy + h * 0.5))
            }
            DockEdge::Right => {
                let cy = vp_h * 0.5;
                let right = vp_w - edge_pad + self.edge_slide;
                Rect::from_min_max(Pos2::new(right - w, cy - h * 0.5), Pos2::new(right, cy + h * 0.5))
            }
        }
    }

    pub(crate) fn apply_theme_file(&mut self, theme: &crate::theme_pack::ThemeFile, ctx: &Context) {
        theme.apply_to_config(&mut self.config);
        crate::win_utils::apply_native_dwm_backdrop(self.hwnd_raw.load(Ordering::Relaxed), false);
        let pill = self.current_pill_rect();
        self.ripple = Some(RippleInfo {
            origin: [pill.center().x, pill.center().y],
            accent: self.config.glass_theme.rgb(self.config.glass_custom_hue),
            started: Instant::now(),
        });
        let lang = self.config.language;
        self.toast = Some((
            format!("{} {}", i18n::tr(lang, "Theme applied:", "تم تطبيق السمة:"), theme.name),
            Instant::now(),
        ));
        let _ = save_config(&self.config);
        ctx.request_repaint();
    }

    pub(crate) fn import_theme_from_dialog(&mut self, ctx: &Context) {
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        let Some(path) = crate::win_utils::browse_theme_json_file(hwnd) else {
            return;
        };
        let lang = self.config.language;
        match crate::theme_pack::load_theme_from_path(&path) {
            Ok(theme) => self.apply_theme_file(&theme, ctx),
            Err(err) => {
                self.toast = Some((
                    format!("{} {err}", i18n::tr(lang, "Theme error:", "خطأ بالسمة:")),
                    Instant::now(),
                ));
                ctx.request_repaint();
            }
        }
    }

    pub(crate) fn export_theme_to_dialog(&mut self, ctx: &Context) {
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        let theme_name = format!(
            "PrismDeck-{}",
            self.config.glass_theme.label_for(crate::i18n::Language::En)
        );
        let def_file = format!(
            "{}.prismtheme.json",
            theme_name.to_ascii_lowercase().replace(' ', "-")
        );
        let Some(path) = crate::win_utils::save_theme_json_file(hwnd, &def_file) else {
            return;
        };
        let theme = crate::theme_pack::ThemeFile::from_config(&theme_name, &self.config);
        let lang = self.config.language;
        match crate::theme_pack::export_theme_to_path(&path, &theme) {
            Ok(()) => {
                self.toast = Some((
                    i18n::tr(lang, "Theme exported (.json)", "تم تصدير السمة (.json)"),
                    Instant::now(),
                ));
            }
            Err(err) => {
                self.toast = Some((
                    format!("{} {err}", i18n::tr(lang, "Export failed:", "فشل التصدير:")),
                    Instant::now(),
                ));
            }
        }
        ctx.request_repaint();
    }

    pub(crate) fn handle_dropped_files(&mut self, ctx: &Context) {
        if !self.is_open {
            return;
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            if let Some(path) = file.path {
                let is_json = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.eq_ignore_ascii_case("json"))
                    .unwrap_or(false);
                if is_json {
                    let lang = self.config.language;
                    match crate::theme_pack::load_theme_from_path(&path) {
                        Ok(theme) => {
                            self.apply_theme_file(&theme, ctx);
                            continue;
                        }
                        Err(err) => {
                            if path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .map(|n| n.to_ascii_lowercase().contains("theme"))
                                .unwrap_or(false)
                            {
                                self.toast = Some((
                                    format!("{} {err}", i18n::tr(lang, "Invalid theme:", "سمة غير صالحة:")),
                                    Instant::now(),
                                ));
                                continue;
                            }
                        }
                    }
                }
                self.add_entry_from_path(ctx, &path);
            }
        }
    }

    /// Terminates a running entry like Task Manager End Task: kills active processes in the
    /// tracked Win32 Job Object AND any detached/spawned processes matching its executable
    /// hints or verified game install directory, updating UI running state immediately.
    pub(crate) fn force_kill_entry(
        &mut self,
        entry_id: &str,
        fallback_exe: Option<&str>,
    ) -> crate::win_utils::KillOutcome {
        let entry_clone = self
            .config
            .entries
            .iter()
            .find(|e| e.id == entry_id)
            .cloned();
        let outcome = force_kill_entry_in_sessions(
            &self.sessions,
            &self.shared,
            entry_clone.as_ref(),
            entry_id,
            fallback_exe,
        );
        if matches!(outcome, crate::win_utils::KillOutcome::Killed(_)) {
            self.running_ids_cache.remove(entry_id);
            self.session_unix_cache.remove(entry_id);
            self.muted_entry_ids.remove(entry_id);
        }
        outcome
    }

    pub(crate) fn set_kill_outcome_toast(
        &mut self,
        title: &str,
        outcome: crate::win_utils::KillOutcome,
    ) {
        let lang = self.config.language;
        let msg = match outcome {
            crate::win_utils::KillOutcome::Killed(n) => {
                if n > 1 {
                    i18n::tr(
                        lang,
                        &format!("Ended {title} ({n} processes)"),
                        &format!("تم إنهاء {title} ({n} عمليات)"),
                    )
                } else {
                    i18n::tr(
                        lang,
                        &format!("Ended {title}"),
                        &format!("تم إنهاء {title}"),
                    )
                }
            }
            crate::win_utils::KillOutcome::AccessDenied => i18n::tr(
                lang,
                "Cannot end task (running as Administrator or anti-cheat protected)",
                "تعذّر الإنهاء (اللعبة تعمل كمسؤول أو محمية بمضاد غش)",
            ),
            crate::win_utils::KillOutcome::NotFound => i18n::tr(
                lang,
                &format!("No matching process found for {title} — set Process Name in Options"),
                &format!("لم يُعثر على عملية مطابقة لـ {title} — حدّد اسم العملية في الخيارات"),
            ),
        };
        self.toast = Some((msg, Instant::now()));
    }

    pub(crate) fn launch_game(&mut self, entry_id: &str, click_origin: Pos2) {
        let Some(entry_idx) = self.config.entries.iter().position(|e| e.id == entry_id) else {
            return;
        };
        let entry = self.config.entries[entry_idx].clone();
        if entry.category.is_stack() {
            let same_open = self
                .open_stack
                .as_ref()
                .map(|(sid, _)| sid == &entry.id)
                .unwrap_or(false);
            self.open_stack = if same_open {
                None
            } else {
                Some((entry.id.clone(), click_origin))
            };
            self.entry_menu = None;
            self.dock_menu_pos = None;
            self.dwm_thumb.hide();
            return;
        }
        let accent =
            Color32::from_rgb(entry.accent_rgb[0], entry.accent_rgb[1], entry.accent_rgb[2]);
        let accent_f = [
            f32::from(entry.accent_rgb[0]) / 255.0,
            f32::from(entry.accent_rgb[1]) / 255.0,
            f32::from(entry.accent_rgb[2]) / 255.0,
        ];

        // Click-to-focus running window instead of spawning a duplicate copy (unless opted out)
        if !entry.allow_multi_instance {
            if let Some(matched) = self.running_windows.matched_by_entry.get(entry_id) {
                let target_hwnd = matched.primary_hwnd;
                if crate::dwm_preview::focus_running_window(target_hwnd) {
                    self.ripple = Some(RippleInfo {
                        origin: [click_origin.x, click_origin.y],
                        accent: accent_f,
                        started: Instant::now(),
                    });
                    self.dwm_thumb.hide();
                    self.entry_menu = None;
                    self.dock_menu_pos = None;
                    return;
                }
            }
        }

        self.ripple = Some(RippleInfo {
            origin: [click_origin.x, click_origin.y],
            accent: accent_f,
            started: Instant::now(),
        });
        crate::sound_cues::play_cue_if_enabled(
            &self.config.sounds,
            crate::sound_cues::SoundCue::Launch,
        );
        self.roulette = None;
        self.sweeper.cancel(entry_id);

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
                    if self.config.discord_rpc_enabled && entry.category == EntryCategory::Game {
                        crate::discord_ipc::set_client_id_async(
                            crate::discord_ipc::effective_client_id(&self.config.discord_client_id),
                        );
                        crate::discord_ipc::set_activity_async(entry.title.clone(), start_unix);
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
                self.launching = Some(LaunchingInfo {
                    title: format!("Failed: {}", entry.title),
                    accent: Color32::from_rgb(248, 113, 113),
                    started: Instant::now(),
                });
            }
        }
    }

    fn move_dock_window_flush(&mut self) {
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        if hwnd == 0 {
            return;
        }
        let work = work_area_for_point(self.anchor_center_x, self.anchor_center_y);
        let dpi = monitor_dpi_scale_for_point(self.anchor_center_x, self.anchor_center_y);
        let (vp_w, vp_h) = self.vp_size();
        let win_w = (vp_w * dpi).round() as i32;
        let win_h = (vp_h * dpi).round() as i32;
        let (flush_x, flush_y) = match self.dock_edge {
            DockEdge::Bottom => (self.anchor_center_x - win_w / 2, work.bottom - win_h),
            DockEdge::Left => (work.left, self.anchor_center_y - win_h / 2),
            DockEdge::Right => (work.right - win_w, self.anchor_center_y - win_h / 2),
        };
        crate::win_utils::set_window_pos_physical(hwnd, flush_x, flush_y);
        self.ambient_window_flushed = true;
        if let Ok(mut s) = self.shared.lock() {
            s.backdrop_dirty = true;
        }
    }

    fn restore_dock_window_pos(&mut self) {
        if !self.ambient_window_flushed {
            return;
        }
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        if hwnd != 0 {
            let dpi = monitor_dpi_scale_for_point(self.anchor_center_x, self.anchor_center_y);
            let (vp_w, vp_h) = self.vp_size();
            let win_w = (vp_w * dpi).round() as i32;
            let win_h = (vp_h * dpi).round() as i32;
            let (ox, oy) = window_top_left_for(
                self.dock_edge,
                self.anchor_center_x,
                self.anchor_center_y,
                win_w,
                win_h,
            );
            crate::win_utils::set_window_pos_physical(hwnd, ox, oy);
        }
        self.ambient_window_flushed = false;
        if let Ok(mut s) = self.shared.lock() {
            s.backdrop_dirty = true;
        }
    }

    pub(crate) fn set_open(&mut self, open: bool, ctx: &Context) {
        self.set_open_with_focus(open, open, ctx);
    }

    pub(crate) fn set_open_with_focus(&mut self, open: bool, activate_focus: bool, ctx: &Context) {
        let was_open = self.is_open;
        self.is_open = open;
        if open != was_open {
            crate::sound_cues::play_cue_if_enabled(
                &self.config.sounds,
                if open {
                    crate::sound_cues::SoundCue::Open
                } else {
                    crate::sound_cues::SoundCue::Close
                },
            );
        }
        self.is_open_flag.store(open, Ordering::Relaxed);
        if let Ok(mut s) = self.shared.lock() {
            s.is_open = open;
            s.launched_game_focused = false;
            if open {
                s.window_hidden = false;
                s.hidden_at = None;
                s.backdrop_dirty = true;
            }
        }
        if open {
            self.telemetry.mark_hotkey_summon_requested();
            if self.ambient_pill_active || self.ambient_fs_suppressed || self.ambient_window_flushed {
                self.restore_dock_window_pos();
                self.ambient_pill_active = false;
                self.ambient_reveal_at = None;
                self.ambient_pill_alpha = 0.0;
                self.ambient_hover_t = 0.0;
                self.ambient_fs_suppressed = false;
                if let Ok(mut s) = self.shared.lock() {
                    s.ambient_pill_active = false;
                    s.ambient_pill_suppressed = false;
                }
            }
            self.window_hidden = false;
            let root_hw = self.hwnd_raw.load(Ordering::Relaxed);
            if root_hw != 0 {
                unsafe {
                    let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(
                        crate::win_utils::hwnd_from_isize(root_hw),
                        windows::Win32::Graphics::Gdi::HRGN::default(),
                        true,
                    );
                }
            }
            self.open_anim_start = Instant::now();
            self.launching = None;
            self.roulette = None;
            self.search_query.clear();
            let mut moved_monitor = false;
            if self.config.smart_monitor_summon {
                if let Some(pt) = cursor_pos() {
                    let cur_w = work_area_for_point(self.anchor_center_x, self.anchor_center_y);
                    let target_w = work_area_for_point(pt.x, pt.y);
                    if cur_w.left != target_w.left
                        || cur_w.top != target_w.top
                        || cur_w.right != target_w.right
                        || cur_w.bottom != target_w.bottom
                    {
                        let dpi = monitor_dpi_scale_for_point(pt.x, pt.y);
                        let gap_phys = (SCREEN_GAP_LOGICAL * dpi).round() as i32;
                        match self.dock_edge {
                            DockEdge::Bottom => {
                                self.anchor_center_x = (target_w.left + target_w.right) / 2;
                                self.anchor_center_y = target_w.bottom - gap_phys;
                            }
                            DockEdge::Left => {
                                self.anchor_center_x = target_w.left + gap_phys;
                                self.anchor_center_y = (target_w.top + target_w.bottom) / 2;
                            }
                            DockEdge::Right => {
                                self.anchor_center_x = target_w.right - gap_phys;
                                self.anchor_center_y = (target_w.top + target_w.bottom) / 2;
                            }
                        }
                        moved_monitor = true;
                    }
                }
            }
            self.capture_backdrop_now();
            self.apply_window_geometry(ctx, moved_monitor);
            raise_topmost(self.hwnd_raw.load(Ordering::Relaxed), activate_focus);
        } else {
            self.opened_by_edge = false;
            self.cursor_entered_since_open = false;
            self.auto_hide_leave_since = None;
            self.entry_menu = None;
            self.entry_menu_closing = false;
            self.dock_menu_pos = None;
            self.dock_menu_closing = false;
            self.dock_menu_glass_mode = false;
            self.dock_menu_sgdb_mode = false;
            self.playtime_dashboard_open = false;
            self.open_stack = None;
            self.collections_pill_reveal_until = None;
            self.collections_pill_anim = 0.0;
            self.collections_pill_hovered = false;
            self.recording_hotkey = false;
            self.gamepad_focus_idx = None;
            self.launching = None;
            self.roulette = None;
            self.ripple = None;
            self.aura_target_str = 0.0;
            self.search_query.clear();
            self.dragging_anchor = false;
            self.icon_hold_state = None;
            self.icon_drag_reorder = None;
            self.suppress_launch_id = None;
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
            (cw, ch, 0.0, 28.0, 235.0, 26.0)
        } else {
            let (tw, th) = self.target_pill_size();
            (tw, th, 1.0, 0.0, 260.0, 21.0)
        };

        let (w_m, h_m, a_m, s_m) = if self.config.reduced_motion {
            self.width = target_w;
            self.width_vel = 0.0;
            self.height = target_h;
            self.height_vel = 0.0;
            self.opacity = target_a;
            self.opacity_vel = 0.0;
            self.edge_slide = target_slide;
            self.edge_slide_vel = 0.0;
            (false, false, false, false)
        } else {
            let (op_k, op_d) = if self.is_open { (220.0, 22.0) } else { (185.0, 22.0) };
            (
                spring_step(&mut self.width, &mut self.width_vel, target_w, stiffness, damping, dt),
                spring_step(&mut self.height, &mut self.height_vel, target_h, stiffness, damping, dt),
                crate::ui::helpers::spring_step_norm(
                    &mut self.opacity,
                    &mut self.opacity_vel,
                    target_a,
                    op_k,
                    op_d,
                    dt,
                ),
                spring_step(&mut self.edge_slide, &mut self.edge_slide_vel, target_slide, 220.0, 21.0, dt),
            )
        };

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

    pub(crate) fn sync_passthrough(&mut self, _ctx: &Context) {
        let (vp_w, vp_h) = self.vp_size();
        let pill = self.current_pill_rect();
        let mut active = if self.entry_menu.is_some()
            || self.dock_menu_pos.is_some()
            || self.scan_picker.is_some()
            || self.playtime_dashboard_open
            || self.open_stack.is_some()
            || self.collections_pill_anim > 0.02
        {
            Rect::from_min_max(Pos2::ZERO, Pos2::new(vp_w, vp_h))
        } else {
            pill.expand(18.0)
        };
        if let Some(np_rect) = self.now_playing_rect {
            if !self.running_ids_cache.is_empty() {
                active = active.union(np_rect.expand(12.0));
            }
        }
        if let Some(aux_rect) = self.aux_strip_rect {
            active = active.union(aux_rect.expand(8.0));
        }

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
            || self.icon_drag_reorder.is_some()
            || self.icon_hold_state.is_some()
            || self.entry_menu.is_some()
            || self.dock_menu_pos.is_some()
            || self.scan_picker.is_some()
            || self.playtime_dashboard_open
            || self.open_stack.is_some()
            || (self.collections_pill_anim > 0.05 && self.collections_pill_hovered)
        {
            false
        } else if !self.is_open {
            true
        } else {
            !cursor_inside
        };

        // Toggle WS_EX_TRANSPARENT | WS_EX_LAYERED + WS_EX_TOOLWINDOW directly;
        // `set_mouse_passthrough` reads GWL_EXSTYLE and is a no-op when already in sync,
        // so any post-creation style reset by winit is healed on the very next frame.
        set_mouse_passthrough(self.hwnd_raw.load(Ordering::Relaxed), passthrough);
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
                crate::win_utils::apply_native_dwm_backdrop(hwnd, false);
                self.apply_window_geometry(ctx, false);
                raise_topmost(hwnd, false);
                self.positioned_hwnd = true;
            }
        }

        let now = Instant::now();
        let since_prev = now.saturating_duration_since(self.last_frame_time);
        // True cross-refresh frame pacer: eframe 0.31 / winit on 120–240 Hz monitors can bypass
        // request_repaint_after(16ms) during continuous PointerMoved/hover sweeps and lock to full
        // monitor refresh (e.g. 180 FPS = 3x unnecessary transparent SwapBuffers + DWM composites).
        // Pace continuous open-dock frames cleanly to ~60 FPS (~30 FPS in Eco Game Mode) while
        // keeping clicks, keys, wheel scrolling, dragging, and SW_HIDE unthrottled.
        if (self.is_open || self.ambient_pill_active)
            && !self.window_hidden
            && !self.dragging_anchor
            && self.icon_drag_reorder.is_none()
        {
            let has_instant_input = ctx.input(|i| {
                i.pointer.any_pressed()
                    || i.pointer.any_released()
                    || i.events.iter().any(|ev| {
                        matches!(
                            ev,
                            egui::Event::Key { .. }
                                | egui::Event::Text(_)
                                | egui::Event::PointerButton { .. }
                        )
                    })
            });
            let budget = if self.ambient_pill_active || self.game_mode_active {
                Duration::from_micros(32_500)
            } else {
                Duration::from_micros(16_000)
            };
            if !has_instant_input && since_prev < budget {
                let rem = budget.saturating_sub(since_prev);
                let wait = rem.min(Duration::from_millis(28));
                if wait >= Duration::from_millis(2) {
                    std::thread::sleep(wait);
                }
            }
        }
        let now = Instant::now();
        let dt = (now - self.last_frame_time).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame_time = now;

        self.drain_shell_and_playtime(ctx);
        self.drain_update_check(ctx);
        self.drain_scan_results(ctx);
        self.drain_detected_games(ctx);
        self.notch_native
            .register_dock_wake(ctx, self.hwnd_raw.load(Ordering::Relaxed));
        let (notch_cfg_changed, open_discord_settings) = self.notch_native.drain_events(&mut self.config);
        if notch_cfg_changed {
            let _ = save_config(&self.config);
        }
        if open_discord_settings {
            let hw = self.hwnd_raw.load(Ordering::Relaxed);
            if hw != 0 {
                unsafe {
                    let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(
                        crate::win_utils::hwnd_from_isize(hw),
                        windows::Win32::Graphics::Gdi::HRGN::default(),
                        true,
                    );
                }
                show_window_after_capture(hw);
                set_mouse_passthrough(hw, false);
                raise_topmost(hw, true);
            }
            self.window_hidden = false;
            self.dock_menu_closing = false;
            self.dock_menu_anim = 1.0;
            self.dock_menu_glass_mode = false;
            self.dock_menu_sgdb_mode = false;
            self.entry_menu = None;
            self.entry_menu_closing = false;
            self.scan_picker = None;
            self.playtime_dashboard_open = false;
            self.open_stack = None;
            self.set_open(true, ctx);
            self.opacity = 1.0;
            self.settings_tab = SettingsTab::Discord;
            self.settings_search.clear();
            let (vw, vh) = self.vp_size();
            self.dock_menu_pos = Some(Pos2::new(vw * 0.5, vh * 0.5));
            ctx.request_repaint();
        }
        self.notch_native.sync_from_config(&self.config);
        if self.is_open && self.opacity > 0.05 {
            self.telemetry.mark_hotkey_visible_rendered();
        }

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
            if self.is_open || self.opacity > 0.015 {
                ctx.request_repaint();
            }
        }

        // Drain captured gamepad summon combo (from combo recorder)
        let captured_pad = self
            .gamepad
            .captured_combo
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        if let Some(new_mask) = captured_pad {
            self.config.gamepad_summon_mask = new_mask;
            let _ = save_config(&self.config);
            let fam = self
                .gamepad
                .connected_family
                .lock()
                .ok()
                .and_then(|g| *g)
                .unwrap_or(gamepad::ControllerFamily::Xbox);
            let combo_str = fam.format_combo(new_mask);
            let lang = self.config.language;
            self.toast = Some((
                format!("{} {combo_str}", i18n::tr(lang, "Gamepad combo:", "اختصار اليد:")),
                Instant::now(),
            ));
            if self.is_open || self.opacity > 0.015 {
                ctx.request_repaint();
            }
        }

        // Drain multi-controller actions (XInput Xbox + HID PlayStation / Switch Pro / Generic)
        let gp_actions: Vec<GamepadAction> = self
            .gamepad
            .queue
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        if !gp_actions.is_empty() {
            let mut order_ids: Vec<String> = self
                .visible_games()
                .into_iter()
                .filter(|e| !e.category.is_separator())
                .map(|e| e.id)
                .collect();
            for e in &self.config.entries {
                if e.category.is_utility() {
                    order_ids.push(e.id.clone());
                }
            }
            let total = order_ids.len();
            for act in gp_actions {
                match act {
                    GamepadAction::Toggle => {
                        let next = !self.is_open;
                        self.opened_by_edge = false;
                        self.cursor_entered_since_open = false;
                        self.auto_hide_leave_since = None;
                        self.set_open(next, ctx);
                    }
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
                    GamepadAction::PrevProfile => {
                        self.cycle_dock_profile(false, ctx);
                    }
                    GamepadAction::NextProfile => {
                        self.cycle_dock_profile(true, ctx);
                    }
                    _ => {}
                }
            }
            if self.is_open || self.opacity > 0.015 {
                ctx.request_repaint();
            }
        }

        // Keep SharedState dock_edge, anchor_phys & overlay_open synced, and re-capture
        // backdrop cleanly whenever the window regains OS focus after another dialog/app.
        let now_focused = ctx.input(|i| i.focused);
        if now_focused && !self.was_focused && self.is_open {
            self.capture_backdrop_now();
        }
        self.was_focused = now_focused;
        let overlay_open = self.dock_menu_pos.is_some()
            || self.entry_menu.is_some()
            || self.scan_picker.is_some()
            || self.playtime_dashboard_open
            || self.open_stack.is_some();
        if let Ok(mut s) = self.shared.lock() {
            s.dock_edge = self.dock_edge;
            s.anchor_phys = (self.anchor_center_x, self.anchor_center_y);
            s.overlay_open = overlay_open;
        }

        // Ambient Edge Auto-Hide:
        // - Keeps dock open while cursor is on the pill OR in the edge-to-pill bridge corridor
        //   (so revealing from the bottom taskbar edge never flickers closed while moving up).
        // - Manual summons (Alt+G / tray / controller) stay open for keyboard/controller nav
        //   until either dismissed manually OR the cursor enters the dock and later leaves.
        // - Always schedules a single wakeup at the end of the 900ms grace period so the dock
        //   never gets stuck visible after opening springs settle.
        if self.config.auto_hide_edge
            && self.is_open
            && self.entry_menu.is_none()
            && self.dock_menu_pos.is_none()
            && self.scan_picker.is_none()
            && !self.scanning_pc.load(Ordering::Relaxed)
            && !self.pending_browse
            && !self.pending_browse_folder
            && !self.playtime_dashboard_open
            && self.open_stack.is_none()
            && !self.dragging_anchor
            && self.icon_drag_reorder.is_none()
            && self.search_query.is_empty()
            && self.launching.is_none()
        {
            let mut in_keep_zone = self.cursor_inside_local.load(Ordering::Relaxed);
            if !in_keep_zone {
                let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
                if let (Some(pt), Some(win_rc)) = (cursor_pos(), window_rect_physical(hwnd)) {
                    let (vp_w, vp_h) = self.vp_size();
                    let sx = (win_rc.2 - win_rc.0).max(1) as f32 / vp_w.max(1.0);
                    let sy = (win_rc.3 - win_rc.1).max(1) as f32 / vp_h.max(1.0);
                    let pill = self.current_pill_rect();
                    let pill_phys = (
                        win_rc.0 + (pill.min.x * sx).floor() as i32,
                        win_rc.1 + (pill.min.y * sy).floor() as i32,
                        win_rc.0 + (pill.max.x * sx).ceil() as i32,
                        win_rc.1 + (pill.max.y * sy).ceil() as i32,
                    );
                    let mon = monitor_bounds_for_point(self.anchor_center_x, self.anchor_center_y);
                    let margin_px = (22.0 * sx).round() as i32;
                    in_keep_zone = is_cursor_in_auto_hide_keep_zone(
                        pt.x,
                        pt.y,
                        mon,
                        pill_phys,
                        self.dock_edge,
                        margin_px,
                    );
                }
            }

            if in_keep_zone {
                self.cursor_entered_since_open = true;
                self.auto_hide_leave_since = None;
            } else if self.opened_by_edge || self.cursor_entered_since_open {
                let grace = Duration::from_millis(900);
                let open_elapsed = self.open_anim_start.elapsed();
                if open_elapsed < grace {
                    self.auto_hide_leave_since = None;
                    let wait = grace.saturating_sub(open_elapsed) + Duration::from_millis(25);
                    ctx.request_repaint_after(wait);
                } else {
                    let since = *self.auto_hide_leave_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= Duration::from_millis(650) {
                        self.auto_hide_leave_since = None;
                        self.set_open(false, ctx);
                    } else {
                        ctx.request_repaint_after(Duration::from_millis(80));
                    }
                }
            } else {
                self.auto_hide_leave_since = None;
            }
        } else {
            self.auto_hide_leave_since = None;
        }

        if self.pending_browse {
            self.pending_browse = false;
            self.open_file_browser(ctx);
        }
        if self.pending_browse_folder {
            self.pending_browse_folder = false;
            self.open_folder_browser(ctx);
        }

        if self.pending_quit {
            let _ = save_config(&self.config);
            self.flush_live_sessions_now();
            crate::discord_ipc::shutdown_async();
            crate::win_utils::request_app_shutdown();
            ctx.send_viewport_cmd(ViewportCommand::Close);
            // Guaranteed exit fallback if eframe/winit stalls closing a hidden SW_HIDE window.
            let _ = std::thread::Builder::new()
                .name("prismdeck-exit-guard".to_string())
                .spawn(|| {
                    std::thread::sleep(Duration::from_millis(550));
                    std::process::exit(0);
                });
            return;
        }

        // When completely faded out, either:
        //  (A) Rest as a slim, theme-matched liquid-glass **Ambient Edge Pill** at the screen edge
        //      (default when `auto_hide_edge` is ON and not suppressed by a fullscreen game), OR
        //  (B) Truly `SW_HIDE` the OS window -> literal 0.00% CPU/GPU usage!
        if !self.is_open && self.opacity <= 0.015 {
            let pill_mode_enabled = self.config.auto_hide_edge
                && self.config.ambient_hide_mode == crate::storage::AmbientHideMode::EdgePill;
            let tracked_exes: Vec<String> = self
                .config
                .entries
                .iter()
                .filter(|e| e.category.is_game())
                .filter_map(|e| e.exe_name.clone().or_else(|| e.tracked_process.clone()))
                .map(|s| s.to_ascii_lowercase())
                .collect();
            let spot_hovered = self
                .shared
                .lock()
                .map(|s| s.ambient_spot_hovered)
                .unwrap_or(false);
            if let Ok(mut s) = self.shared.lock() {
                s.ambient_want_pill = pill_mode_enabled;
                s.ambient_pill_trigger = self.config.ambient_pill_trigger;
                s.ambient_trigger_half_px = self.config.ambient_trigger_half_px.clamp(40, 600);
                s.ambient_pill_show = self.config.ambient_pill_show;
                s.tracked_game_exes = tracked_exes.clone();
            }

            // Always automatically hide the Ambient Edge Pill while playing ANY game
            // (exclusive fullscreen, borderless fullscreen, or foreground tracked game) OR when
            // heavy GPU load is active (>= 65%) — NOT optional, and auto-restores in capture.rs!
            if pill_mode_enabled {
                if self.last_ambient_fs_check.elapsed() >= Duration::from_millis(750) || !self.ambient_pill_active {
                    self.last_ambient_fs_check = Instant::now();
                    let own_hwnd = self.hwnd_raw.load(Ordering::Relaxed);
                    let heavy_gpu = self
                        .shared
                        .lock()
                        .map(|s| s.heavy_gpu_active)
                        .unwrap_or(false);
                    self.ambient_fs_suppressed = heavy_gpu
                        || crate::win_utils::is_game_active_foreground(own_hwnd, &tracked_exes);
                }
            } else {
                self.ambient_fs_suppressed = false;
            }
            if let Ok(mut s) = self.shared.lock() {
                s.ambient_pill_suppressed = self.ambient_fs_suppressed;
            }

            // Honor `AmbientPillShow`: Always / MusicOnly / HoverSpot!
            let show_condition = match self.config.ambient_pill_show {
                crate::storage::AmbientPillShow::Always => true,
                crate::storage::AmbientPillShow::MusicOnly => {
                    if pill_mode_enabled && !self.ambient_fs_suppressed {
                        let _ = self.audio_monitor.poll_if_due_rate(
                            true,
                            self.config.audio_reactive_sensitivity,
                            50,
                            500,
                        );
                        self.audio_monitor.snapshot.active
                            || self.audio_monitor.snapshot.level > 0.015
                    } else {
                        false
                    }
                }
                crate::storage::AmbientPillShow::HoverSpot => spot_hovered,
            };

            let want_edge_pill = pill_mode_enabled && !self.ambient_fs_suppressed && show_condition;
            // Smooth fade-out ONLY for calm non-game hides (`HoverSpot` leave / `MusicOnly` pause).
            // Game suppression hides instantaneously to free GPU immediately.
            let fading_out_pill = !want_edge_pill
                && pill_mode_enabled
                && !self.ambient_fs_suppressed
                && self.ambient_pill_active
                && self.ambient_pill_alpha > 0.015;

            if want_edge_pill || fading_out_pill {
                let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
                if self.window_hidden {
                    self.window_hidden = false;
                    show_window_after_capture(hwnd);
                }
                let want_flush = self.config.ambient_pill_placement
                    == crate::storage::AmbientPillPlacement::Flush;
                if want_flush != self.ambient_window_flushed {
                    if want_flush {
                        self.move_dock_window_flush();
                    } else {
                        self.restore_dock_window_pos();
                    }
                }
                if !self.ambient_pill_active {
                    self.ambient_pill_active = true;
                    self.ambient_reveal_at = Some(Instant::now());
                    self.ambient_pill_alpha = if self.config.reduced_motion { 1.0 } else { 0.0 };
                    self.ambient_hover_t = 0.0;
                    self.opacity = 0.0;
                    self.opacity_vel = 0.0;
                    self.width_vel = 0.0;
                    self.height_vel = 0.0;
                    self.edge_slide_vel = 0.0;
                    self.aura_strength = 0.0;
                    self.ripple = None;
                    self.tile_monitor.on_dock_hidden();
                    self.hub.on_dock_hidden();
                    self.dwm_thumb.hide();
                    self.running_windows.clear_on_hide();
                    if let Ok(mut s) = self.shared.lock() {
                        s.window_hidden = false;
                        s.ambient_pill_active = true;
                        s.ambient_pill_suppressed = false;
                        s.backdrop_dirty = true;
                        s.hidden_at = Some(Instant::now());
                    }
                }
                let target_alpha = if want_edge_pill { 1.0_f32 } else { 0.0_f32 };
                let alpha_anim = if self.config.reduced_motion {
                    self.ambient_pill_alpha = target_alpha;
                    false
                } else {
                    let rate = if want_edge_pill { 4.8 } else { 4.2 };
                    let diff = target_alpha - self.ambient_pill_alpha;
                    if diff.abs() > 0.006 {
                        self.ambient_pill_alpha =
                            (self.ambient_pill_alpha + diff.signum() * (rate * dt).min(diff.abs()))
                                .clamp(0.0, 1.0);
                        true
                    } else {
                        self.ambient_pill_alpha = target_alpha;
                        false
                    }
                };
                let audio_wait = self.audio_monitor.poll_if_due_rate(
                    self.config.audio_reactive,
                    self.config.audio_reactive_sensitivity,
                    33,  // silky ~30 FPS only while music is actively playing
                    400, // ~2.5 Hz whisper check when silent (~0.00% GPU!)
                );
                let mut pill_rect = Rect::NOTHING;
                let mut clicked_pill = false;
                let mut pill_anim = false;
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let (pr, clicked, anim) = self.draw_ambient_edge_pill(ui);
                        pill_rect = pr;
                        clicked_pill = clicked;
                        pill_anim = anim;
                    });
                if clicked_pill && want_edge_pill {
                    self.set_open(true, ctx);
                } else {
                    if let Ok(mut s) = self.shared.lock() {
                        s.pill_rect_local = Some([
                            pill_rect.min.x,
                            pill_rect.min.y,
                            pill_rect.max.x,
                            pill_rect.max.y,
                        ]);
                        s.interactive_rect_local = Some([
                            pill_rect.min.x - 6.0,
                            pill_rect.min.y - 6.0,
                            pill_rect.max.x + 6.0,
                            pill_rect.max.y + 6.0,
                        ]);
                    }
                    let cursor_in = self.cursor_inside_local.load(Ordering::Relaxed);
                    set_mouse_passthrough(hwnd, !cursor_in || fading_out_pill);
                    let wait = if pill_anim || alpha_anim {
                        Duration::from_millis(16)
                    } else if self.config.glass_theme.is_flowing() {
                        Duration::from_millis(62)
                    } else {
                        audio_wait
                            .map(|w| w.min(Duration::from_millis(160)))
                            .unwrap_or(Duration::from_millis(160))
                    };
                    ctx.request_repaint_after(wait);
                }
                return;
            }

            if self.ambient_window_flushed {
                self.restore_dock_window_pos();
            }
            if self.ambient_pill_active {
                self.ambient_pill_active = false;
                if let Ok(mut s) = self.shared.lock() {
                    s.ambient_pill_active = false;
                }
            }
            if !self.window_hidden {
                self.opacity = 0.0;
                self.opacity_vel = 0.0;
                self.width_vel = 0.0;
                self.height_vel = 0.0;
                self.edge_slide_vel = 0.0;
                self.aura_strength = 0.0;
                self.ripple = None;
                self.window_hidden = true;
                self.tile_monitor.on_dock_hidden();
                self.hub.on_dock_hidden();
                self.dwm_thumb.hide();
                self.running_windows.clear_on_hide();
                if self.config.ambient_pill_show != crate::storage::AmbientPillShow::MusicOnly {
                    self.audio_monitor.on_disabled_or_hidden();
                }
                let root_hw = self.hwnd_raw.load(Ordering::Relaxed);
                hide_window_for_capture(root_hw);
                if let Ok(mut slot) = self.backdrop_slot.lock() {
                    *slot = None;
                }
                if let Ok(mut s) = self.shared.lock() {
                    s.interactive_rect_local = None;
                    s.window_hidden = true;
                    s.ambient_pill_active = false;
                    s.hidden_at = Some(Instant::now());
                }
            }
            if pill_mode_enabled
                && !self.ambient_fs_suppressed
                && self.config.ambient_pill_show == crate::storage::AmbientPillShow::MusicOnly
            {
                ctx.request_repaint_after(Duration::from_millis(700));
            }
            return;
        }
        if self.ambient_window_flushed {
            self.restore_dock_window_pos();
        }
        if self.ambient_pill_active {
            self.ambient_pill_active = false;
            if let Ok(mut s) = self.shared.lock() {
                s.ambient_pill_active = false;
            }
        }

        self.handle_dropped_files(ctx);
        // Raycast-style Instant Type-to-Launch + 1..9 quick-launch when dock is open & no menu is open!
        if self.is_open
            && self.entry_menu.is_none()
            && self.dock_menu_pos.is_none()
            && self.scan_picker.is_none()
            && !self.playtime_dashboard_open
            && self.launching.is_none()
        {
            // Keyboard-only reveal & switch for Collections Pill (`Tab`/`Ctrl+1..9`)
            // and Dock Profiles (`Ctrl+Alt+Left/Right` or `Ctrl+[/]`)
            let (tab_next, tab_prev, prof_next, prof_prev, ctrl_num) = ctx.input(|i| {
                let tab = i.key_pressed(egui::Key::Tab);
                let shift = i.modifiers.shift;
                let ctrl = i.modifiers.ctrl;
                let alt = i.modifiers.alt;
                let p_next = (ctrl && alt && i.key_pressed(egui::Key::ArrowRight))
                    || (ctrl && i.key_pressed(egui::Key::CloseBracket));
                let p_prev = (ctrl && alt && i.key_pressed(egui::Key::ArrowLeft))
                    || (ctrl && i.key_pressed(egui::Key::OpenBracket));
                let num_keys = [
                    egui::Key::Num1, egui::Key::Num2, egui::Key::Num3,
                    egui::Key::Num4, egui::Key::Num5, egui::Key::Num6,
                    egui::Key::Num7, egui::Key::Num8, egui::Key::Num9,
                ];
                let cn = if ctrl && !alt {
                    num_keys.iter().position(|k| i.key_pressed(*k))
                } else {
                    None
                };
                (tab && !shift, tab && shift, p_next, p_prev, cn)
            });
            if prof_next {
                self.cycle_dock_profile(true, ctx);
            } else if prof_prev {
                self.cycle_dock_profile(false, ctx);
            } else if tab_next {
                self.cycle_collection(true);
            } else if tab_prev {
                self.cycle_collection(false);
            } else if let Some(slot) = ctrl_num {
                let tags = self.unique_tags();
                if slot == 0 {
                    self.set_active_collection(None);
                    self.reveal_collections_pill();
                } else if let Some(tag) = tags.get(slot - 1) {
                    self.set_active_collection(Some(tag.clone()));
                    self.reveal_collections_pill();
                }
            }

            let mut enter_launch = false;
            ctx.input(|i| {
                if !i.modifiers.ctrl && !i.modifiers.alt {
                    for ev in &i.events {
                        if let egui::Event::Text(txt) = ev {
                            for ch in txt.chars() {
                                if (ch.is_ascii_alphabetic()
                                    || ch == ' '
                                    || (ch.is_ascii_digit() && !self.search_query.is_empty()))
                                    && self.search_query.len() < 32
                                {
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
            } else if self.search_query.is_empty() && ctrl_num.is_none() {
                let num_keys = [
                    egui::Key::Num1, egui::Key::Num2, egui::Key::Num3,
                    egui::Key::Num4, egui::Key::Num5, egui::Key::Num6,
                    egui::Key::Num7, egui::Key::Num8, egui::Key::Num9,
                ];
                let pressed_slot = ctx.input(|i| {
                    if i.modifiers.ctrl || i.modifiers.alt {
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
        if self.is_open && self.opacity > 0.1 {
            self.running_windows
                .poll_if_due(self.hwnd_raw.load(Ordering::Relaxed), &self.config.entries);
            // Auto Game Mode (Eco Glass): detect fullscreen 3D app, active tracked game,
            // or heavy GPU 3D load (>= 70%) every 1.5s while open — zero polling when hidden.
            if !self.config.auto_game_mode {
                if self.game_mode_active {
                    self.game_mode_active = false;
                    if let Ok(mut s) = self.shared.lock() {
                        s.game_mode_active = false;
                    }
                }
            } else if self.last_game_mode_check.elapsed() >= Duration::from_millis(1500) {
                self.last_game_mode_check = Instant::now();
                let fullscreen = crate::win_utils::is_fullscreen_app_active();
                let running_game = self.config.entries.iter().any(|e| {
                    e.category.is_game()
                        && (self.running_ids_cache.contains(&e.id)
                            || self.running_windows.matched_by_entry.contains_key(&e.id))
                });
                let heavy_gpu = self
                    .tile_monitor
                    .snapshot
                    .gpu_pct
                    .map(|g| g >= 70.0)
                    .unwrap_or(false);
                let next_gm = fullscreen || running_game || heavy_gpu;
                if next_gm != self.game_mode_active {
                    self.game_mode_active = next_gm;
                    if let Ok(mut s) = self.shared.lock() {
                        s.game_mode_active = next_gm;
                        if !next_gm {
                            s.backdrop_dirty = true;
                        }
                    }
                }
            }
        }
        self.hover_preview_target = None;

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
                self.gamepad.recording_combo.store(false, Ordering::Relaxed);
                self.gamepad.preview_combo.store(0, Ordering::Relaxed);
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
                self.confirm_kill_id = None;
            }
        } else {
            self.entry_menu_anim = 0.0;
            self.entry_menu_closing = false;
        }

        let mut col_anim = false;
        if self.scan_picker.is_some() {
            self.draw_scan_picker(ctx);
        } else if self.playtime_dashboard_open {
            self.draw_playtime_dashboard(ctx);
        } else if self.entry_menu.is_some() {
            self.draw_entry_menu(ctx);
        } else if self.dock_menu_pos.is_some() {
            self.draw_dock_menu(ctx);
        } else if self.is_open && self.opacity > 0.5 && self.launching.is_none() {
            col_anim = self.draw_collections_pill(ctx, dt);
            self.draw_auxiliary_strips(ctx);
            if self.open_stack.is_some() {
                self.draw_stack_popover(ctx);
            }
        }
        self.draw_hover_dwm_preview(ctx);

        if self.config.glass_theme.is_flowing()
            && self.is_open
            && self.opacity > 0.02
            && (self.dock_menu_pos.is_some() || self.entry_menu.is_some())
        {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        self.sync_passthrough(ctx);

        let audio_wait = if self.is_open && self.opacity > 0.1 {
            self.audio_monitor.poll_if_due(
                self.config.audio_reactive,
                self.config.audio_reactive_sensitivity,
            )
        } else {
            None
        };
        if let Some(wait) = audio_wait {
            if self.audio_monitor.snapshot.active {
                ctx.request_repaint_after(wait);
            } else {
                // Lazy idle check when audio is silent so CPU/GPU stay near 0%
                ctx.request_repaint_after(wait);
            }
        }

        let dock_anim = state_anim || spring_anim || ui_anim || menu_anim || col_anim;
        self.telemetry.record_dock_frame(dock_anim);
        if dock_anim {
            // Cap open-dock animations to ~60 FPS (or ~30 FPS in Eco Game Mode to protect game FPS).
            let cap_ms = if self.game_mode_active { 33 } else { 16 };
            ctx.request_repaint_after(Duration::from_millis(cap_ms));
        }
    }
}
