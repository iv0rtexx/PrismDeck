//! Independent Native Win32 + Direct3D 11 + Direct2D + DirectComposition Notch Service.
//!
//! Runs on its own dedicated OS thread (`prismdeck-notch-native`), 100% decoupled from
//! `eframe`'s bottom dock window:
//! - **ZERO black box** in `Win+Shift+S`, OBS, Discord, ShareX, or live desktop
//! - **ZERO `Alt+G` FPS drop** — full native 180 Hz vblank smoothness
//! - **Ignores screenshot overlays** (`Win+Shift+S` / Snipping Tool / ShareX) so the Notch never blinks out!
//! - **Automatic behaviors**: 12h clock, synced lyrics, and game auto-hide always run automatically
//! - **Sleek wide side-by-side Music + Lyrics** + **clean Notch Studio with Custom Color picker**
//! - **Right-click Normal ↔ Strip mode**: right-clicking switches between normal pill and a sleek
//!   `164×11px` strip. While in Strip mode, hovering `0.4s` (or clicking) peeks the notch open,
//!   and leaving always tucks it right back into the strip until you right-click again!

pub mod gfx;
pub mod imaging;
pub mod notifications;
pub mod panels;
pub mod render;
pub mod window;

use crate::discord_voice::{self, VoiceCommand};
use crate::hub_engine::{
    cycle_smtc_session, fetch_lrclib_lyrics_cached, fetch_smtc_now_playing, send_media_key,
    send_smtc_seek, send_smtc_transport, FocusTimer, LyricsFetchResult, LyricsLine, MediaCommand,
    NowPlayingInfo,
};
use crate::motion::{content_reveal_alpha, MotionTelemetry, Spring, SpringPreset};
use crate::notch_native::gfx::{FRect, Renderer};
use crate::notch_native::imaging::rgba_to_pbgra;
use crate::notch_native::notifications::{lookup_app_icon_pbgra, notif_icon_key, open_notification_app, NotificationWatcher};
use crate::notch_native::panels::{
    extract_dropped_files, focus_or_launch_discord, launch_uri, open_captures_folder, open_path,
    pick_files_dialog, poll_call_status, read_clipboard_preview, reveal_in_explorer,
    scan_local_clips, set_mic_muted, set_output_muted, CallStatus, ClipCard, ShelfEntry,
};
use crate::notch_native::render::{
    hsv_to_rgb_u8, render_notch, rgb_to_hex, DrawSnapshot, HitAction, HitTarget, NotifHistoryItem,
    NotchPanel, NotchToast, CUSTOM_QUICK_HEX,
};
use crate::notch_native::window::{
    apply_capture_affinity, create_notch_windows, enable_layered_fallback, keep_notch_topmost,
    set_keyboard_focus_mode, set_windows_visible, HitMask,
};
use crate::storage::{AppConfig, NotchShape, NotchTheme, TodoItem};
use crate::win_utils::{
    is_fullscreen_app_active, is_game_active_foreground, is_screenshot_overlay_foreground,
    monitor_dpi_scale_for_point, primary_work_area,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DispatchMessageW, KillTimer, MsgWaitForMultipleObjectsEx, PeekMessageW,
    SetTimer, TranslateMessage, HTTRANSPARENT, MA_NOACTIVATE, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE,
    QS_ALLINPUT, WM_CHAR, WM_DROPFILES, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_RBUTTONDOWN, WM_TIMER,
};

const VP_W: f32 = 700.0;
const VP_H: f32 = 540.0;
const STEALTH_HOVER_PEEK_SECS: f32 = 0.40;

#[derive(Clone, Debug)]
pub enum NotchConfigEvent {
    SetShape(NotchShape),
    SetTheme(NotchTheme),
    SetCustomHex(String),
    SetStealth(bool),
    SetClickToOpen(bool),
    SetFlowMode(u8),
    SetGlassDensity(u8),
    SetTodos(String, Vec<TodoItem>),
    OpenDiscordSettings,
}

#[derive(Clone)]
pub struct SharedNotchState {
    pub enabled: bool,
    pub shape: NotchShape,
    pub theme: NotchTheme,
    pub custom_hex: String,
    pub stealth: bool,
    pub click_to_open: bool,
    pub flow_mode: u8,
    pub glass_density: u8,
    pub reduced_motion: bool,
    pub show_in_streams: bool,
    pub active_profile: String,
    pub todos: Vec<TodoItem>,
    pub tracked_exes: Vec<String>,
    pub shutdown: bool,
    pub events: VecDeque<NotchConfigEvent>,
    pub revision: u64,
    pub dock_ctx: Option<egui::Context>,
    pub dock_hwnd: isize,
}

impl SharedNotchState {
    fn from_config(cfg: &AppConfig) -> Self {
        let profile = cfg.active_profile.clone();
        let todos = cfg.todos_by_profile.get(&profile).cloned().unwrap_or_default();
        let tracked_exes = cfg
            .entries
            .iter()
            .filter(|e| e.category.is_game())
            .filter_map(|e| e.tracked_process.clone().or_else(|| e.exe_name.clone()))
            .collect();
        Self {
            enabled: cfg.notch_enabled,
            shape: cfg.notch_shape,
            theme: cfg.notch_theme,
            custom_hex: cfg.notch_custom_hex.clone(),
            stealth: cfg.notch_stealth,
            click_to_open: cfg.notch_click_to_open,
            flow_mode: cfg.notch_flow_mode.min(2),
            glass_density: cfg.notch_glass_density.min(2),
            reduced_motion: cfg.reduced_motion,
            show_in_streams: cfg.show_in_streams,
            active_profile: profile,
            todos,
            tracked_exes,
            shutdown: false,
            events: VecDeque::new(),
            revision: 1,
            dock_ctx: None,
            dock_hwnd: 0,
        }
    }
}

/// Handle held by `PrismDeckApp` to sync config changes and receive Notch edits.
pub struct NotchServiceHandle {
    shared: Arc<Mutex<SharedNotchState>>,
    last_sent_sig: (bool, NotchShape, NotchTheme, String, bool, bool, u8, u8, bool, bool, String, usize),
    _thread: Option<std::thread::JoinHandle<()>>,
}

impl NotchServiceHandle {
    pub fn start(cfg: &AppConfig, bench_mode: bool) -> Self {
        let shared = Arc::new(Mutex::new(SharedNotchState::from_config(cfg)));
        let shared_t = Arc::clone(&shared);
        let sig = Self::config_sig(cfg);
        let thread = std::thread::Builder::new()
            .name("prismdeck-notch-native".into())
            .spawn(move || run_notch_thread(shared_t, bench_mode))
            .ok();
        Self {
            shared,
            last_sent_sig: sig,
            _thread: thread,
        }
    }

    fn config_sig(cfg: &AppConfig) -> (bool, NotchShape, NotchTheme, String, bool, bool, u8, u8, bool, bool, String, usize) {
        let todo_len = cfg
            .todos_by_profile
            .get(&cfg.active_profile)
            .map(|v| v.len())
            .unwrap_or(0);
        (
            cfg.notch_enabled,
            cfg.notch_shape,
            cfg.notch_theme,
            cfg.notch_custom_hex.clone(),
            cfg.notch_stealth,
            cfg.notch_click_to_open,
            cfg.notch_flow_mode.min(2),
            cfg.notch_glass_density.min(2),
            cfg.reduced_motion,
            cfg.show_in_streams,
            cfg.active_profile.clone(),
            todo_len,
        )
    }

    pub fn register_dock_wake(&mut self, ctx: &egui::Context, hwnd: isize) {
        if let Ok(mut g) = self.shared.lock() {
            if g.dock_hwnd != hwnd || g.dock_ctx.is_none() {
                g.dock_hwnd = hwnd;
                g.dock_ctx = Some(ctx.clone());
            }
        }
    }

    pub fn sync_from_config(&mut self, cfg: &AppConfig) {
        let sig = Self::config_sig(cfg);
        if sig == self.last_sent_sig {
            return;
        }
        self.last_sent_sig = sig;
        if let Ok(mut g) = self.shared.lock() {
            g.enabled = cfg.notch_enabled;
            g.shape = cfg.notch_shape;
            g.theme = cfg.notch_theme;
            g.custom_hex = cfg.notch_custom_hex.clone();
            g.stealth = cfg.notch_stealth;
            g.click_to_open = cfg.notch_click_to_open;
            g.flow_mode = cfg.notch_flow_mode.min(2);
            g.glass_density = cfg.notch_glass_density.min(2);
            g.reduced_motion = cfg.reduced_motion;
            g.show_in_streams = cfg.show_in_streams;
            if g.active_profile != cfg.active_profile {
                g.active_profile = cfg.active_profile.clone();
                g.todos = cfg.todos_by_profile.get(&cfg.active_profile).cloned().unwrap_or_default();
            }
            g.tracked_exes = cfg
                .entries
                .iter()
                .filter(|e| e.category.is_game())
                .filter_map(|e| e.tracked_process.clone().or_else(|| e.exe_name.clone()))
                .collect();
            g.revision = g.revision.wrapping_add(1);
        }
    }

    pub fn drain_events(&mut self, cfg: &mut AppConfig) -> (bool, bool) {
        let evs: Vec<NotchConfigEvent> = self
            .shared
            .lock()
            .map(|mut g| g.events.drain(..).collect())
            .unwrap_or_default();
        if evs.is_empty() {
            return (false, false);
        }
        let mut cfg_changed = false;
        let mut open_discord_settings = false;
        for ev in evs {
            match ev {
                NotchConfigEvent::SetShape(s) => {
                    cfg.notch_shape = s;
                    cfg_changed = true;
                }
                NotchConfigEvent::SetTheme(t) => {
                    cfg.notch_theme = t;
                    cfg_changed = true;
                }
                NotchConfigEvent::SetCustomHex(h) => {
                    cfg.notch_custom_hex = h;
                    cfg_changed = true;
                }
                NotchConfigEvent::SetStealth(v) => {
                    cfg.notch_stealth = v;
                    cfg_changed = true;
                }
                NotchConfigEvent::SetClickToOpen(v) => {
                    cfg.notch_click_to_open = v;
                    cfg_changed = true;
                }
                NotchConfigEvent::SetFlowMode(v) => {
                    cfg.notch_flow_mode = v.min(2);
                    cfg_changed = true;
                }
                NotchConfigEvent::SetGlassDensity(v) => {
                    cfg.notch_glass_density = v.min(2);
                    cfg_changed = true;
                }
                NotchConfigEvent::SetTodos(prof, items) => {
                    cfg.todos_by_profile.insert(prof, items);
                    cfg_changed = true;
                }
                NotchConfigEvent::OpenDiscordSettings => {
                    open_discord_settings = true;
                }
            }
        }
        if cfg_changed {
            self.last_sent_sig = Self::config_sig(cfg);
        }
        (cfg_changed, open_discord_settings)
    }
}

