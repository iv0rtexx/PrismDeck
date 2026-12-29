use crate::capture::{self, BgThreadHandles};
use crate::gamepad::{self, GamepadAction, GamepadBridge};
use crate::i18n;
use crate::icons;
use crate::liquid_glass::{capture_screen_rect_rgba, BackdropFrame, LiquidGlassRenderer};
use crate::scanner;
use crate::sessions::{SweepCoordinator, TrackedSession};
use crate::storage::{
    now_unix, save_config, AppConfig, BottomAnchor, CaptureBackend, DockEdge, EntryCategory,
    GameEntry, GlassTheme, SortOrder,
};
use crate::ui::helpers::{
    is_vertical_edge, spring_step, viewport_logical_for_work_area, window_top_left_for,
    ACTION_BTN_SPAN, AUTOSAVE_SECS, CENTER_SNAP_PX, DIVIDER_SPAN, EDGE_MORPH_ZONE_PX, ICON_STEP,
    LAUNCH_PULSE_SECS, MAX_PILL_HORIZ_LEN, MAX_PILL_VERT_LEN, PILL_COLLAPSED_LEN,
    PILL_COLLAPSED_THICK, PILL_EDGE_PAD, PILL_THICKNESS, RIPPLE_SECS, ROULETTE_HOLD_SECS,
    ROULETTE_SPIN_SECS, SCREEN_GAP_LOGICAL,
};
use crate::win_utils::{
    activate_game_audio_device, activate_high_perf_power_plan, apply_stream_visibility,
    apply_tool_window_style, browse_game_file, browse_open_backup_zip, browse_save_backup_zip,
    clamp_bottom_anchor, cursor_pos, focus_window, hide_window_for_capture, is_autostart_enabled,
    is_uri_protocol_registered, launch_entry, monitor_bounds_for_point,
    monitor_dpi_scale_for_point, primary_work_area, raise_topmost, rebind_global_hotkey,
    rebind_quick_resume_hotkey, release_game_audio_device, release_high_perf_power_plan, resolve_dropped_path,
    restore_audio_device_if_active, restore_power_plan_if_active, run_hook_command_async,
    set_autostart_enabled, set_suppress_hotkey_in_fullscreen, set_window_bounds_physical,
    set_window_pos_physical, show_window_after_capture, start_shell_thread, work_area_for_point,
    AudioOutputDevice, ScreenPoint, ShellAction,
};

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
    pub(crate) show_in_streams: bool,
    pub(crate) fullscreen_guard: bool,
    pub(crate) win_key_lock: bool,
    pub(crate) prevent_sleep: bool,
    pub(crate) audio_reactive_rim: bool,
    pub(crate) discord_rpc_enabled: bool,
    pub(crate) audio_peak: f32,
    pub(crate) capture_backend: CaptureBackend,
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

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SettingsTab {
    #[default]
    Appearance,
    Performance,
    Controls,
    Data,
    About,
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
    EditConfigDir,
    EditNotes,
    EditSweeper,
    EditPreLaunch,
    EditPostExit,
    EditAudioDevice,
    EditDisplayAffinity,
    EditCompanionApp,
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
    pub(crate) sweeper: SweepCoordinator,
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
    pub(crate) gamepad: GamepadBridge,
    pub(crate) is_open_flag: Arc<AtomicBool>,
    pub(crate) is_vertical_flag: Arc<AtomicBool>,
    pub(crate) gamepad_focus_idx: Option<usize>,
    pub(crate) cover_art_result: CoverArtResult,
    pub(crate) dock_menu_sgdb_mode: bool,
    pub(crate) dock_menu_collections_mode: bool,
    pub(crate) new_collection_buf: String,
    pub(crate) sgdb_key_buf: String,
    pub(crate) audio_devices_cache: Vec<AudioOutputDevice>,
    pub(crate) uri_protocol_cached: bool,
    pub(crate) pending_export_backup: bool,
    pub(crate) pending_import_backup: bool,
    pub(crate) pending_cli_launch: Option<String>,
    pub(crate) collections_pill_anim: f32,
    pub(crate) collections_pill_reveal_until: Option<Instant>,
    pub(crate) collections_pill_hovered: bool,
    pub(crate) audio_peak_cache: f32,
    pub(crate) playtime_dashboard_open: bool,
    pub(crate) new_preset_buf: String,
    pub(crate) settings_tab: SettingsTab,
    pub(crate) settings_search: String,
    pub(crate) settings_adv_perf: bool,
    pub(crate) settings_adv_data: bool,
    pub(crate) pending_detected_games: Vec<scanner::ScannedCandidate>,
    pub(crate) auto_detect_results:
        Arc<Mutex<Option<(Vec<scanner::ScannedCandidate>, HashSet<String>)>>>,
    pub(crate) auto_detect_running: Arc<AtomicBool>,
    pub(crate) last_auto_detect: Option<Instant>,
    pub(crate) broken_entry_ids: HashSet<String>,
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
    pub(crate) fn new(
        cc: &eframe::CreationContext<'_>,
        mut config: AppConfig,
        initial_cli_launch: Option<String>,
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
            win_key_lock: config.win_key_lock,
            prevent_sleep: config.prevent_sleep,
            audio_reactive_rim: config.audio_reactive_rim,
            discord_rpc_enabled: config.discord_rpc_enabled,
            audio_peak: 0.0,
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

        rebind_quick_resume_hotkey(config.quick_resume_enabled, config.quick_resume_hotkey);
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
                            | ShellAction::QuickResume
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
        let sgdb_key_buf = String::new();
        let initial_active_tag = config.active_collection.clone();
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
            sweeper: SweepCoordinator::new(),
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
            gamepad,
            is_open_flag,
            is_vertical_flag,
            gamepad_focus_idx: None,
            cover_art_result: Arc::new(Mutex::new(None)),
            dock_menu_sgdb_mode: false,
            dock_menu_collections_mode: false,
            new_collection_buf: String::new(),
            sgdb_key_buf,
            audio_devices_cache: Vec::new(),
            uri_protocol_cached: is_uri_protocol_registered(),
            pending_export_backup: false,
            pending_import_backup: false,
            pending_cli_launch: initial_cli_launch,
            collections_pill_anim: 0.0,
            collections_pill_reveal_until: None,
            collections_pill_hovered: false,
            audio_peak_cache: 0.0,
            playtime_dashboard_open: false,
            new_preset_buf: String::new(),
            settings_tab: SettingsTab::Appearance,
            settings_search: String::new(),
            settings_adv_perf: false,
            settings_adv_data: false,
            pending_detected_games: Vec::new(),
            auto_detect_results: Arc::new(Mutex::new(None)),
            auto_detect_running: Arc::new(AtomicBool::new(false)),
            last_auto_detect: None,
            broken_entry_ids: HashSet::new(),
            scan_picker_from_autodetect: false,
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
        crate::auto_categorize::categorize_new_entry(&mut entry);
        let extracted = icons::load_or_extract_icon(&entry);
        entry.accent_rgb = extracted.accent;
        let tex = icons::rgba_to_texture(ctx, &entry.id, &extracted.rgba);
        self.textures.insert(entry.id.clone(), tex);
        self.config.entries.push(entry);
        let _ = save_config(&self.config);
        true
    }

    pub(crate) fn auto_categorize_library(&mut self) {
        let updated = crate::auto_categorize::categorize_library(&mut self.config.entries);
        if updated > 0 {
            let _ = save_config(&self.config);
        }
        let lang = self.config.language;
        let msg = if updated > 0 {
            i18n::tr(
                lang,
                &format!("Auto-categorized {updated} game{}", if updated == 1 { "" } else { "s" }),
                &format!("تم تصنيف {updated} لعبة تلقائياً"),
            )
        } else {
            i18n::tr(
                lang,
                "All games already categorized",
                "جميع الألعاب مصنّفة بالفعل",
            )
        };
        self.toast = Some((msg, Instant::now()));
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

    pub(crate) fn export_backup_flow(&mut self, ctx: &Context) {
        self.entry_menu = None;
        self.dock_menu_pos = None;
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        if let Some(dest) = browse_save_backup_zip(hwnd) {
            match crate::backup::export_backup_zip(&dest, &self.config) {
                Ok(icon_count) => {
                    self.toast = Some((
                        format!("Exported backup ({icon_count} icons)"),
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

    pub(crate) fn import_backup_flow(&mut self, ctx: &Context) {
        self.entry_menu = None;
        self.dock_menu_pos = None;
        let hwnd = self.hwnd_raw.load(Ordering::Relaxed);
        if let Some(src) = browse_open_backup_zip(hwnd) {
            match crate::backup::import_backup_zip(&src) {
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
                        format!("Restored {count} items & {icon_count} icons"),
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

    pub(crate) fn trigger_fast_auto_detect(&mut self, ctx: &Context, force: bool) {
        if !self.config.auto_detect_games {
            return;
        }
        const THROTTLE: Duration = Duration::from_secs(45 * 60);
        if !force {
            if let Some(last) = self.last_auto_detect {
                if last.elapsed() < THROTTLE {
                    return;
                }
            }
        }
        if self.auto_detect_running.swap(true, Ordering::SeqCst) {
            return;
        }
        self.last_auto_detect = Some(Instant::now());
        let existing = self.config.entries.clone();
        let ignored = self.config.ignored_detected_paths.clone();
        let results_arc = Arc::clone(&self.auto_detect_results);
        let running_flag = Arc::clone(&self.auto_detect_running);
        let ctx_bg = ctx.clone();

        std::thread::Builder::new()
            .name("prismdeck-autodetect".to_string())
            .spawn(move || {
                let new_games = scanner::scan_fast_manifests(&existing, &ignored);
                let broken = scanner::detect_broken_entry_ids(&existing);
                if let Ok(mut g) = results_arc.lock() {
                    *g = Some((new_games, broken));
                }
                running_flag.store(false, Ordering::SeqCst);
                ctx_bg.request_repaint();
            })
            .ok();
    }

    pub(crate) fn open_detected_games_picker(&mut self, ctx: &Context) {
        if self.pending_detected_games.is_empty() {
            return;
        }
        let items = std::mem::take(&mut self.pending_detected_games);
        self.entry_menu = None;
        self.dock_menu_pos = None;
        self.scan_filter.clear();
        self.scan_picker = Some(items);
        self.scan_picker_focus = true;
        self.scan_picker_from_autodetect = true;
        focus_window(self.hwnd_raw.load(Ordering::Relaxed));
        ctx.request_repaint();
    }

    pub(crate) fn drain_scan_results(&mut self, ctx: &Context) {
        if let Some((detected, broken)) = self
            .auto_detect_results
            .lock()
            .ok()
            .and_then(|mut g| g.take())
        {
            self.pending_detected_games = detected;
            self.broken_entry_ids = broken;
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

    pub(crate) fn visible_games(&self) -> Vec<GameEntry> {
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut games: Vec<GameEntry> = self
            .config
            .entries
            .iter()
            .filter(|e| e.category == EntryCategory::Game)
            .filter(|e| match self.active_tag.as_deref() {
                Some(t) => e.matches_collection(t),
                None => true,
            })
            .filter(|e| q.is_empty() || e.title.to_ascii_lowercase().contains(&q))
            .cloned()
            .collect();

        // Pinned games always stay at the front; within pinned/unpinned apply SortOrder.
        games.sort_by(|a, b| {
            b.pinned.cmp(&a.pinned).then_with(|| match self.config.sort_order {
                SortOrder::Custom => std::cmp::Ordering::Equal,
                SortOrder::RecentlyPlayed => b
                    .last_played_unix
                    .unwrap_or(0)
                    .cmp(&a.last_played_unix.unwrap_or(0)),
                SortOrder::MostPlayed => b.total_play_secs.cmp(&a.total_play_secs),
                SortOrder::Alphabetical => a
                    .title
                    .to_ascii_lowercase()
                    .cmp(&b.title.to_ascii_lowercase()),
            })
        });
        games
    }

    pub(crate) fn unique_tags(&self) -> Vec<String> {
        let mut out = Vec::new();
        for c in &self.config.collections {
            let trimmed = c.trim();
            if !trimmed.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(trimmed)) {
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

    pub(crate) fn reveal_collections_pill(&mut self) {
        self.collections_pill_reveal_until = Some(Instant::now() + Duration::from_millis(2000));
    }

    pub(crate) fn set_active_collection(&mut self, tag: Option<String>) {
        self.active_tag = tag.clone();
        self.config.active_collection = tag;
        self.scroll_offset = 0.0;
        self.scroll_target = 0.0;
        if self.gamepad_focus_idx.is_some() {
            let count = self.visible_games().len();
            self.gamepad_focus_idx = if count > 0 { Some(0) } else { None };
        }
        let _ = save_config(&self.config);
    }

    pub(crate) fn cycle_collection(&mut self, delta: isize) {
        let tags = self.unique_tags();
        if tags.is_empty() {
            return;
        }
        let total = tags.len() + 1;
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
        self.reveal_collections_pill();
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
            self.audio_peak_cache = s.audio_peak;
            if s.hotkey_ready {
                self.hotkey_warning = !s.hotkey_ok;
            }
            if !s.playtime_deltas.is_empty() {
                let deltas = std::mem::take(&mut s.playtime_deltas);
                let today_key = crate::storage::unix_to_date_key(now_unix());
                for (id, secs) in deltas {
                    if let Some(entry) = self.config.entries.iter_mut().find(|e| e.id == id) {
                        entry.total_play_secs = entry.total_play_secs.saturating_add(secs);
                        entry.last_played_unix = Some(now_unix());
                        *self.config.daily_play_secs.entry(today_key.clone()).or_insert(0) += secs;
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
                ShellAction::QuickResume => {
                    if let Some(last_id) = self
                        .config
                        .entries
                        .iter()
                        .filter(|e| e.category == EntryCategory::Game && e.last_played_unix.is_some())
                        .max_by_key(|e| e.last_played_unix.unwrap_or(0))
                        .map(|e| e.id.clone())
                    {
                        let was_open = self.is_open;
                        let origin = self.current_pill_rect().center();
                        self.launch_game(&last_id, origin);
                        if !was_open {
                            // Keep dock closed/hidden when Quick-Resume is triggered while hidden!
                            self.launching = None;
                            self.set_open(false, ctx);
                        }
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

    pub(crate) fn launch_by_id_or_title(&mut self, query: &str, ctx: &Context) {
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
        self.sweeper.cancel(entry_id);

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
        let hdr_activated = if entry.enable_hdr {
            crate::sys_auto::activate_hdr_for_game(&entry.id)
        } else {
            false
        };
        let display_mode_activated = if let Some(dm) = entry.display_mode {
            crate::sys_auto::activate_display_mode_for_game(&entry.id, dm)
        } else {
            false
        };
        let companion_close_exe = if let Some(ref comp_path) = entry.companion_app {
            let trimmed = comp_path.trim().trim_matches('"');
            if !trimmed.is_empty() && Path::new(trimmed).exists() {
                let mut c = std::process::Command::new(trimmed);
                if let Some(parent) = Path::new(trimmed).parent() {
                    c.current_dir(parent);
                }
                let _ = c.spawn();
                if entry.companion_close_on_exit {
                    Path::new(trimmed)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_ascii_lowercase())
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        let focus_audio_activated = if entry.focus_audio {
            let gexe = entry
                .tracked_process
                .as_deref()
                .or(entry.exe_name.as_deref());
            crate::sys_auto::activate_focus_audio_for_game(&entry.id, gexe)
        } else {
            false
        };
        let auto_backup_save_dir = if entry.auto_backup_saves {
            entry
                .save_dir
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        } else {
            None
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
                            hdr_activated,
                            display_mode_activated,
                            focus_audio_activated,
                            companion_close_exe,
                            auto_backup_save_dir,
                            seen_process_alive: seen_alive,
                            started_at: now,
                            started_unix: start_unix,
                            last_tick_at: now,
                            unflushed_secs: 0,
                        });
                    }
                    self.running_ids_cache.insert(entry.id.clone());
                    self.session_unix_cache.insert(entry.id.clone(), start_unix);
                    if self.config.win_key_lock {
                        crate::sys_auto::sync_win_key_lock(true);
                    }
                    if self.config.prevent_sleep {
                        crate::sys_auto::sync_prevent_sleep(true);
                    }
                } else {
                    if power_activated {
                        release_high_perf_power_plan(&entry.id);
                    }
                    if audio_switched {
                        release_game_audio_device(&entry.id);
                    }
                    if hdr_activated {
                        crate::sys_auto::release_hdr_for_game(&entry.id);
                    }
                    if display_mode_activated {
                        crate::sys_auto::release_display_mode_for_game(&entry.id);
                    }
                    if focus_audio_activated {
                        crate::sys_auto::release_focus_audio_for_game(&entry.id);
                    }
                }

                self.launching = Some(LaunchingInfo {
                    title: entry.title.clone(),
                    accent,
                    started: now,
                });
                if self.config.discord_rpc_enabled {
                    crate::discord_ipc::set_activity_async(entry.title, start_unix);
                }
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
                if hdr_activated {
                    crate::sys_auto::release_hdr_for_game(&entry.id);
                }
                if display_mode_activated {
                    crate::sys_auto::release_display_mode_for_game(&entry.id);
                }
                if focus_audio_activated {
                    crate::sys_auto::release_focus_audio_for_game(&entry.id);
                }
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
            if self.config.smart_monitor_summon {
                if let Some(pt) = cursor_pos() {
                    let wa = work_area_for_point(pt.x, pt.y);
                    let dpi = monitor_dpi_scale_for_point(pt.x, pt.y);
                    let gap_phys = (SCREEN_GAP_LOGICAL * dpi).round() as i32;
                    match self.dock_edge {
                        DockEdge::Bottom => {
                            self.anchor_center_x = (wa.left + wa.right) / 2;
                            self.anchor_center_y = wa.bottom - gap_phys;
                        }
                        DockEdge::Left => {
                            self.anchor_center_x = wa.left + gap_phys;
                            self.anchor_center_y = (wa.top + wa.bottom) / 2;
                        }
                        DockEdge::Right => {
                            self.anchor_center_x = wa.right - gap_phys;
                            self.anchor_center_y = (wa.top + wa.bottom) / 2;
                        }
                    }
                }
            }
            self.apply_window_geometry(ctx, self.config.smart_monitor_summon);
            self.capture_backdrop_now();
            raise_topmost(self.hwnd_raw.load(Ordering::Relaxed), true);
            self.trigger_fast_auto_detect(ctx, false);
        } else {
            self.playtime_dashboard_open = false;
            self.entry_menu = None;
            self.entry_menu_closing = false;
            self.dock_menu_pos = None;
            self.dock_menu_closing = false;
            self.dock_menu_glass_mode = false;
            self.dock_menu_collections_mode = false;
            self.dock_menu_sgdb_mode = false;
            self.recording_hotkey = false;
            self.gamepad_focus_idx = None;
            self.launching = None;
            self.roulette = None;
            self.ripple = None;
            self.aura_target_str = 0.0;
            self.search_query.clear();
            self.dragging_anchor = false;
            self.collections_pill_anim = 0.0;
            self.collections_pill_reveal_until = None;
            self.collections_pill_hovered = false;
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
            if self.entry_menu.is_some()
                || self.dock_menu_pos.is_some()
                || self.scan_picker.is_some()
                || self.playtime_dashboard_open
            {
                Rect::from_min_max(Pos2::ZERO, Pos2::new(vp_w, vp_h))
            } else if self.collections_pill_anim > 0.05 {
                let mut r = pill.expand(22.0);
                match self.dock_edge {
                    DockEdge::Bottom => r.min.y = (r.min.y - 46.0).max(0.0),
                    DockEdge::Left => r.max.x = (r.max.x + 150.0).min(vp_w),
                    DockEdge::Right => r.min.x = (r.min.x - 150.0).max(0.0),
                }
                r
            } else {
                pill.expand(22.0)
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
            || self.playtime_dashboard_open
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
        restore_power_plan_if_active();
        restore_audio_device_if_active();
        crate::sys_auto::restore_all_on_exit();
        crate::discord_ipc::clear_activity_async();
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
        crate::sys_auto::restore_all_on_exit();
        crate::discord_ipc::clear_activity_async();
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
                self.trigger_fast_auto_detect(ctx, true);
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
            ctx.request_repaint();
        }

        // Drain multi-controller actions (XInput Xbox + HID PlayStation / Switch Pro / Generic)
        let gp_actions: Vec<GamepadAction> = self
            .gamepad
            .queue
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

            if tab_delta != 0 {
                self.cycle_collection(tab_delta);
            } else if let Some(slot) = ctrl_num_slot {
                if slot == 0 {
                    self.set_active_collection(None);
                    self.reveal_collections_pill();
                } else {
                    let tags = self.unique_tags();
                    if let Some(tag) = tags.get(slot - 1) {
                        self.set_active_collection(Some(tag.clone()));
                        self.reveal_collections_pill();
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
            }
        } else {
            self.entry_menu_anim = 0.0;
            self.entry_menu_closing = false;
        }

        if self.scan_picker.is_some() {
            self.draw_scan_picker(ctx);
        } else if self.playtime_dashboard_open {
            self.draw_playtime_dashboard(ctx);
        } else if self.entry_menu.is_some() {
            self.draw_entry_menu(ctx);
        } else if self.dock_menu_pos.is_some() {
            self.draw_dock_menu(ctx);
        } else if self.is_open && self.opacity > 0.5 && self.launching.is_none() {
            let pill_anim = self.draw_collections_pill(ctx, dt);
            menu_anim |= pill_anim;
            self.draw_auxiliary_strips(ctx);
        }

        if self.config.glass_theme == GlassTheme::Aurora
            && (self.dock_menu_pos.is_some() || self.entry_menu.is_some())
        {
            ctx.request_repaint_after(Duration::from_millis(125));
        }

        self.sync_passthrough(ctx);

        if state_anim || spring_anim || ui_anim || menu_anim {
            // Cap open-dock animations to ~60 FPS instead of spinning 144/180 Hz transparent swapchains!
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}