impl Drop for NotchServiceHandle {
    fn drop(&mut self) {
        if let Ok(mut g) = self.shared.lock() {
            g.shutdown = true;
        }
    }
}

#[derive(Clone)]
struct LyricsSlot {
    key: String,
    lines: Option<Vec<LyricsLine>>,
    source_label: String,
}

#[derive(Default)]
struct InputQueue {
    moves: Vec<(f32, f32)>,
    lclicks: Vec<(f32, f32)>,
    lups: bool,
    rclicks: Vec<(f32, f32)>,
    wheels: Vec<f32>,
    chars: Vec<char>,
    keys: Vec<u16>,
    dropped: Vec<std::path::PathBuf>,
    lost_focus: bool,
}

thread_local! {
    static INPUT_Q: RefCell<InputQueue> = RefCell::new(InputQueue::default());
    static HIT_DPI: RefCell<f32> = const { RefCell::new(1.0) };
}

fn low_word(l: isize) -> i16 {
    (l & 0xffff) as i16
}
fn high_word(l: isize) -> i16 {
    ((l >> 16) & 0xffff) as i16
}

unsafe extern "system" fn hit_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let dpi = HIT_DPI.with(|d| *d.borrow()).max(1.0);
            let x = low_word(lp.0) as f32 / dpi;
            let y = high_word(lp.0) as f32 / dpi;
            INPUT_Q.with(|q| q.borrow_mut().moves.push((x, y)));
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let dpi = HIT_DPI.with(|d| *d.borrow()).max(1.0);
            let x = low_word(lp.0) as f32 / dpi;
            let y = high_word(lp.0) as f32 / dpi;
            INPUT_Q.with(|q| q.borrow_mut().lclicks.push((x, y)));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            INPUT_Q.with(|q| q.borrow_mut().lups = true);
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let dpi = HIT_DPI.with(|d| *d.borrow()).max(1.0);
            let x = low_word(lp.0) as f32 / dpi;
            let y = high_word(lp.0) as f32 / dpi;
            INPUT_Q.with(|q| q.borrow_mut().rclicks.push((x, y)));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) as i16) as f32 / 120.0;
            INPUT_Q.with(|q| q.borrow_mut().wheels.push(delta));
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wp.0 as u32) {
                INPUT_Q.with(|q| q.borrow_mut().chars.push(ch));
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            INPUT_Q.with(|q| q.borrow_mut().keys.push(wp.0 as u16));
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            INPUT_Q.with(|q| q.borrow_mut().lost_focus = true);
            LRESULT(0)
        }
        WM_DROPFILES => {
            let paths = extract_dropped_files(wp.0);
            if !paths.is_empty() {
                INPUT_Q.with(|q| q.borrow_mut().dropped.extend(paths));
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn visual_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn notch_monitor_placement() -> (i32, i32, i32, i32, f32) {
    let work = primary_work_area();
    let cx = (work.left + work.right) / 2;
    let dpi = monitor_dpi_scale_for_point(cx, work.top).max(1.0);
    let w_px = (VP_W * dpi).round() as i32;
    let h_px = (VP_H * dpi).round() as i32;
    let x_px = cx - w_px / 2;
    let y_px = work.top;
    (x_px, y_px, w_px, h_px, dpi)
}

pub fn current_clock_12h() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(lp: *mut SystemTime);
    }
    let mut st = SystemTime::default();
    unsafe { GetLocalTime(&mut st) };
    let h24 = st.w_hour % 24;
    let suffix = if h24 >= 12 { "PM" } else { "AM" };
    let h12 = match h24 % 12 {
        0 => 12,
        n => n,
    };
    format!("{h12}:{:02} {suffix}", st.w_minute % 60)
}

fn resting_size(shape: NotchShape, stealth: bool, focus_on: bool, music_on: bool) -> (f32, f32) {
    if stealth {
        return (176.0, 12.0);
    }
    let base_w = 166.0;
    let w = if music_on {
        base_w + 74.0
    } else if focus_on {
        base_w + 30.0
    } else {
        base_w
    };
    match shape {
        NotchShape::Attached => (w, 34.0),
        NotchShape::Island => (w + 8.0, 36.0),
        NotchShape::Bar => (w + 116.0, 30.0),
    }
}

fn hue_from_bar_x(bar: FRect, x: f32) -> String {
    let t = ((x - bar.x) / bar.w.max(1.0)).clamp(0.0, 1.0);
    let rgb = hsv_to_rgb_u8(t * 359.0, 0.78, 0.96);
    rgb_to_hex(rgb)
}

fn run_notch_thread(shared: Arc<Mutex<SharedNotchState>>, bench_mode: bool) {
    let (x_px, y_px, w_px, h_px, dpi) = notch_monitor_placement();
    HIT_DPI.with(|d| *d.borrow_mut() = dpi);

    let show_in_streams = shared.lock().map(|g| g.show_in_streams).unwrap_or(true);
    let Some((hit_hwnd, vis_hwnd)) = create_notch_windows(
        Some(hit_wndproc),
        Some(visual_wndproc),
        x_px,
        y_px,
        w_px,
        h_px,
        show_in_streams,
    ) else {
        return;
    };
    let mut hit_mask = match HitMask::new(hit_hwnd, w_px, h_px) {
        Some(m) => m,
        None => return,
    };
    let Ok(mut renderer) = Renderer::new(vis_hwnd, x_px, y_px, w_px, h_px, dpi) else {
        return;
    };
    if !renderer.is_gpu {
        // Software UpdateLayeredWindowIndirect fallback needs WS_EX_LAYERED instead of WS_EX_NOREDIRECTIONBITMAP.
        enable_layered_fallback(vis_hwnd);
    }
    // Keep a gentle 1000ms heartbeat timer so win32kfull.sys always sees active queue reads
    // and never falsely triggers `IsHungAppWindow` / DWM Ghost "not responding" when idle.
    let alive_timer_id: usize = 0x5044_0001;
    unsafe {
        let _ = SetTimer(hit_hwnd, alive_timer_id, 1000, None);
    }

    // Background SMTC + Lyrics state (both run automatically!)
    let smtc_slot: Arc<Mutex<NowPlayingInfo>> = Arc::new(Mutex::new(NowPlayingInfo::default()));
    let smtc_busy = Arc::new(AtomicBool::new(false));
    let cover_ver = Arc::new(AtomicU64::new(0));
    let last_cover_key = Arc::new(Mutex::new(String::new()));
    let mut last_smtc_poll: Option<Instant> = None;
    let mut media = NowPlayingInfo::default();
    let mut uploaded_cover_ver: u64 = 0;

    let lyrics_slot: Arc<Mutex<Option<LyricsSlot>>> = Arc::new(Mutex::new(None));
    let lyrics_busy = Arc::new(AtomicBool::new(false));
    let mut lyrics_key = String::new();
    let mut lyrics_lines: Option<Vec<LyricsLine>> = None;
    let mut lyrics_shown = true;
    let mut lyrics_source = String::new();

    // Animation & UI state
    let mut width = Spring::new(148.0, SpringPreset::Morph);
    let mut height = Spring::new(34.0, SpringPreset::Morph);
    let mut top_offset = Spring::new(0.0, SpringPreset::Slide);
    let mut tab_pill_x = Spring::new(NotchPanel::Music.index() as f32, SpringPreset::Slide);
    let mut pulse = Spring::new(0.0, SpringPreset::Pop);

    let mut expanded = false;
    let mut dismissed_until_leave = false;
    let mut menu_open = false;
    let mut member_menu: Option<usize> = None;
    let mut panel = NotchPanel::Music;
    let mut prev_panel_before_notifs = NotchPanel::Music;
    let mut notif_history: std::collections::VecDeque<NotifHistoryItem> = std::collections::VecDeque::new();
    let mut notif_scroll = 0.0_f32;
    let mut unread_notifs = 0usize;
    let mut focus = FocusTimer::default();
    let mut todo_input = String::new();
    let mut todo_focused = false;
    let mut todo_scroll = 0.0_f32;
    let mut call_status = CallStatus::default();
    let call_slot: Arc<Mutex<Option<CallStatus>>> = Arc::new(Mutex::new(None));
    let call_busy = Arc::new(AtomicBool::new(false));
    let mut voice_snap = discord_voice::start_and_snapshot();
    let mut last_voice_ver = 0u64;
    let mut last_voice_msg_seq = 0u64;
    let mut last_call_poll: Option<Instant> = None;
    let mut shelf: Vec<ShelfEntry> = Vec::new();
    let mut clip_preview: Option<String> = None;
    let clip_slot: Arc<Mutex<Option<Option<String>>>> = Arc::new(Mutex::new(None));
    let clip_busy = Arc::new(AtomicBool::new(false));
    let mut last_clip_poll: Option<Instant> = None;
    let mut clips: Vec<ClipCard> = Vec::new();
    let clips_slot: Arc<Mutex<Option<Vec<ClipCard>>>> = Arc::new(Mutex::new(None));
    let clips_busy = Arc::new(AtomicBool::new(false));
    let mut last_clips_poll: Option<Instant> = None;
    let next_thumb_id = Arc::new(AtomicU64::new(0));
    type IconPayload = (u64, u32, u32, Vec<u8>);
    type ActiveToast = (NotchToast, Instant, Option<(String, String)>, Option<NotchPanel>);
    let icon_slot: Arc<Mutex<Vec<IconPayload>>> = Arc::new(Mutex::new(Vec::new()));
    let mut requested_icons: std::collections::HashSet<u64> = std::collections::HashSet::new();
    let request_icon_async = |hint: String,
                              known: &mut std::collections::HashSet<u64>,
                              slot: &Arc<Mutex<Vec<IconPayload>>>|
     -> u64 {
        let key = notif_icon_key("", &hint);
        if hint.trim().is_empty() || !known.insert(key) {
            return key;
        }
        let s = Arc::clone(slot);
        std::thread::Builder::new()
            .name("prismdeck-notch-icon".into())
            .spawn(move || {
                if let Some((iw, ih, pbgra)) = lookup_app_icon_pbgra(&hint) {
                    if let Ok(mut g) = s.lock() {
                        g.push((key, iw, ih, pbgra));
                    }
                }
            })
            .ok();
        key
    };
    let mut active_toast: Option<ActiveToast> = None;
    let notif_watcher = if !bench_mode { Some(NotificationWatcher::start()) } else { None };
    let mut prev_media_title = String::new();
    let mut prev_in_voice = false;
    let mut hover_pt: Option<(f32, f32)> = None;
    let mut hover_leave_at: Option<Instant> = None;
    let mut last_closed_at: Option<Instant> = None;
    let mut stealth_hover_at: Option<Instant> = None;
    let mut dragging_hue = false;
    let mut last_hue_bar: Option<FRect> = None;
    let mut dragging_seek = false;
    let mut last_seek_bar: Option<FRect> = None;
    let mut last_seek_send = Instant::now();
    let mut prev_lbtn_down = false;
    let mut last_hits: Vec<HitTarget> = Vec::new();
    let mut last_menu_rect: Option<FRect> = None;
    let mut last_notch_rect = FRect::new((VP_W - 148.0) * 0.5, 0.0, 148.0, 34.0);

    let mut last_clk_poll: Option<Instant> = None;
    let mut clock_text = current_clock_12h();
    let mut last_fs_check = Instant::now();
    let mut last_topmost_keep = Instant::now();
    let mut fs_hidden = false;
    let mut last_visible = true;
    let mut last_streams = show_in_streams;
    let mut last_rev = 0u64;

    let mut local_shape = NotchShape::Attached;
    let mut local_theme = NotchTheme::PrismGlass;
    let mut local_custom_hex = "#38BDF8".to_string();
    let mut local_stealth = false;
    let mut local_click_to_open = false;
    let mut local_flow_mode = 1u8;
    let mut local_glass_density = 1u8;
    let mut local_reduced = false;
    let mut local_enabled = true;
    let mut local_profile = String::from("Gaming");
    let mut local_todos: Vec<TodoItem> = Vec::new();
    let mut local_tracked: Vec<String> = Vec::new();

    let start_at = Instant::now();
    let mut last_tick = Instant::now();
    let mut bench_frame = 0u32;
    let mut telemetry = MotionTelemetry::default();
    let mut dirty = true;

    // Alertable input wait: wakes instantly on any Win32 message AND marks thread alive to win32k.
    let wait_msg_or_timeout = |ms: u32| unsafe {
        let _ = MsgWaitForMultipleObjectsEx(
            None,
            ms,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        );
    };

    loop {
        // 1. Pump Win32 messages (instant zero-latency mouse/keyboard!)
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_TIMER {
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        // 2. Pull config updates from PrismDeckApp
        let mut shutdown = false;
        if let Ok(g) = shared.lock() {
            shutdown = g.shutdown;
            if g.revision != last_rev {
                last_rev = g.revision;
                local_enabled = g.enabled;
                local_shape = g.shape;
                local_theme = g.theme;
                local_custom_hex = g.custom_hex.clone();
                local_stealth = g.stealth;
                local_click_to_open = g.click_to_open;
                local_flow_mode = g.flow_mode.min(2);
                local_glass_density = g.glass_density.min(2);
                local_reduced = g.reduced_motion;
                local_profile = g.active_profile.clone();
                local_todos = g.todos.clone();
                local_tracked = g.tracked_exes.clone();
                if g.show_in_streams != last_streams {
                    last_streams = g.show_in_streams;
                    apply_capture_affinity(vis_hwnd, last_streams);
                }
                dirty = true;
            }
        }
        if shutdown {
            break;
        }

        let push_event = |ev: NotchConfigEvent| {
            let wake_discord = matches!(ev, NotchConfigEvent::OpenDiscordSettings);
            let mut wake: Option<(Option<egui::Context>, isize)> = None;
            if let Ok(mut g) = shared.lock() {
                g.events.push_back(ev);
                if wake_discord {
                    wake = Some((g.dock_ctx.clone(), g.dock_hwnd));
                }
            }
            if let Some((ctx_opt, hw)) = wake {
                if hw != 0 {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindowAsync(
                            crate::win_utils::hwnd_from_isize(hw),
                            windows::Win32::UI::WindowsAndMessaging::SW_SHOW,
                        );
                    }
                }
                if let Some(c) = ctx_opt {
                    c.request_repaint();
                }
            }
        };

        // 3. Automatic hide in fullscreen/borderless/tracked games — ALWAYS ignores screenshot overlays (`Win+Shift+S`!)
        if !bench_mode && last_fs_check.elapsed() >= Duration::from_millis(650) {
            last_fs_check = Instant::now();
            if !is_screenshot_overlay_foreground() {
                fs_hidden = is_fullscreen_app_active()
                    || is_game_active_foreground(vis_hwnd.0 as isize, &local_tracked);
            }
        }

        let should_show = local_enabled && !fs_hidden;
        if should_show != last_visible {
            last_visible = should_show;
            set_windows_visible(hit_hwnd, vis_hwnd, should_show);
            if !should_show {
                expanded = false;
                menu_open = false;
                dragging_hue = false;
                dragging_seek = false;
                active_toast = None;
                if todo_focused {
                    todo_focused = false;
                    set_keyboard_focus_mode(hit_hwnd, false);
                }
            } else {
                // Game closed / Alt-Tabbed out: immediately refresh every service back to normal!
                last_smtc_poll = None;
                last_call_poll = None;
                last_clips_poll = None;
                last_clk_poll = None;
            }
            dirty = true;
        }
        if !should_show {
            wait_msg_or_timeout(250);
            continue;
        }
        // Keep Notch pinned above the desktop (recovers automatically after Win+D / Show Desktop!)
        if last_topmost_keep.elapsed() >= Duration::from_millis(900) {
            last_topmost_keep = Instant::now();
            keep_notch_topmost(hit_hwnd, vis_hwnd);
        }

        // 4. Automatic 12h clock & Focus timer
        if last_clk_poll.map(|t| t.elapsed() >= Duration::from_secs(5)).unwrap_or(true) {
            last_clk_poll = Some(Instant::now());
            let next_clk = current_clock_12h();
            if next_clk != clock_text {
                clock_text = next_clk;
                dirty = true;
            }
        }
        if focus.tick() {
            pulse.impulse(1.0);
            let t = NotchToast {
                app: "Focus".into(),
                title: "Sprint complete!".into(),
                body: "Take a short break before the next round.".into(),
                badge: "F".into(),
                accent: [52, 211, 153],
                icon_key: 0,
            };
            notif_history.push_front(NotifHistoryItem {
                toast: t.clone(),
                aumid: String::new(),
                app_hint: String::new(),
                received_at: Instant::now(),
                target_panel: Some(NotchPanel::Focus),
            });
            if notif_history.len() > 40 {
                notif_history.pop_back();
            }
            if !(expanded && panel == NotchPanel::Notifs) {
                unread_notifs = unread_notifs.saturating_add(1);
            }
            active_toast = Some((t, Instant::now(), None, Some(NotchPanel::Focus)));
            dirty = true;
        }
        if let Some(ref watcher) = notif_watcher {
            if let Some(inc) = watcher.pop() {
                if let Some((iw, ih, ref pbgra)) = inc.icon_pbgra {
                    renderer.upload_notif_icon(inc.toast.icon_key, iw, ih, pbgra);
                }
                notif_history.push_front(NotifHistoryItem {
                    toast: inc.toast.clone(),
                    aumid: inc.aumid.clone(),
                    app_hint: inc.app_hint.clone(),
                    received_at: Instant::now(),
                    target_panel: None,
                });
                if notif_history.len() > 40 {
                    notif_history.pop_back();
                }
                if !(expanded && panel == NotchPanel::Notifs) {
                    unread_notifs = unread_notifs.saturating_add(1);
                }
                // Allow real Windows notifications to peek down cleanly even in Strip mode!
                active_toast = Some((
                    inc.toast,
                    Instant::now(),
                    Some((inc.aumid, inc.app_hint)),
                    None,
                ));
                dirty = true;
            }
        }
        // Strict 5.0-second auto-dismiss — NEVER stays stuck open even if cursor sits on top!
        const TOAST_DURATION: Duration = Duration::from_millis(5000);
        if let Some((_, at, _, _)) = &active_toast {
            if at.elapsed() >= TOAST_DURATION {
                active_toast = None;
                dirty = true;
            }
        }

        // 5. Async SMTC + Auto-synced Lyrics polling (monotonic smooth clock prevents lyric jumps!)
        if let Ok(g) = smtc_slot.lock() {
            let same_track = g.title == media.title && g.artist == media.artist;
            if !same_track || g.active != media.active {
                if g.playing && !g.title.is_empty() && g.title != prev_media_title {
                    prev_media_title = g.title.clone();
                    if !expanded && !local_stealth {
                        let app_label = if g.app_name.is_empty() { "Music".into() } else { g.app_name.clone() };
                        let ikey = if !g.app_name.is_empty() {
                            request_icon_async(g.app_name.clone(), &mut requested_icons, &icon_slot)
                        } else {
                            0
                        };
                        let t = NotchToast {
                            app: app_label,
                            title: g.title.clone(),
                            body: if g.artist.is_empty() { "Now playing".into() } else { g.artist.clone() },
                            badge: "♪".into(),
                            accent: [56, 189, 248],
                            icon_key: ikey,
                        };
                        active_toast = Some((t, Instant::now(), None, Some(NotchPanel::Music)));
                    }
                }
                media = g.clone();
                dirty = true;
            } else {
                // Same song: update cover art & metadata without resetting the smooth lyric clock!
                if g.cover_ver != media.cover_ver {
                    media.cover_ver = g.cover_ver;
                    media.cover_rgba = g.cover_rgba.clone();
                    dirty = true;
                }
                if g.playing != media.playing {
                    let cur_est = media.current_pos_secs();
                    let incoming = g.current_pos_secs();
                    media.playing = g.playing;
                    // On pause or resume, avoid jumping unless SMTC disagrees significantly.
                    if (incoming - cur_est).abs() > 2.0 {
                        media.pos_secs = incoming;
                        media.pos_updated_at = Some(Instant::now());
                    } else {
                        media.pos_secs = cur_est;
                        media.pos_updated_at = Some(Instant::now());
                    }
                    dirty = true;
                } else if g.playing {
                    let cur_est = media.current_pos_secs();
                    let incoming = g.current_pos_secs();
                    if (incoming - cur_est).abs() > 2.0 {
                        media.pos_secs = incoming;
                        media.pos_updated_at = Some(Instant::now());
                        dirty = true;
                    }
                }
                media.dur_secs = g.dur_secs;
                media.app_name = g.app_name.clone();
                media.session_idx = g.session_idx;
                media.session_count = g.session_count;
            }
        }
        if media.cover_ver != uploaded_cover_ver {
            uploaded_cover_ver = media.cover_ver;
            if let Some((cw, ch, ref rgba)) = media.cover_rgba {
                let pbgra = rgba_to_pbgra(rgba);
                renderer.upload_cover_pbgra(uploaded_cover_ver, cw, ch, &pbgra);
            } else {
                renderer.clear_cover(uploaded_cover_ver);
            }
            dirty = true;
        }
        let smtc_due = last_smtc_poll
            .map(|t| t.elapsed() >= Duration::from_millis(if expanded && panel == NotchPanel::Music { 900 } else { 1500 }))
            .unwrap_or(true);
        if !bench_mode && smtc_due && !smtc_busy.swap(true, Ordering::AcqRel) {
            last_smtc_poll = Some(Instant::now());
            let slot = Arc::clone(&smtc_slot);
            let busy = Arc::clone(&smtc_busy);
            let ver_c = Arc::clone(&cover_ver);
            let key_slot = Arc::clone(&last_cover_key);
            std::thread::Builder::new()
                .name("prismdeck-notch-smtc".into())
                .spawn(move || {
                    let next = fetch_smtc_now_playing(&ver_c, &key_slot);
                    if let Ok(mut g) = slot.lock() {
                        let mut merged = next;
                        if merged.cover_rgba.is_none()
                            && merged.app_name == g.app_name
                            && merged.title == g.title
                            && merged.artist == g.artist
                            && g.cover_rgba.is_some()
                        {
                            merged.cover_rgba = g.cover_rgba.clone();
                            merged.cover_ver = g.cover_ver;
                        }
                        *g = merged;
                    }
                    busy.store(false, Ordering::Release);
                })
                .ok();
        }

        if let Ok(mut g) = lyrics_slot.lock() {
            if let Some(res) = g.take() {
                if res.key == lyrics_key {
                    lyrics_lines = res.lines;
                    lyrics_source = res.source_label;
                    dirty = true;
                }
            }
        }
        if !bench_mode && !media.title.is_empty() {
            let key = format!("{}|{}", media.artist.trim().to_lowercase(), media.title.trim().to_lowercase());
            if key != lyrics_key && !lyrics_busy.swap(true, Ordering::AcqRel) {
                lyrics_key = key.clone();
                lyrics_lines = None;
                lyrics_source = "Searching…".into();
                let artist = media.artist.clone();
                let title = media.title.clone();
                let dur = media.dur_secs;
                let slot = Arc::clone(&lyrics_slot);
                let busy = Arc::clone(&lyrics_busy);
                std::thread::Builder::new()
                    .name("prismdeck-notch-lyrics".into())
                    .spawn(move || {
                        let fetched = fetch_lrclib_lyrics_cached(&artist, &title, dur);
                        let (lines, src) = match fetched {
                            LyricsFetchResult::Found { lines, source } => (Some(lines), source),
                            LyricsFetchResult::NotFound => (None, "No synced lyrics"),
                        };
                        if let Ok(mut g) = slot.lock() {
                            *g = Some(LyricsSlot { key, lines, source_label: src.to_string() });
                        }
                        busy.store(false, Ordering::Release);
                    })
                    .ok();
            }
        }

        // 5b. Phase C polling — 100% ASYNC off the Win32 message-pump thread!
        // Prevents Windows "Not Responding" ghosting if COM audio, Clipboard, Shell icons, or Disk stall.
        if !bench_mode {
            // Drain any finished async icon loads
            if let Ok(mut g) = icon_slot.lock() {
                if !g.is_empty() {
                    for (key, iw, ih, pbgra) in g.drain(..) {
                        renderer.upload_notif_icon(key, iw, ih, &pbgra);
                    }
                    dirty = true;
                }
            }
            // Drain async call status
            if let Ok(mut g) = call_slot.lock() {
                if let Some(next_call) = g.take() {
                    if next_call.in_voice && !prev_in_voice && !expanded && !local_stealth {
                        let ch = if next_call.channel_label.is_empty() {
                            "Voice channel connected".to_string()
                        } else {
                            next_call.channel_label.clone()
                        };
                        let app_lbl = next_call.active_app.clone().unwrap_or_else(|| "Discord".into());
                        let ikey = request_icon_async(app_lbl.clone(), &mut requested_icons, &icon_slot);
                        let t = NotchToast {
                            app: app_lbl.clone(),
                            title: "Joined voice".into(),
                            body: ch,
                            badge: "D".into(),
                            accent: [88, 101, 242],
                            icon_key: ikey,
                        };
                        notif_history.push_front(NotifHistoryItem {
                            toast: t.clone(),
                            aumid: String::new(),
                            app_hint: app_lbl,
                            received_at: Instant::now(),
                            target_panel: Some(NotchPanel::Call),
                        });
                        if notif_history.len() > 40 {
                            notif_history.pop_back();
                        }
                        if !(expanded && panel == NotchPanel::Notifs) {
                            unread_notifs = unread_notifs.saturating_add(1);
                        }
                        active_toast = Some((t, Instant::now(), None, Some(NotchPanel::Call)));
                    }
                    prev_in_voice = next_call.in_voice;
                    call_status = next_call;
                    if expanded && panel == NotchPanel::Call {
                        dirty = true;
                    }
                }
            }
            let call_interval = if expanded && panel == NotchPanel::Call {
                Duration::from_millis(240)
            } else {
                Duration::from_millis(2500)
            };
            if last_call_poll.map(|t| t.elapsed() >= call_interval).unwrap_or(true)
                && !call_busy.swap(true, Ordering::AcqRel)
            {
                last_call_poll = Some(Instant::now());
                let slot = Arc::clone(&call_slot);
                let busy = Arc::clone(&call_busy);
                std::thread::Builder::new()
                    .name("prismdeck-notch-call".into())
                    .spawn(move || {
                        let st = poll_call_status();
                        if let Ok(mut g) = slot.lock() {
                            *g = Some(st);
                        }
                        busy.store(false, Ordering::Release);
                    })
                    .ok();
            }
            // Drain async clipboard peek (throttled to 400ms, never OpenClipboard every frame!)
            if let Ok(mut g) = clip_slot.lock() {
                if let Some(next_clip) = g.take() {
                    if next_clip != clip_preview {
                        clip_preview = next_clip;
                        dirty = true;
                    }
                }
            }
            if expanded
                && panel == NotchPanel::Files
                && last_clip_poll.map(|t| t.elapsed() >= Duration::from_millis(450)).unwrap_or(true)
                && !clip_busy.swap(true, Ordering::AcqRel)
            {
                last_clip_poll = Some(Instant::now());
                let slot = Arc::clone(&clip_slot);
                let busy = Arc::clone(&clip_busy);
                std::thread::Builder::new()
                    .name("prismdeck-notch-clip".into())
                    .spawn(move || {
                        let txt = read_clipboard_preview();
                        if let Ok(mut g) = slot.lock() {
                            *g = Some(txt);
                        }
                        busy.store(false, Ordering::Release);
                    })
                    .ok();
            }
            // Drain async captures/clips scan
            if let Ok(mut g) = clips_slot.lock() {
                if let Some(next_clips) = g.take() {
                    for c in &next_clips {
                        if let Some((tw, th, ref pbgra)) = c.thumb_pbgra {
                            renderer.upload_clip_thumb(c.thumb_id, tw, th, pbgra);
                        }
                    }
                    clips = next_clips;
                    dirty = true;
                }
            }
            if expanded
                && panel == NotchPanel::Record
                && last_clips_poll.map(|t| t.elapsed() >= Duration::from_secs(4)).unwrap_or(true)
                && !clips_busy.swap(true, Ordering::AcqRel)
            {
                last_clips_poll = Some(Instant::now());
                let slot = Arc::clone(&clips_slot);
                let busy = Arc::clone(&clips_busy);
                let thumb_c = Arc::clone(&next_thumb_id);
                std::thread::Builder::new()
                    .name("prismdeck-notch-clips".into())
                    .spawn(move || {
                        let mut id = thumb_c.load(Ordering::Relaxed);
                        let list = scan_local_clips(6, &mut id);
                        thumb_c.store(id, Ordering::Relaxed);
                        if let Ok(mut g) = slot.lock() {
                            *g = Some(list);
                        }
                        busy.store(false, Ordering::Release);
                    })
                    .ok();
            }
            // Pull live Discord Voice RPC state (members, speaking rings, Mute/Deafen, Last Channel!)
            let vs = discord_voice::start_and_snapshot();
            if vs.version != last_voice_ver {
                last_voice_ver = vs.version;
                if let Some((ref msg, seq)) = vs.last_action_msg {
                    if seq != last_voice_msg_seq {
                        last_voice_msg_seq = seq;
                        let ikey = request_icon_async("discord".into(), &mut requested_icons, &icon_slot);
                        active_toast = Some((
                            NotchToast {
                                app: "Discord".into(),
                                title: msg.clone(),
                                body: "Voice action".into(),
                                badge: "D".into(),
                                accent: [88, 101, 242],
                                icon_key: ikey,
                            },
                            Instant::now(),
                            None,
                            Some(NotchPanel::Call),
                        ));
                        dirty = true;
                    }
                }
                for m in &vs.members {
                    if m.avatar_id != 0 {
                        if let Some((aw, ah, ref pbgra)) = m.avatar_pbgra {
                            renderer.upload_clip_thumb(m.avatar_id, aw, ah, pbgra);
                        }
                    }
                }
                voice_snap = vs;
                if expanded && panel == NotchPanel::Call {
                    dirty = true;
                }
            }
        }

        // 6. Drain queued Win32 mouse/keyboard/drag-drop events
        let iq = INPUT_Q.with(|q| std::mem::take(&mut *q.borrow_mut()));
        if !iq.dropped.is_empty() {
            for p in iq.dropped {
                if !shelf.iter().any(|s| s.path == p) {
                    if let Some(ent) = ShelfEntry::from_path(p) {
                        shelf.insert(0, ent);
                    }
                }
            }
            if shelf.len() > 24 {
                shelf.truncate(24);
            }
            panel = NotchPanel::Files;
            tab_pill_x.set_target(NotchPanel::Files.index() as f32);
            expanded = true;
            dirty = true;
        }
        if !iq.moves.is_empty() {
            if let Some(&(mx, _my)) = iq.moves.last() {
                hover_pt = iq.moves.last().copied();
                if dragging_hue {
                    if let Some(bar) = last_hue_bar {
                        local_custom_hex = hue_from_bar_x(bar, mx);
                        dirty = true;
                    }
                } else if dragging_seek {
                    if let Some(bar) = last_seek_bar {
                        if media.dur_secs > 0.5 {
                            let frac = ((mx - bar.x) / bar.w.max(1.0)).clamp(0.0, 1.0);
                            let target_s = frac * media.dur_secs;
                            media.pos_secs = target_s;
                            media.pos_updated_at = Some(Instant::now());
                            if last_seek_send.elapsed() >= Duration::from_millis(180) {
                                last_seek_send = Instant::now();
                                std::thread::spawn(move || { let _ = send_smtc_seek(target_s); });
                            }
                            dirty = true;
                        }
                    }
                } else {
                    dirty = true;
                }
            }
        }
        if iq.lups && dragging_hue {
            dragging_hue = false;
            push_event(NotchConfigEvent::SetCustomHex(local_custom_hex.clone()));
            dirty = true;
        }
        if iq.lups && dragging_seek {
            dragging_seek = false;
            let target_s = media.current_pos_secs();
            if media.dur_secs > 0.5 {
                std::thread::spawn(move || { let _ = send_smtc_seek(target_s); });
                last_smtc_poll = None;
            }
            dirty = true;
        }
        if iq.lost_focus && todo_focused {
            todo_focused = false;
            set_keyboard_focus_mode(hit_hwnd, false);
            dirty = true;
        }

        // Real cursor check:
        // - Normal mode: hover opens, leave returns to normal pill.
        // - Strip mode (`local_stealth == true`): hover 0.4s peeks open while KEEPING strip mode,
        //   so leaving always returns right back to the thin strip until right-clicked!
        let mut cursor_in_any = false;
        let mut stealth_hover_frac = 0.0_f32;
        if let Some(pt) = crate::win_utils::cursor_pos() {
            let lx = (pt.x - x_px) as f32 / dpi;
            let ly = (pt.y - y_px) as f32 / dpi;
            let pad = if local_stealth && !expanded { 10.0 } else if expanded { 14.0 } else { 4.0 };
            // Rock-solid hysteresis for Island mode:
            // - Top edge always reaches `y = 0` (eliminates the 8px dead-zone gap permanently!).
            // - Generous 14px sticky zone when expanded prevents spring overshoot / close-reopen bounce!
            let top_y = if local_shape == NotchShape::Island {
                0.0
            } else {
                last_notch_rect.y - pad
            };
            let in_notch = lx >= last_notch_rect.x - pad
                && lx <= last_notch_rect.right() + pad
                && ly >= top_y
                && ly <= last_notch_rect.bottom() + pad;
            let in_menu = last_menu_rect.map(|m| m.expand(8.0, 8.0).contains(lx, ly)).unwrap_or(false);
            cursor_in_any = in_notch || in_menu || menu_open || member_menu.is_some();
            if in_notch || in_menu {
                hover_pt = Some((lx, ly));
            }
            if !in_notch && !in_menu {
                dismissed_until_leave = false;
                stealth_hover_at = None;
            }
            let reopen_ok = last_closed_at
                .map(|t| t.elapsed() >= Duration::from_millis(450))
                .unwrap_or(true);
            if local_stealth && !expanded && !menu_open {
                if !local_click_to_open && in_notch && !dismissed_until_leave && reopen_ok && !bench_mode {
                    let started = *stealth_hover_at.get_or_insert_with(Instant::now);
                    let elapsed = started.elapsed().as_secs_f32();
                    stealth_hover_frac = (elapsed / STEALTH_HOVER_PEEK_SECS).clamp(0.0, 1.0);
                    dirty = true;
                    if elapsed >= STEALTH_HOVER_PEEK_SECS {
                        expanded = true;
                        stealth_hover_at = None;
                    }
                } else {
                    stealth_hover_at = None;
                }
            } else if in_notch && !menu_open && member_menu.is_none() && !bench_mode {
                hover_leave_at = None;
                // Keep notification banners clickable — NEVER auto-expand over a live toast!
                // When Click-to-Open is enabled, hovering the pill leaves it closed until clicked!
                if !local_click_to_open && !expanded && !dismissed_until_leave && reopen_ok && active_toast.is_none() {
                    expanded = true;
                    dirty = true;
                }
            } else if expanded && !todo_focused && !menu_open && member_menu.is_none() && !dragging_seek && !bench_mode {
                match hover_leave_at {
                    None => hover_leave_at = Some(Instant::now()),
                    Some(t) if t.elapsed() >= Duration::from_millis(320) => {
                        expanded = false;
                        last_closed_at = Some(Instant::now());
                        hover_leave_at = None;
                        dirty = true;
                    }
                    Some(_) => {}
                }
            }

            // Click anywhere outside the open Notch / Studio menu to immediately close it!
            let lbtn_down = unsafe {
                (windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x01) as u16 & 0x8000) != 0
            };
            if lbtn_down && !prev_lbtn_down && (expanded || menu_open || member_menu.is_some()) && !in_notch && !in_menu && !dragging_seek && !dragging_hue && !bench_mode {
                menu_open = false;
                member_menu = None;
                expanded = false;
                last_closed_at = Some(Instant::now());
                hover_leave_at = None;
                if todo_focused {
                    todo_focused = false;
                    set_keyboard_focus_mode(hit_hwnd, false);
                }
                dirty = true;
            }
            prev_lbtn_down = lbtn_down;
        }

        // Process left clicks
        for (cx, cy) in iq.lclicks {
            dirty = true;
            if let Some(hit) = last_hits.iter().rev().find(|h| h.rect.contains(cx, cy)) {
                match hit.action {
                    HitAction::Expand => {
                        dismissed_until_leave = false;
                        expanded = true;
                    }
                    HitAction::Tab(p) => {
                        panel = p;
                        member_menu = None;
                        tab_pill_x.set_target(p.index() as f32);
                        if p != NotchPanel::Todo && todo_focused {
                            todo_focused = false;
                            set_keyboard_focus_mode(hit_hwnd, false);
                        }
                    }
                    HitAction::ToggleNotifs => {
                        member_menu = None;
                        menu_open = false;
                        if todo_focused {
                            todo_focused = false;
                            set_keyboard_focus_mode(hit_hwnd, false);
                        }
                        if panel == NotchPanel::Notifs {
                            panel = prev_panel_before_notifs;
                            tab_pill_x.set_target(panel.index() as f32);
                        } else {
                            prev_panel_before_notifs = panel;
                            panel = NotchPanel::Notifs;
                            unread_notifs = 0;
                            notif_scroll = 0.0;
                        }
                    }
                    HitAction::NotifOpen(idx) => {
                        if let Some(item) = notif_history.get(idx).cloned() {
                            if !item.aumid.is_empty() || !item.app_hint.is_empty() {
                                dismissed_until_leave = true;
                                expanded = false;
                                open_notification_app(&item.aumid, &item.app_hint);
                            } else if let Some(tp) = item.target_panel {
                                panel = tp;
                                tab_pill_x.set_target(tp.index() as f32);
                            }
                        }
                    }
                    HitAction::NotifDismiss(idx) => {
                        if idx < notif_history.len() {
                            notif_history.remove(idx);
                            let max_s = (notif_history.len() as f32 * 54.0 - 220.0).max(0.0);
                            notif_scroll = notif_scroll.clamp(0.0, max_s);
                        }
                    }
                    HitAction::NotifClearAll => {
                        notif_history.clear();
                        notif_scroll = 0.0;
                        unread_notifs = 0;
                    }
                    HitAction::ToggleMenu => {
                        member_menu = None;
                        menu_open = !menu_open;
                    }
                    HitAction::ToggleLyrics => {
                        lyrics_shown = !lyrics_shown;
                    }
                    HitAction::Close => {
                        menu_open = false;
                        member_menu = None;
                        dragging_hue = false;
                        dismissed_until_leave = true;
                        expanded = false;
                        last_closed_at = Some(Instant::now());
                        if todo_focused {
                            todo_focused = false;
                            set_keyboard_focus_mode(hit_hwnd, false);
                        }
                    }
                    HitAction::RestoreStealth => {
                        // Clicking the thin strip peeks it open while STAYING in Strip mode
                        // (right-click switches permanently back to the normal pill).
                        stealth_hover_at = None;
                        dismissed_until_leave = false;
                        expanded = true;
                    }
                    HitAction::MediaPrev => {
                        std::thread::spawn(|| {
                            if !send_smtc_transport(MediaCommand::Prev) {
                                send_media_key(MediaCommand::Prev);
                            }
                        });
                        last_smtc_poll = None;
                    }
                    HitAction::MediaPlayPause => {
                        media.playing = !media.playing;
                        std::thread::spawn(|| {
                            if !send_smtc_transport(MediaCommand::PlayPause) {
                                send_media_key(MediaCommand::PlayPause);
                            }
                        });
                        last_smtc_poll = None;
                    }
                    HitAction::MediaNext => {
                        std::thread::spawn(|| {
                            if !send_smtc_transport(MediaCommand::Next) {
                                send_media_key(MediaCommand::Next);
                            }
                        });
                        last_smtc_poll = None;
                    }
                    HitAction::MediaSessionPrev => {
                        cycle_smtc_session(-1);
                        media.cover_rgba = None;
                        renderer.clear_cover(uploaded_cover_ver);
                        lyrics_lines = None;
                        lyrics_key.clear();
                        last_smtc_poll = None;
                    }
                    HitAction::MediaSessionNext => {
                        cycle_smtc_session(1);
                        media.cover_rgba = None;
                        renderer.clear_cover(uploaded_cover_ver);
                        lyrics_lines = None;
                        lyrics_key.clear();
                        last_smtc_poll = None;
                    }
                    HitAction::CallDisconnectRpc => {
                        discord_voice::send_command(VoiceCommand::Disconnect);
                    }
                    HitAction::CallMember(i) => {
                        menu_open = false;
                        member_menu = if member_menu == Some(i) { None } else { Some(i) };
                    }
                    HitAction::CallMemberLocalMute(i) => {
                        member_menu = None;
                        if let Some(m) = voice_snap.members.get(i) {
                            let will_mute = !m.local_muted;
                            discord_voice::send_command(VoiceCommand::ToggleMemberMute { user_id: m.user_id.clone() });
                            let eff_key = request_icon_async("discord".into(), &mut requested_icons, &icon_slot);
                            active_toast = Some((
                                NotchToast { app: "Discord".into(), title: if will_mute { format!("Muted {} locally", m.name) } else { format!("Unmuted {}", m.name) }, body: "Local RPC mute".into(), badge: "D".into(), accent: [88, 101, 242], icon_key: eff_key },
                                Instant::now(), None, Some(NotchPanel::Call),
                            ));
                        }
                    }
                    HitAction::CallMemberServerMute(i) => {
                        member_menu = None;
                        if let Some(m) = voice_snap.members.get(i) {
                            discord_voice::send_command(VoiceCommand::ServerMuteMember { user_id: m.user_id.clone(), name: m.name.clone(), mute: !m.muted });
                        }
                    }
                    HitAction::CallMemberServerDeafen(i) => {
                        member_menu = None;
                        if let Some(m) = voice_snap.members.get(i) {
                            discord_voice::send_command(VoiceCommand::ServerDeafenMember { user_id: m.user_id.clone(), name: m.name.clone(), deaf: !m.deafened });
                        }
                    }
                    HitAction::CallMemberDisconnect(i) => {
                        member_menu = None;
                        if let Some(m) = voice_snap.members.get(i) {
                            discord_voice::send_command(VoiceCommand::DisconnectMember { user_id: m.user_id.clone(), name: m.name.clone() });
                        }
                    }
                    HitAction::CallMemberKick(i) => {
                        member_menu = None;
                        if let Some(m) = voice_snap.members.get(i) {
                            discord_voice::send_command(VoiceCommand::KickMemberFromServer { user_id: m.user_id.clone(), name: m.name.clone() });
                        }
                    }
                    HitAction::CallMemberMove(i, ch_i) => {
                        member_menu = None;
                        if let (Some(m), Some((cid, cname))) = (voice_snap.members.get(i), voice_snap.voice_channels.get(ch_i)) {
                            discord_voice::send_command(VoiceCommand::MoveMember { user_id: m.user_id.clone(), name: m.name.clone(), channel_id: cid.clone(), channel_name: cname.clone() });
                        }
                    }
                    HitAction::MediaSeek => {
                        if let Some(bar) = last_seek_bar {
                            if media.dur_secs > 0.5 {
                                let frac = ((cx - bar.x) / bar.w.max(1.0)).clamp(0.0, 1.0);
                                let target_s = frac * media.dur_secs;
                                media.pos_secs = target_s;
                                media.pos_updated_at = Some(Instant::now());
                                dragging_seek = true;
                                last_seek_send = Instant::now();
                                std::thread::spawn(move || { let _ = send_smtc_seek(target_s); });
                            }
                        }
                    }
                    HitAction::FocusToggle => focus.toggle(),
                    HitAction::FocusReset => focus.reset(),
                    HitAction::FocusPreset(m) => focus.set_preset_minutes(m),
                    HitAction::TodoFocusInput => {
                        todo_focused = true;
                        set_keyboard_focus_mode(hit_hwnd, true);
                    }
                    HitAction::TodoAdd => {
                        let txt = todo_input.trim().to_string();
                        if !txt.is_empty() {
                            local_todos.insert(
                                0,
                                TodoItem {
                                    id: format!("{}", start_at.elapsed().as_nanos()),
                                    text: txt,
                                    done: false,
                                },
                            );
                            todo_input.clear();
                            push_event(NotchConfigEvent::SetTodos(local_profile.clone(), local_todos.clone()));
                        }
                    }
                    HitAction::TodoToggle(i) => {
                        if let Some(it) = local_todos.get_mut(i) {
                            it.done = !it.done;
                            push_event(NotchConfigEvent::SetTodos(local_profile.clone(), local_todos.clone()));
                        }
                    }
                    HitAction::TodoDelete(i) => {
                        if i < local_todos.len() {
                            local_todos.remove(i);
                            push_event(NotchConfigEvent::SetTodos(local_profile.clone(), local_todos.clone()));
                        }
                    }
                    HitAction::SetShape(s) => {
                        local_shape = s;
                        push_event(NotchConfigEvent::SetShape(s));
                    }
                    HitAction::SetTheme(t) => {
                        local_theme = t;
                        push_event(NotchConfigEvent::SetTheme(t));
                    }
                    HitAction::SetClickToOpen(val) => {
                        if local_click_to_open != val {
                            local_click_to_open = val;
                            stealth_hover_at = None;
                            push_event(NotchConfigEvent::SetClickToOpen(local_click_to_open));
                        }
                    }
                    HitAction::SetFlowMode(val) => {
                        let v = val.min(2);
                        if local_flow_mode != v {
                            local_flow_mode = v;
                            push_event(NotchConfigEvent::SetFlowMode(v));
                        }
                    }
                    HitAction::SetGlassDensity(val) => {
                        let v = val.min(2);
                        if local_glass_density != v {
                            local_glass_density = v;
                            push_event(NotchConfigEvent::SetGlassDensity(v));
                        }
                    }
                    HitAction::SetCustomHueBar => {
                        if let Some(bar) = last_hue_bar {
                            dragging_hue = true;
                            local_custom_hex = hue_from_bar_x(bar, cx);
                            push_event(NotchConfigEvent::SetCustomHex(local_custom_hex.clone()));
                        }
                    }
                    HitAction::SetCustomPreset(i) => {
                        if let Some(hx) = CUSTOM_QUICK_HEX.get(i) {
                            local_custom_hex = (*hx).to_string();
                            push_event(NotchConfigEvent::SetCustomHex(local_custom_hex.clone()));
                        }
                    }
                    HitAction::ClickToast => {
                        if let Some((_, _, app_target, target_panel)) = active_toast.take() {
                            if let Some((aumid, hint)) = app_target {
                                // Open the source app directly WITHOUT popping the full Notch open!
                                dismissed_until_leave = true;
                                expanded = false;
                                open_notification_app(&aumid, &hint);
                            } else if let Some(tp) = target_panel {
                                dismissed_until_leave = true;
                                expanded = false;
                                panel = tp;
                                tab_pill_x.set_target(tp.index() as f32);
                            }
                        }
                    }
                    HitAction::CallToggleMic => {
                        if voice_snap.connected {
                            discord_voice::send_command(VoiceCommand::ToggleMute);
                        } else {
                            let next = !call_status.mic_muted;
                            call_status.mic_muted = next;
                            let slot = Arc::clone(&call_slot);
                            std::thread::spawn(move || {
                                let _ = set_mic_muted(next);
                                let st = poll_call_status();
                                if let Ok(mut g) = slot.lock() {
                                    *g = Some(st);
                                }
                            });
                        }
                    }
                    HitAction::CallToggleDeafen => {
                        if voice_snap.connected {
                            discord_voice::send_command(VoiceCommand::ToggleDeaf);
                        } else {
                            let next = !call_status.deafened;
                            call_status.deafened = next;
                            let slot = Arc::clone(&call_slot);
                            std::thread::spawn(move || {
                                let _ = set_output_muted(next);
                                let st = poll_call_status();
                                if let Ok(mut g) = slot.lock() {
                                    *g = Some(st);
                                }
                            });
                        }
                    }
                    HitAction::CallLeaveChannel => {
                        discord_voice::send_command(VoiceCommand::LeaveChannel);
                    }
                    HitAction::CallJoinLastChannel => {
                        discord_voice::send_command(VoiceCommand::JoinLastChannel);
                    }
                    HitAction::CallConnectRpc => {
                        if voice_snap.configured {
                            discord_voice::send_command(VoiceCommand::Connect);
                        } else {
                            // Direct user straight to Settings -> Discord Voice RPC + setup guide!
                            expanded = false;
                            push_event(NotchConfigEvent::OpenDiscordSettings);
                        }
                    }
                    HitAction::CallOpenDiscord => {
                        focus_or_launch_discord();
                    }
                    HitAction::ShelfAddDialog => {
                        let picked = pick_files_dialog();
                        for p in picked {
                            if !shelf.iter().any(|s| s.path == p) {
                                if let Some(ent) = ShelfEntry::from_path(p) {
                                    shelf.insert(0, ent);
                                }
                            }
                        }
                        if shelf.len() > 24 {
                            shelf.truncate(24);
                        }
                    }
                    HitAction::ShelfClear => shelf.clear(),
                    HitAction::ShelfOpen(i) => {
                        if let Some(ent) = shelf.get(i) {
                            open_path(&ent.path);
                        }
                    }
                    HitAction::ShelfReveal(i) => {
                        if let Some(ent) = shelf.get(i) {
                            reveal_in_explorer(&ent.path);
                        }
                    }
                    HitAction::ShelfRemove(i) => {
                        if i < shelf.len() {
                            shelf.remove(i);
                        }
                    }
                    HitAction::ClipSnip => launch_uri("ms-screenclip:"),
                    HitAction::ClipOpenFolder => open_captures_folder(),
                    HitAction::ClipRefresh => last_clips_poll = None,
                    HitAction::ClipOpen(i) => {
                        if let Some(c) = clips.get(i) {
                            open_path(&c.path);
                        }
                    }
                    HitAction::ClipReveal(i) => {
                        if let Some(c) = clips.get(i) {
                            reveal_in_explorer(&c.path);
                        }
                    }
                }
            } else if menu_open || member_menu.is_some() {
                menu_open = false;
                member_menu = None;
                dragging_hue = false;
            }
        }

        // Right-click on a Discord member opens the full Member Moderation Menu;
        // right-click anywhere else toggles Normal Pill ↔ Thin Strip mode!
        for (rx, ry) in iq.rclicks {
            dirty = true;
            if expanded && panel == NotchPanel::Call {
                if let Some(hit) = last_hits.iter().rev().find(|h| {
                    matches!(h.action, HitAction::CallMember(_)) && h.rect.contains(rx, ry)
                }) {
                    if let HitAction::CallMember(i) = hit.action {
                        menu_open = false;
                        member_menu = Some(i);
                        continue;
                    }
                }
            }
            stealth_hover_at = None;
            menu_open = false;
            member_menu = None;
            dragging_hue = false;
            dismissed_until_leave = false;
            if local_stealth {
                local_stealth = false;
                expanded = false;
                push_event(NotchConfigEvent::SetStealth(false));
            } else {
                local_stealth = true;
                expanded = false;
                push_event(NotchConfigEvent::SetStealth(true));
            }
        }

        for d in iq.wheels {
            if expanded && panel == NotchPanel::Todo {
                todo_scroll = (todo_scroll - d * 28.0).clamp(0.0, (local_todos.len() as f32 * 32.0 - 120.0).max(0.0));
                dirty = true;
            } else if expanded && panel == NotchPanel::Notifs {
                let max_s = (notif_history.len() as f32 * 54.0 - 220.0).max(0.0);
                notif_scroll = (notif_scroll - d * 36.0).clamp(0.0, max_s);
                dirty = true;
            }
        }

        for vk in iq.keys {
            dirty = true;
            if vk == VK_ESCAPE.0 {
                if menu_open || member_menu.is_some() {
                    menu_open = false;
                    member_menu = None;
                    dragging_hue = false;
                } else if todo_focused {
                    todo_focused = false;
                    set_keyboard_focus_mode(hit_hwnd, false);
                } else if expanded {
                    dismissed_until_leave = true;
                    expanded = false;
                }
            } else if vk == VK_BACK.0 && todo_focused {
                todo_input.pop();
            } else if vk == VK_RETURN.0 && todo_focused {
                let txt = todo_input.trim().to_string();
                if !txt.is_empty() {
                    local_todos.insert(
                        0,
                        TodoItem {
                            id: format!("{}", start_at.elapsed().as_nanos()),
                            text: txt,
                            done: false,
                        },
                    );
                    todo_input.clear();
                    push_event(NotchConfigEvent::SetTodos(local_profile.clone(), local_todos.clone()));
                }
            }
        }
        if todo_focused {
            for ch in iq.chars {
                if !ch.is_control() && todo_input.chars().count() < 120 {
                    todo_input.push(ch);
                    dirty = true;
                }
            }
        }

        if bench_mode {
            bench_frame = bench_frame.wrapping_add(1);
            match bench_frame {
                10 => { expanded = true; panel = NotchPanel::Music; dirty = true; }
                75 => { panel = NotchPanel::Todo; tab_pill_x.set_target(3.0); dirty = true; }
                135 => { panel = NotchPanel::Focus; tab_pill_x.set_target(4.0); dirty = true; }
                195 => { expanded = false; local_stealth = true; dirty = true; }
                235 => { break; }
                _ => {}
            }
        }

        // 7. Step analytical springs (`dt` clamped, frame-rate independent!)
        let now = Instant::now();
        let dt = now.saturating_duration_since(last_tick).as_secs_f32().clamp(0.001, 0.05);
        last_tick = now;

        let stealth = local_stealth && !expanded && !menu_open && active_toast.is_none();
        let toast_ref = if !expanded && !stealth {
            active_toast.as_ref().map(|(t, _, _, _)| t)
        } else {
            None
        };
        let toast_progress = if toast_ref.is_some() {
            active_toast
                .as_ref()
                .map(|(_, at, _, _)| (1.0 - at.elapsed().as_secs_f32() / 5.0).clamp(0.0, 1.0))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        let notifs_slice: Vec<NotifHistoryItem> = notif_history.iter().cloned().collect();
        let has_lyrics = lyrics_shown && lyrics_lines.as_ref().map(|v| !v.is_empty()).unwrap_or(false);
        let (tw, th) = if expanded {
            panel.target_size(has_lyrics, local_shape)
        } else if toast_ref.is_some() {
            (356.0, 54.0)
        } else {
            resting_size(local_shape, stealth, focus.running, media.playing)
        };
        let target_top = if local_shape == NotchShape::Island && !stealth { 8.0 } else { 0.0 };

        width.set_target(tw);
        height.set_target(th);
        top_offset.set_target(target_top);

        let wm = width.step(dt, local_reduced);
        let hm = height.step(dt, local_reduced);
        let om = top_offset.step(dt, local_reduced);
        let tm = tab_pill_x.step(dt, local_reduced);
        let pm = if pulse.target > 0.0 {
            let m = pulse.step(dt, local_reduced);
            if !m && pulse.value > 0.9 {
                pulse.set_target(0.0);
                true
            } else {
                m
            }
        } else {
            pulse.step(dt, local_reduced)
        };

        let aurora = local_flow_mode > 0 && !local_reduced && !stealth;
        let call_live = expanded && panel == NotchPanel::Call && voice_snap.connected && voice_snap.channel_id.is_some();
        let toast_live = toast_ref.is_some();
        let animating = wm || hm || om || tm || pm || aurora || call_live || toast_live || (media.playing && !stealth) || (focus.running && expanded) || stealth_hover_at.is_some();

        let (rest_w, rest_h) = resting_size(local_shape, false, focus.running, media.playing);
        let (exp_w, exp_h) = panel.target_size(has_lyrics, local_shape);
        let fx = ((width.value - rest_w) / (exp_w - rest_w).max(1.0)).clamp(0.0, 1.0);
        let fy = ((height.value - rest_h) / (exp_h - rest_h).max(1.0)).clamp(0.0, 1.0);
        let open_t = (fx * 0.45 + fy * 0.55).clamp(0.0, 1.0);
        let content_alpha = if expanded || open_t > 0.65 {
            content_reveal_alpha(open_t, local_reduced)
        } else {
            0.0
        };
        let rest_alpha = (1.0 - open_t * 2.4).clamp(0.0, 1.0);

        let pulse_expand = pulse.value.clamp(0.0, 1.3) * 8.0;
        let cur_w = (width.value + pulse_expand).clamp(96.0, VP_W - 8.0);
        let cur_h = (height.value + pulse_expand * 0.35).clamp(9.0, VP_H - 12.0);
        let notch_rect = FRect::new((VP_W - cur_w) * 0.5, top_offset.value.max(0.0), cur_w, cur_h);
        last_notch_rect = notch_rect;

        // 8. Render frame ONLY when dirty or animating (`0%` idle CPU!)
        if dirty || animating || bench_mode {
            dirty = false;
            telemetry.record_notch_frame(animating);
            let focus_frac = {
                let rem = focus.remaining_secs;
                let tot = focus.duration_secs.max(1) as f32;
                (rem / tot).clamp(0.0, 1.0)
            };
            let focus_txt = focus.display_mm_ss();
            let snap = DrawSnapshot {
                shape: local_shape,
                theme: local_theme,
                custom_hex: &local_custom_hex,
                stealth,
                stealth_hover_frac,
                click_to_open: local_click_to_open,
                flow_mode: local_flow_mode,
                glass_density: local_glass_density,
                expanded,
                panel,
                tab_pill_x: tab_pill_x.value,
                content_alpha,
                rest_alpha,
                toast: toast_ref,
                toast_progress,
                notifs: &notifs_slice,
                notif_scroll,
                unread_notifs,
                clock_text: &clock_text,
                media: &media,
                lyrics: lyrics_lines.as_deref(),
                lyrics_shown,
                lyrics_source: &lyrics_source,
                focus_running: focus.running,
                focus_text: &focus_txt,
                focus_frac,
                todos: &local_todos,
                todo_input: &todo_input,
                todo_focused,
                todo_scroll,
                call: &call_status,
                voice: &voice_snap,
                shelf: &shelf,
                clip_preview: clip_preview.as_deref(),
                clips: &clips,
                menu_open,
                member_menu,
                hovered_pt: hover_pt,
                elapsed_s: start_at.elapsed().as_secs_f32(),
                notch_rect,
            };

            renderer.begin_frame();
            let out = render_notch(&mut renderer, &snap, VP_W, VP_H);
            let _ = renderer.end_frame();

            last_hits = out.hits;
            last_menu_rect = out.menu_rect;
            last_hue_bar = out.hue_bar_rect;
            last_seek_bar = out.seek_bar_rect;

            let pad = if stealth { 10.0 } else { 4.0 };
            let prim = (
                ((notch_rect.x - pad) * dpi).round() as i32,
                (if local_shape == NotchShape::Island && !stealth { 0 } else { ((notch_rect.y - pad) * dpi).round() as i32 }),
                ((notch_rect.right() + pad) * dpi).round() as i32,
                ((notch_rect.bottom() + pad) * dpi).round() as i32,
            );
            let sec = last_menu_rect.map(|m| {
                (
                    ((m.x - 2.0) * dpi).round() as i32,
                    ((m.y - 2.0) * dpi).round() as i32,
                    ((m.right() + 2.0) * dpi).round() as i32,
                    ((m.bottom() + 2.0) * dpi).round() as i32,
                )
            });
            hit_mask.update(x_px, y_px, prim, sec, true);
        }

        // 9. Adaptive pacing: full 180 Hz when animating (vblank-paced on GPU), near-zero CPU when idle!
        if wm || hm || om || tm || pm || dragging_hue || dragging_seek {
            if !renderer.is_gpu {
                wait_msg_or_timeout(5);
            }
        } else if aurora || call_live || (media.playing && !stealth) || stealth_hover_at.is_some() {
            wait_msg_or_timeout(12);
        } else if cursor_in_any || hover_leave_at.is_some() {
            wait_msg_or_timeout(10);
        } else {
            wait_msg_or_timeout(20);
        }
    }
    unsafe {
        let _ = KillTimer(hit_hwnd, alive_timer_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord_voice::DiscordVoiceSnapshot;
    use crate::notch_native::imaging::pbgra_to_rgba;
    use crate::notch_native::render::{corner_radii, parse_hex_rgb};

    #[test]
    fn notch_native_shapes_and_sizes_are_valid() {
        assert_eq!(corner_radii(NotchShape::Attached, false), (0.0, 0.0, 22.0, 22.0));
        assert_eq!(corner_radii(NotchShape::Island, false), (22.0, 22.0, 22.0, 22.0));
        assert_eq!(corner_radii(NotchShape::Bar, false), (0.0, 0.0, 15.0, 15.0));
        assert_eq!(parse_hex_rgb("#FF66AA"), [255, 102, 170]);
        let (mw, mh) = NotchPanel::Music.target_size(true, NotchShape::Island);
        assert!(mw > 600.0 && mh <= 190.0, "lyrics must sit side-by-side in a compact wide island");
        assert!(current_clock_12h().ends_with("AM") || current_clock_12h().ends_with("PM"));
        let w_plain = crate::ui::quick_hub::dot_matrix_size("8:12", 2.0).x;
        let w_ampm = crate::ui::quick_hub::dot_matrix_size("8:12 PM", 2.0).x;
        assert!(w_ampm > w_plain + 20.0, "dot-matrix clock must render AM/PM glyphs");
    }

    #[test]
    fn renders_side_by_side_lyrics_and_custom_studio() {
        let mut r = Renderer::new_offscreen(700, 540, 1.0).expect("D2D software renderer");
        let dir = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .map(|p| p.join("PrismDeck").join("notch_v9_check"));
        if let Some(ref d) = dir {
            let _ = std::fs::create_dir_all(d);
        }

        let media = NowPlayingInfo {
            active: true,
            playing: true,
            title: "LAW NASYANY".into(),
            artist: "Lege-Cy · Ismail Nosrat".into(),
            app_name: "sonora".into(),
            pos_secs: 64.0,
            dur_secs: 185.0,
            session_idx: 0,
            session_count: 2,
            ..Default::default()
        };
        let lyrics = vec![
            LyricsLine { time_secs: 40.0, text: "أول سطر في الأغنية".into() },
            LyricsLine { time_secs: 50.0, text: "أجي أتكلم أحما السقا".into() },
            LyricsLine { time_secs: 60.0, text: "شاب بسكوتة يعني متسقسق".into() },
            LyricsLine { time_secs: 72.0, text: "والليلة دي مش هنام".into() },
            LyricsLine { time_secs: 84.0, text: "وإنت زبوني جاي تدقدق".into() },
        ];

        let demo_voice = DiscordVoiceSnapshot {
            connected: true,
            configured: true,
            has_bot_token: false,
            status_text: "Connected to Discord Voice".into(),
            guild_id: Some("111111111111111111".into()),
            channel_id: Some("123456789012345678".into()),
            last_action_msg: None,
            channel_name: "Alone | Lonely".into(),
            self_user_id: "1".into(),
            mute: false,
            deaf: false,
            members: vec![
                discord_voice::VoiceMember { user_id: "1".into(), name: "Ziad".into(), avatar_hash: None, speaking: true, muted: false, deafened: false, local_muted: false, avatar_pbgra: None, avatar_id: 0 },
                discord_voice::VoiceMember { user_id: "2".into(), name: "Omar".into(), avatar_hash: None, speaking: false, muted: false, deafened: false, local_muted: false, avatar_pbgra: None, avatar_id: 0 },
                discord_voice::VoiceMember { user_id: "3".into(), name: "Karim".into(), avatar_hash: None, speaking: false, muted: true, deafened: false, local_muted: false, avatar_pbgra: None, avatar_id: 0 },
            ],
            voice_channels: vec![("201".into(), "General".into()), ("202".into(), "Chill".into())],
            last_channel_id: "123456789012345678".into(),
            last_channel_name: "Alone | Lonely".into(),
            version: 1,
        };
        let demo_call = CallStatus {
            active_app: Some("Discord".into()),
            channel_label: "#gaming".into(),
            detail: "Connected · live mic active".into(),
            in_voice: true,
            mic_muted: false,
            deafened: false,
            mic_peak: 0.65,
            has_mic: true,
        };
        let demo_toast = NotchToast {
            app: "Discord".into(),
            title: "Voice connected".into(),
            body: "#gaming · live mic active".into(),
            badge: "D".into(),
            accent: [88, 101, 242],
            icon_key: 0,
        };
        let demo_history = vec![
            NotifHistoryItem {
                toast: demo_toast.clone(),
                aumid: String::new(),
                app_hint: "Discord".into(),
                received_at: Instant::now(),
                target_panel: Some(NotchPanel::Call),
            },
            NotifHistoryItem {
                toast: NotchToast {
                    app: "WhatsApp".into(),
                    title: "Omar".into(),
                    body: "Hop in game in 5?".into(),
                    badge: "W".into(),
                    accent: [37, 211, 102],
                    icon_key: 0,
                },
                aumid: String::new(),
                app_hint: "WhatsApp".into(),
                received_at: Instant::now(),
                target_panel: None,
            },
        ];
        let demo_shelf = vec![
            ShelfEntry { path: std::path::PathBuf::from("C:\\tmp\\notes.pdf"), name: "notes.pdf".into(), size_label: "1.4 MB".into(), is_image: false },
            ShelfEntry { path: std::path::PathBuf::from("C:\\tmp\\shot.png"), name: "shot.png".into(), size_label: "420 KB".into(), is_image: true },
        ];
        let demo_clips = vec![
            ClipCard { path: std::path::PathBuf::from("C:\\tmp\\a.mp4"), name: "clip_01.mp4".into(), meta_label: "2m ago · 8.4 MB".into(), is_video: true, thumb_pbgra: None, thumb_id: 1 },
            ClipCard { path: std::path::PathBuf::from("C:\\tmp\\b.png"), name: "snap_02.png".into(), meta_label: "5m ago · 610 KB".into(), is_video: false, thumb_pbgra: None, thumb_id: 2 },
        ];

        let cases = vec![
            ("01_side_by_side_music_lyrics.png", NotchPanel::Music, NotchShape::Island, NotchTheme::Ocean, "#0EA5E9", false, 0.0, true, false, false, FRect::new(34.0, 8.0, 632.0, 178.0)),
            ("02_studio_12_themes.png", NotchPanel::Music, NotchShape::Island, NotchTheme::Obsidian, "#93C5FD", false, 0.0, true, true, false, FRect::new(34.0, 8.0, 632.0, 178.0)),
            ("03_call_rpc_members.png", NotchPanel::Call, NotchShape::Attached, NotchTheme::PrismGlass, "#38BDF8", false, 0.0, true, false, false, FRect::new(128.0, 0.0, 444.0, 204.0)),
            ("04_pearl_light_glass.png", NotchPanel::Music, NotchShape::Island, NotchTheme::CrystalFrost, "#2563EB", false, 0.0, true, false, false, FRect::new(34.0, 8.0, 632.0, 178.0)),
            ("05_cyber_clips.png", NotchPanel::Record, NotchShape::Island, NotchTheme::Cyber, "#A3E635", false, 0.0, true, false, false, FRect::new(91.0, 8.0, 518.0, 248.0)),
            ("06_collapsed_spinning_music.png", NotchPanel::Music, NotchShape::Attached, NotchTheme::PrismGlass, "#38BDF8", false, 0.0, false, false, false, FRect::new(230.0, 0.0, 240.0, 34.0)),
            ("07_clickable_toast.png", NotchPanel::Music, NotchShape::Attached, NotchTheme::PrismGlass, "#38BDF8", false, 0.0, false, false, true, FRect::new(172.0, 0.0, 356.0, 54.0)),
            ("08_focus_dot_matrix.png", NotchPanel::Focus, NotchShape::Island, NotchTheme::Ocean, "#0EA5E9", false, 0.0, true, false, false, FRect::new(146.0, 8.0, 408.0, 186.0)),
            ("09_collapsed_dot_matrix_clock.png", NotchPanel::Music, NotchShape::Attached, NotchTheme::PrismGlass, "#38BDF8", false, 0.0, false, false, false, FRect::new(267.0, 0.0, 166.0, 34.0)),
            ("10_member_mod_menu.png", NotchPanel::Call, NotchShape::Island, NotchTheme::PrismGlass, "#38BDF8", false, 0.0, true, false, false, FRect::new(128.0, 8.0, 444.0, 204.0)),
            ("11_stealth_liquid_strip.png", NotchPanel::Music, NotchShape::Island, NotchTheme::PrismGlass, "#38BDF8", true, 0.35, false, false, false, FRect::new(262.0, 4.0, 176.0, 12.0)),
            ("12_notifications_history.png", NotchPanel::Notifs, NotchShape::Island, NotchTheme::PrismGlass, "#38BDF8", false, 0.0, true, false, false, FRect::new(122.0, 8.0, 456.0, 282.0)),
            ("13_flowing_aurora_studio.png", NotchPanel::Music, NotchShape::Island, NotchTheme::Aurora, "#38BDF8", false, 0.0, true, true, false, FRect::new(34.0, 8.0, 632.0, 178.0)),
        ];

        let mut paused_media = media.clone();
        paused_media.playing = false;
        for (name, panel, shape, theme, hex, stealth, shf, expanded, menu, show_toast, rect) in cases {
            let snap = DrawSnapshot {
                shape,
                theme,
                custom_hex: hex,
                stealth,
                stealth_hover_frac: shf,
                click_to_open: false,
                flow_mode: if name == "13_flowing_aurora_studio.png" { 2 } else { 1 },
                glass_density: 1,
                expanded,
                panel,
                tab_pill_x: panel.index() as f32,
                content_alpha: if expanded { 1.0 } else { 0.0 },
                rest_alpha: if expanded { 0.0 } else { 1.0 },
                toast: if show_toast { Some(&demo_toast) } else { None },
                toast_progress: if show_toast { 0.65 } else { 0.0 },
                notifs: &demo_history,
                notif_scroll: 0.0,
                unread_notifs: if panel == NotchPanel::Notifs { 0 } else { 2 },
                clock_text: "8:42 PM",
                media: if name == "09_collapsed_dot_matrix_clock.png" { &paused_media } else { &media },
                lyrics: Some(&lyrics),
                lyrics_shown: true,
                lyrics_source: "Local cache",
                focus_running: false,
                focus_text: "25:00",
                focus_frac: 1.0,
                todos: &[],
                todo_input: "",
                todo_focused: false,
                todo_scroll: 0.0,
                call: &demo_call,
                voice: &demo_voice,
                shelf: &demo_shelf,
                clip_preview: Some("https://github.com/iv0rtexx/PrismDeck"),
                clips: &demo_clips,
                menu_open: menu,
                member_menu: if name == "10_member_mod_menu.png" { Some(1) } else { None },
                hovered_pt: None,
                elapsed_s: 1.5,
                notch_rect: rect,
            };
            r.begin_frame();
            render_notch(&mut r, &snap, 700.0, 540.0);
            let _ = r.end_frame();
            let pbgra = r.read_soft_pbgra().expect("soft DIB");
            let rgba = pbgra_to_rgba(pbgra);
            assert_eq!(rgba[3], 0, "{name}: outer corner must stay transparent");
            if let Some(ref d) = dir {
                let img = image::RgbaImage::from_raw(700, 540, rgba).expect("rgba");
                let _ = img.save(d.join(name));
            }
        }
    }
}
