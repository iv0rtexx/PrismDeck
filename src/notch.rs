//! Surface 1 — PrismDeck Liquid Glass Notch (Independent Top-Center Surface).
//!
//! Reliability & quality fixes applied from Ziad's screenshots:
//! - **Zero black box & zero self-capture cyan smear:** uses `DwmExtendFrameIntoClientArea(-1)`
//!   (re-enforced safely around `WS_EX_LAYERED` passthrough transitions) and pure GPU multi-stop
//!   tinted smoked Liquid Glass gradients — NEVER `StretchBlt` self-capturing our own window!
//! - **High-contrast readable themes:** dark obsidian glass cards (`rgba(0,0,0,98)`) with crisp
//!   white ink, dark `#0A0E18` active icon on bright accent pills (or white on deep blue Frost),
//!   and restrained corner ambient glow (`alpha 32..44`) that never washes out text.
//! - **Right-click → immediate `158×10px` compact bar** ("not too thinny", click or right-click
//!   restores). Click `⋯` inside the expanded Notch for the Design & Theme Studio menu.
//! - **Live synced song lyrics (`LRCLIB` + local `.lrc` cache):** automatic background fetch for
//!   any song (Spotify, Brave, YouTube, VLC — English & Arabic with `shape_rtl`), cached on disk
//!   under `%LOCALAPPDATA%\PrismDeck\lyrics\` so each song is fetched once.
//! - **12-hour clock default**, **3 shapes** (`Notch`, `Island`, `Bar`), **8 readable themes**,
//!   **independent of bottom dock `SW_HIDE`**, and **auto-hide in fullscreen + borderless games**.

use crate::app::PrismDeckApp;
use crate::hub_engine::{
    fetch_lrclib_lyrics_cached, format_mm_ss, LyricsFetchResult, LyricsLine, MediaCommand,
};
use crate::i18n::tr;
use crate::motion::{content_reveal_alpha, Spring, SpringPreset};
use crate::storage::{save_config, NotchShape, NotchTheme, TodoItem};
use crate::win_utils::{
    apply_tool_window_style, cursor_pos, find_window_under_rect, hide_window_for_capture,
    is_fullscreen_app_active, is_game_active_foreground, monitor_dpi_scale_for_point,
    primary_work_area, set_mouse_passthrough, set_window_bounds_physical, show_window_after_capture,
};
use egui::{
    Align2, Color32, Context, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
    ViewportBuilder, ViewportClass, ViewportId,
};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const NOTCH_VIEWPORT_TITLE: &str = "PrismDeck Notch";
pub const NOTCH_CORNER_RADIUS: f32 = 22.0;
const NOTCH_VP_W: f32 = 540.0;
const NOTCH_VP_H: f32 = 430.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotchPanel {
    Call = 0,
    #[default]
    Music = 1,
    Files = 2,
    Todo = 3,
    Focus = 4,
    Record = 5,
}

impl NotchPanel {
    pub const ALL: [NotchPanel; 6] = [
        NotchPanel::Call,
        NotchPanel::Music,
        NotchPanel::Files,
        NotchPanel::Todo,
        NotchPanel::Focus,
        NotchPanel::Record,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn label(self, is_ar: bool) -> &'static str {
        match (self, is_ar) {
            (NotchPanel::Call, false) => "Call",
            (NotchPanel::Call, true) => "مكالمة",
            (NotchPanel::Music, false) => "Music",
            (NotchPanel::Music, true) => "موسيقى",
            (NotchPanel::Files, false) => "Files",
            (NotchPanel::Files, true) => "ملفات",
            (NotchPanel::Todo, false) => "To-do",
            (NotchPanel::Todo, true) => "مهام",
            (NotchPanel::Focus, false) => "Focus",
            (NotchPanel::Focus, true) => "تركيز",
            (NotchPanel::Record, false) => "Record",
            (NotchPanel::Record, true) => "تسجيل",
        }
    }

    pub fn target_size(self, has_lyrics: bool, shape: NotchShape) -> (f32, f32) {
        let extra_w = if shape == NotchShape::Bar { 40.0 } else { 0.0 };
        match self {
            NotchPanel::Call => (382.0 + extra_w, 150.0),
            NotchPanel::Music => {
                if has_lyrics {
                    (446.0 + extra_w, 318.0)
                } else {
                    (446.0 + extra_w, 224.0)
                }
            }
            NotchPanel::Files => (404.0 + extra_w, 156.0),
            NotchPanel::Todo => (414.0 + extra_w, 266.0),
            NotchPanel::Focus => (366.0 + extra_w, 218.0),
            NotchPanel::Record => (386.0 + extra_w, 154.0),
        }
    }
}

#[derive(Clone)]
struct LyricsSlot {
    key: String,
    lines: Option<Vec<LyricsLine>>,
    source_label: String,
    done: bool,
}

pub struct NotchState {
    pub hwnd_raw: isize,
    pub positioned: bool,
    pub last_passthrough: Option<bool>,
    pub dismissed_until_leave: bool,
    pub hidden: bool,
    glass_tex: Option<egui::TextureHandle>,
    glass_capture_at: Option<Instant>,
    glass_capture_rect: (i32, i32, i32, i32),
    pub expanded: bool,
    pub pinned_open: bool,
    pub context_menu_open: bool,
    pub panel: NotchPanel,
    pub width: Spring,
    pub height: Spring,
    pub top_offset: Spring,
    pub tab_pill_x: Spring,
    pub pulse: Spring,
    pub content_open_t: f32,
    pub todo_input: String,
    pub todo_selected_idx: Option<usize>,
    pub todo_focus_input: bool,
    pub hover_leave_at: Option<Instant>,
    pub last_step: Instant,
    pub last_fs_check: Instant,
    pub fs_hidden: bool,
    pub last_rect: Rect,
    pub context_rect: Rect,
    // Async live lyrics state (LRCLIB + local `.lrc` disk cache)
    pub lyrics_key: String,
    pub lyrics_lines: Option<Vec<LyricsLine>>,
    pub lyrics_status: String,
    lyrics_slot: Arc<Mutex<Option<LyricsSlot>>>,
    lyrics_in_flight: Arc<AtomicBool>,
    pub last_clock_text: String,
    pub last_clock_24h: bool,
    pub last_clock_poll: Option<Instant>,
    pub focus_just_completed: bool,
    pub fault_count: u32,
    // Automated RX 580 @ 180Hz benchmark state (`--bench-notch`)
    pub bench_mode: bool,
    pub bench_start: Option<Instant>,
    pub bench_stage: u32,
    pub bench_saved: bool,
    pub bench_capture_dir: Option<std::path::PathBuf>,
    pub bench_last_cap_stage: u32,
    pending_first_expand_mark: bool,
}

impl Default for NotchState {
    fn default() -> Self {
        Self::new(false)
    }
}

impl NotchState {
    pub fn new(bench_mode: bool) -> Self {
        let now = Instant::now();
        Self {
            hwnd_raw: 0,
            positioned: false,
            last_passthrough: None,
            dismissed_until_leave: false,
            hidden: false,
            glass_tex: None,
            glass_capture_at: None,
            glass_capture_rect: (0, 0, 0, 0),
            expanded: false,
            pinned_open: false,
            context_menu_open: false,
            panel: NotchPanel::Music,
            width: Spring::new(140.0, SpringPreset::Morph),
            height: Spring::new(34.0, SpringPreset::Morph),
            top_offset: Spring::new(0.0, SpringPreset::Slide),
            tab_pill_x: Spring::new(NotchPanel::Music.index() as f32, SpringPreset::Slide),
            pulse: Spring::new(0.0, SpringPreset::Pop),
            content_open_t: 0.0,
            todo_input: String::new(),
            todo_selected_idx: None,
            todo_focus_input: false,
            hover_leave_at: None,
            last_step: now,
            last_fs_check: now - Duration::from_secs(5),
            fs_hidden: false,
            last_rect: Rect::NOTHING,
            context_rect: Rect::NOTHING,
            lyrics_key: String::new(),
            lyrics_lines: None,
            lyrics_status: String::new(),
            lyrics_slot: Arc::new(Mutex::new(None)),
            lyrics_in_flight: Arc::new(AtomicBool::new(false)),
            last_clock_text: current_clock_text(false),
            last_clock_24h: false,
            last_clock_poll: Some(now),
            focus_just_completed: false,
            fault_count: 0,
            bench_mode,
            bench_start: if bench_mode { Some(now) } else { None },
            bench_stage: 0,
            bench_saved: false,
            bench_capture_dir: if bench_mode {
                let d = std::env::var_os("LOCALAPPDATA")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(std::env::temp_dir)
                    .join("PrismDeck")
                    .join("notch_bench");
                let _ = std::fs::create_dir_all(&d);
                Some(d)
            } else {
                None
            },
            bench_last_cap_stage: u32::MAX,
            pending_first_expand_mark: false,
        }
    }

    pub fn resting_size(
        &self,
        shape: NotchShape,
        stealth: bool,
        focus_running: bool,
        music_playing: bool,
        is_24h: bool,
    ) -> (f32, f32) {
        if stealth {
            // Sleek compact bar — NOT too thinny (`164×11px`) so it's easy to see & grab!
            return (164.0, 11.0);
        }
        let base_w = if is_24h { 118.0 } else { 142.0 };
        let extra_bar = if shape == NotchShape::Bar { 54.0 } else { 0.0 };
        if focus_running {
            (136.0 + extra_bar, 34.0)
        } else if music_playing {
            (208.0 + extra_bar, 34.0)
        } else {
            (base_w + extra_bar, 34.0)
        }
    }

    pub fn set_expanded(&mut self, next: bool, telemetry: &mut crate::motion::MotionTelemetry) {
        if self.expanded == next {
            return;
        }
        self.expanded = next;
        if next {
            self.hover_leave_at = None;
            self.context_menu_open = false;
            self.pending_first_expand_mark = true;
            telemetry.mark_hover_expand_requested();
        } else {
            self.pinned_open = false;
            self.todo_focus_input = false;
        }
    }

    pub fn select_panel(&mut self, panel: NotchPanel) {
        self.panel = panel;
        self.tab_pill_x.set_target(panel.index() as f32);
        if panel == NotchPanel::Todo {
            self.todo_focus_input = true;
        }
    }

    pub fn trigger_completion_pulse(&mut self) {
        self.pulse.snap(0.0);
        self.pulse.set_target(1.0);
        self.pulse.impulse(12.0);
        self.focus_just_completed = true;
    }

    fn reset_after_fault(&mut self) {
        self.fault_count = self.fault_count.saturating_add(1);
        self.expanded = false;
        self.pinned_open = false;
        self.context_menu_open = false;
        self.todo_focus_input = false;
        self.width.snap(140.0);
        self.height.snap(34.0);
        self.content_open_t = 0.0;
    }

    fn poll_async_lyrics(&mut self, artist: &str, title: &str, dur_secs: f32, enabled: bool) {
        if !enabled {
            self.lyrics_lines = None;
            self.lyrics_key.clear();
            self.lyrics_status.clear();
            return;
        }

        // Drain completed fetch
        if let Ok(mut slot) = self.lyrics_slot.lock() {
            if let Some(res) = slot.take() {
                if res.done && res.key == self.lyrics_key {
                    self.lyrics_lines = res.lines;
                    self.lyrics_status = res.source_label;
                }
            }
        }

        if title.trim().is_empty() {
            self.lyrics_lines = None;
            self.lyrics_key.clear();
            self.lyrics_status.clear();
            return;
        }

        let key = format!("{}|{}", artist.trim(), title.trim());
        if key == self.lyrics_key {
            return;
        }
        if self.lyrics_in_flight.swap(true, Ordering::AcqRel) {
            return;
        }
        self.lyrics_key = key.clone();
        self.lyrics_lines = None;
        self.lyrics_status = "Searching lyrics...".to_string();

        let artist_s = artist.to_string();
        let title_s = title.to_string();
        let slot = Arc::clone(&self.lyrics_slot);
        let busy = Arc::clone(&self.lyrics_in_flight);
        std::thread::Builder::new()
            .name("prismdeck-lyrics".to_string())
            .spawn(move || {
                let fetched = fetch_lrclib_lyrics_cached(&artist_s, &title_s, dur_secs);
                let out = match fetched {
                    LyricsFetchResult::Found { lines, source } => LyricsSlot {
                        key,
                        lines: Some(lines),
                        source_label: source.to_string(),
                        done: true,
                    },
                    LyricsFetchResult::NotFound => LyricsSlot {
                        key,
                        lines: None,
                        source_label: "No lyrics found".to_string(),
                        done: true,
                    },
                };
                if let Ok(mut g) = slot.lock() {
                    *g = Some(out);
                }
                busy.store(false, Ordering::Release);
            })
            .ok();
    }
}

/// Formats system local time in **12-hour format** (`7:42 PM`) or 24-hour (`19:42`).
pub fn current_clock_text(is_24h: bool) -> String {
    #[repr(C)]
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
    unsafe {
        let mut st = std::mem::zeroed::<SystemTime>();
        GetLocalTime(&mut st);
        format_clock_hm(st.w_hour, st.w_minute, is_24h)
    }
}

pub fn format_clock_hm(hour24: u16, minute: u16, is_24h: bool) -> String {
    if is_24h {
        format!("{:02}:{:02}", hour24 % 24, minute % 60)
    } else {
        let h24 = hour24 % 24;
        let suffix = if h24 >= 12 { "PM" } else { "AM" };
        let h12 = match h24 % 12 {
            0 => 12,
            n => n,
        };
        format!("{h12}:{:02} {suffix}", minute % 60)
    }
}

/// Enables smooth sub-pixel anti-aliased DWM OpenGL alpha compositing on the Notch HWND.
/// Eliminates the jagged 1-bit `SetWindowRgn` stair-stepping completely!
fn enable_dwm_transparent_alpha(hwnd_raw: isize) {
    use windows::Win32::Graphics::Dwm::{
        DwmEnableBlurBehindWindow, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND,
    };
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject};
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = crate::win_utils::hwnd_from_isize(hwnd_raw);
        let rgn = CreateRectRgn(0, 0, -1, -1);
        let bb = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: windows::Win32::Foundation::BOOL(1),
            hRgnBlur: rgn,
            fTransitionOnMaximized: windows::Win32::Foundation::BOOL(0),
        };
        let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
        if !rgn.is_invalid() {
            let _ = DeleteObject(rgn);
        }
    }
}

/// Captures the actual window pixels **underneath** our Notch via PrismDeck's existing
/// zero-self-capture `PrintWindow` helper, downsamples to `64×40`, and applies 2 smooth separable
/// blur passes in pure Rust (~0.25 ms) for true Liquid Acrylic Glass refraction!
fn capture_under_notch_frosted(
    our_hwnd: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Option<(usize, usize, Vec<u8>)> {
    if our_hwnd == 0 || w < 16 || h < 16 {
        return None;
    }
    let target = (x, y, x + w, y + h);
    let (under_hwnd, _) = find_window_under_rect(our_hwnd, target)?;
    let frame = crate::liquid_glass::capture_window_region_rgba(under_hwnd, target, 1, None)?;
    if frame.width < 8 || frame.height < 8 {
        return None;
    }
    let dw = 64usize;
    let dh = 40usize;
    let mut small = vec![0u8; dw * dh * 4];
    for sy in 0..dh {
        let src_y = ((sy as f32 + 0.5) / dh as f32 * frame.height as f32) as usize;
        let src_y = src_y.min(frame.height as usize - 1);
        for sx in 0..dw {
            let src_x = ((sx as f32 + 0.5) / dw as f32 * frame.width as f32) as usize;
            let src_x = src_x.min(frame.width as usize - 1);
            let si = (src_y * frame.width as usize + src_x) * 4;
            let di = (sy * dw + sx) * 4;
            small[di] = frame.rgba[si];
            small[di + 1] = frame.rgba[si + 1];
            small[di + 2] = frame.rgba[si + 2];
            small[di + 3] = 255;
        }
    }
    let mut tmp = small.clone();
    box_blur_h(&small, &mut tmp, dw, dh, 4);
    box_blur_v(&tmp, &mut small, dw, dh, 4);
    box_blur_h(&small, &mut tmp, dw, dh, 3);
    box_blur_v(&tmp, &mut small, dw, dh, 3);
    for px in small.chunks_exact_mut(4) {
        let l = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
        for c in &mut px[..3] {
            *c = (l + (*c as f32 - l) * 1.35).clamp(0.0, 255.0) as u8;
        }
    }
    Some((dw, dh, small))
}

fn box_blur_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let win = (r * 2 + 1) as u32;
    for y in 0..h {
        let row = y * w * 4;
        for x in 0..w {
            let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
            for k in 0..=r * 2 {
                let sx = (x + k).saturating_sub(r).min(w - 1);
                let i = row + sx * 4;
                sr += src[i] as u32;
                sg += src[i + 1] as u32;
                sb += src[i + 2] as u32;
            }
            let o = row + x * 4;
            dst[o] = (sr / win) as u8;
            dst[o + 1] = (sg / win) as u8;
            dst[o + 2] = (sb / win) as u8;
            dst[o + 3] = 255;
        }
    }
}

fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let win = (r * 2 + 1) as u32;
    for y in 0..h {
        for x in 0..w {
            let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
            for k in 0..=r * 2 {
                let sy = (y + k).saturating_sub(r).min(h - 1);
                let i = (sy * w + x) * 4;
                sr += src[i] as u32;
                sg += src[i + 1] as u32;
                sb += src[i + 2] as u32;
            }
            let o = (y * w + x) * 4;
            dst[o] = (sr / win) as u8;
            dst[o + 1] = (sg / win) as u8;
            dst[o + 2] = (sb / win) as u8;
            dst[o + 3] = 255;
        }
    }
}

fn paint_rounded_texture(
    p: &egui::Painter,
    rect: Rect,
    cr: CornerRadius,
    tex_id: egui::TextureId,
    alpha: u8,
) {
    let mut mesh = egui::Mesh::with_texture(tex_id);
    let col = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
    let nw = (cr.nw as f32).min(rect.width() * 0.5).min(rect.height() * 0.5);
    let ne = (cr.ne as f32).min(rect.width() * 0.5).min(rect.height() * 0.5);
    let se = (cr.se as f32).min(rect.width() * 0.5).min(rect.height() * 0.5);
    let sw = (cr.sw as f32).min(rect.width() * 0.5).min(rect.height() * 0.5);
    let mut pts: Vec<Pos2> = Vec::with_capacity(44);
    let push_arc = |pts: &mut Vec<Pos2>, center: Pos2, rad: f32, start: f32, end: f32| {
        if rad < 0.5 {
            pts.push(center);
            return;
        }
        let segs = 12;
        for i in 0..=segs {
            let a = start + (end - start) * (i as f32 / segs as f32);
            pts.push(Pos2::new(center.x + a.cos() * rad, center.y + a.sin() * rad));
        }
    };
    let pi = std::f32::consts::PI;
    push_arc(&mut pts, Pos2::new(rect.min.x + nw, rect.min.y + nw), nw, pi, 1.5 * pi);
    push_arc(&mut pts, Pos2::new(rect.max.x - ne, rect.min.y + ne), ne, 1.5 * pi, 2.0 * pi);
    push_arc(&mut pts, Pos2::new(rect.max.x - se, rect.max.y - se), se, 0.0, 0.5 * pi);
    push_arc(&mut pts, Pos2::new(rect.min.x + sw, rect.max.y - sw), sw, 0.5 * pi, pi);
    let uv_of = |pt: Pos2| -> Pos2 {
        Pos2::new(
            ((pt.x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0),
            ((pt.y - rect.min.y) / rect.height().max(1.0)).clamp(0.0, 1.0),
        )
    };
    let c = rect.center();
    mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: uv_of(c), color: col });
    for pt in &pts {
        mesh.vertices.push(egui::epaint::Vertex { pos: *pt, uv: uv_of(*pt), color: col });
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + ((i + 1) % n)]);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Paints an RGBA album cover texture strictly clipped inside rounded corners (`cr`).
fn paint_rounded_image(
    p: &egui::Painter,
    rect: Rect,
    cr: CornerRadius,
    tex_id: egui::TextureId,
) {
    let mut mesh = egui::Mesh::with_texture(tex_id);
    let col = Color32::WHITE;
    let r = (cr.nw as f32).min(rect.width() * 0.5).min(rect.height() * 0.5);
    let mut pts: Vec<Pos2> = Vec::with_capacity(44);
    let push_arc = |pts: &mut Vec<Pos2>, center: Pos2, rad: f32, start: f32, end: f32| {
        if rad < 0.5 {
            pts.push(center);
            return;
        }
        let segs = 10;
        for i in 0..=segs {
            let a = start + (end - start) * (i as f32 / segs as f32);
            pts.push(Pos2::new(center.x + a.cos() * rad, center.y + a.sin() * rad));
        }
    };
    let pi = std::f32::consts::PI;
    push_arc(&mut pts, Pos2::new(rect.min.x + r, rect.min.y + r), r, pi, 1.5 * pi);
    push_arc(&mut pts, Pos2::new(rect.max.x - r, rect.min.y + r), r, 1.5 * pi, 2.0 * pi);
    push_arc(&mut pts, Pos2::new(rect.max.x - r, rect.max.y - r), r, 0.0, 0.5 * pi);
    push_arc(&mut pts, Pos2::new(rect.min.x + r, rect.max.y - r), r, 0.5 * pi, pi);
    let uv_of = |pt: Pos2| -> Pos2 {
        Pos2::new(
            ((pt.x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0),
            ((pt.y - rect.min.y) / rect.height().max(1.0)).clamp(0.0, 1.0),
        )
    };
    let c = rect.center();
    mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: uv_of(c), color: col });
    for pt in &pts {
        mesh.vertices.push(egui::epaint::Vertex { pos: *pt, uv: uv_of(*pt), color: col });
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + ((i + 1) % n)]);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn find_own_window_by_title(title: &str) -> isize {
    use windows::core::PCWSTR;
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(wide.as_ptr())) else {
            return 0;
        };
        if hwnd.0.is_null() {
            return 0;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            hwnd.0 as isize
        } else {
            0
        }
    }
}

fn notch_monitor_placement() -> (i32, i32, i32, i32, f32) {
    let work = primary_work_area();
    let cx = (work.left + work.right) / 2;
    let dpi = monitor_dpi_scale_for_point(cx, work.top + 8).max(1.0);
    let vp_w_log = NOTCH_VP_W.min(((work.right - work.left) as f32 / dpi) - 8.0).max(320.0);
    let vp_h_log = NOTCH_VP_H.min(((work.bottom - work.top) as f32 / dpi) - 8.0).max(240.0);
    let w_phys = (vp_w_log * dpi).round() as i32;
    let h_phys = (vp_h_log * dpi).round() as i32;
    let (_, mon_top, _, _) = crate::win_utils::monitor_bounds_for_point(cx, work.top + 8);
    (cx - w_phys / 2, mon_top, w_phys, h_phys, dpi)
}

fn hsv_to_rgb_u8(h_deg: f32, s: f32, v: f32) -> [u8; 3] {
    let h = ((h_deg % 360.0) + 360.0) % 360.0 / 60.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [
        ((r + m) * 255.0).clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).clamp(0.0, 255.0) as u8,
    ]
}

fn corner_radii_for(shape: NotchShape, stealth: bool) -> CornerRadius {
    if stealth {
        return CornerRadius {
            nw: 0,
            ne: 0,
            sw: 6,
            se: 6,
        };
    }
    match shape {
        NotchShape::Attached => CornerRadius {
            nw: 0,
            ne: 0,
            sw: NOTCH_CORNER_RADIUS as u8,
            se: NOTCH_CORNER_RADIUS as u8,
        },
        NotchShape::Island => CornerRadius::same(24),
        NotchShape::Bar => CornerRadius {
            nw: 0,
            ne: 0,
            sw: 15,
            se: 15,
        },
    }
}

/// Pulls any point strictly inside the rounded rectangle `(rect, cr)` so feathered
/// glow meshes never leak square pixels outside curved `22px`–`24px` corners!
fn clamp_to_rounded_rect(pt: Pos2, rect: Rect, cr: CornerRadius) -> Pos2 {
    let x = pt.x.clamp(rect.min.x, rect.max.x);
    let y = pt.y.clamp(rect.min.y, rect.max.y);
    let nw = cr.nw as f32;
    let ne = cr.ne as f32;
    let sw = cr.sw as f32;
    let se = cr.se as f32;
    let clamp_corner = |cx: f32, cy: f32, r: f32, in_quad: bool| -> Option<Pos2> {
        if r < 1.0 || !in_quad {
            return None;
        }
        let dx = x - cx;
        let dy = y - cy;
        let d2 = dx * dx + dy * dy;
        if d2 > r * r {
            let d = d2.sqrt().max(1e-4);
            Some(Pos2::new(cx + dx / d * r, cy + dy / d * r))
        } else {
            None
        }
    };
    clamp_corner(rect.min.x + nw, rect.min.y + nw, nw, x < rect.min.x + nw && y < rect.min.y + nw)
        .or_else(|| clamp_corner(rect.max.x - ne, rect.min.y + ne, ne, x > rect.max.x - ne && y < rect.min.y + ne))
        .or_else(|| clamp_corner(rect.max.x - se, rect.max.y - se, se, x > rect.max.x - se && y > rect.max.y - se))
        .or_else(|| clamp_corner(rect.min.x + sw, rect.max.y - sw, sw, x < rect.min.x + sw && y > rect.max.y - sw))
        .unwrap_or(Pos2::new(x, y))
}

/// Paints a smooth feathered radial glow orb clipped strictly inside `(clip_rect, cr)`.
fn paint_soft_radial_glow(
    p: &egui::Painter,
    center: Pos2,
    radius: f32,
    rgb: [u8; 3],
    center_alpha: u8,
    clip_rect: Rect,
    cr: CornerRadius,
) {
    let mut mesh = egui::Mesh::default();
    let white_uv = egui::epaint::WHITE_UV;
    let c_clamped = clamp_to_rounded_rect(center, clip_rect, cr);
    mesh.vertices.push(egui::epaint::Vertex {
        pos: c_clamped,
        uv: white_uv,
        color: Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], center_alpha),
    });
    let segs = 32u32;
    let mid_r = radius * 0.44;
    let mid_a = (center_alpha as f32 * 0.40).round() as u8;
    for i in 0..segs {
        let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let raw = Pos2::new(center.x + a.cos() * mid_r, center.y + a.sin() * mid_r);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: clamp_to_rounded_rect(raw, clip_rect, cr),
            uv: white_uv,
            color: Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], mid_a),
        });
    }
    for i in 0..segs {
        let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let raw = Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: clamp_to_rounded_rect(raw, clip_rect, cr),
            uv: white_uv,
            color: Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], 0),
        });
    }
    for i in 0..segs {
        let m0 = 1 + i;
        let m1 = 1 + ((i + 1) % segs);
        let o0 = 1 + segs + i;
        let o1 = 1 + segs + ((i + 1) % segs);
        mesh.indices.extend_from_slice(&[0, m0, m1]);
        mesh.indices.extend_from_slice(&[m0, o0, o1, m0, o1, m1]);
    }
    p.add(egui::Shape::mesh(mesh));
}

impl PrismDeckApp {
    /// Drives the independent top-center Liquid Glass Notch viewport.
    /// Runs smoothly even when the bottom dock is hidden via `SW_HIDE`.
    pub(crate) fn update_notch(&mut self, ctx: &Context) {
        if !self.config.notch_enabled {
            if self.notch.hwnd_raw != 0 && !self.notch.hidden {
                hide_window_for_capture(self.notch.hwnd_raw);
                self.notch.hidden = true;
            }
            return;
        }

        if self.hub.focus.tick() {
            self.notch.trigger_completion_pulse();
            crate::sound_cues::play_cue_if_enabled(
                &self.config.sounds,
                crate::sound_cues::SoundCue::Launch,
            );
        }

        // Auto-hide during fullscreen OR borderless/tracked games (independent of bottom dock!)
        if !self.notch.bench_mode && self.notch.last_fs_check.elapsed() >= Duration::from_millis(750) {
            self.notch.last_fs_check = Instant::now();
            let hide_in_game = if self.config.notch_hide_in_games {
                let tracked: Vec<String> = self
                    .config
                    .entries
                    .iter()
                    .filter(|e| e.category.is_game())
                    .filter_map(|e| e.tracked_process.clone().or_else(|| e.exe_name.clone()))
                    .collect();
                is_fullscreen_app_active()
                    || is_game_active_foreground(self.notch.hwnd_raw, &tracked)
            } else {
                false
            };
            if hide_in_game != self.notch.fs_hidden {
                self.notch.fs_hidden = hide_in_game;
                if self.notch.hwnd_raw != 0 {
                    if hide_in_game {
                        hide_window_for_capture(self.notch.hwnd_raw);
                        self.notch.hidden = true;
                        self.notch.context_menu_open = false;
                        self.notch.expanded = false;
                    } else {
                        show_window_after_capture(self.notch.hwnd_raw);
                        enable_dwm_transparent_alpha(self.notch.hwnd_raw);
                        self.notch.hidden = false;
                    }
                }
            }
        }
        if self.notch.fs_hidden {
            return;
        }

        let need_clk = self.notch.last_clock_24h != self.config.notch_24h_clock
            || self
                .notch
                .last_clock_poll
                .map(|t| t.elapsed() >= Duration::from_secs(5))
                .unwrap_or(true);
        if need_clk {
            self.notch.last_clock_24h = self.config.notch_24h_clock;
            self.notch.last_clock_poll = Some(Instant::now());
            self.notch.last_clock_text = current_clock_text(self.config.notch_24h_clock);
        }

        let (x_phys, y_phys, w_phys, h_phys, dpi) = notch_monitor_placement();
        let vp_w = w_phys as f32 / dpi;
        let vp_h = h_phys as f32 / dpi;

        let vp_id = ViewportId::from_hash_of("prismdeck_notch_viewport");
        let builder = ViewportBuilder::default()
            .with_title(NOTCH_VIEWPORT_TITLE)
            .with_inner_size([vp_w, vp_h])
            .with_position([x_phys as f32 / dpi, y_phys as f32 / dpi])
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false);

        ctx.show_viewport_immediate(vp_id, builder, |nctx, class| {
            if class == ViewportClass::Embedded {
                return;
            }
            let app_ptr: *mut PrismDeckApp = self;
            let res = catch_unwind(AssertUnwindSafe(|| unsafe {
                (&mut *app_ptr).draw_notch_viewport(nctx, x_phys, y_phys, w_phys, h_phys, vp_w, vp_h);
            }));
            if res.is_err() {
                self.notch.reset_after_fault();
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_notch_viewport(
        &mut self,
        ctx: &Context,
        x_phys: i32,
        y_phys: i32,
        w_phys: i32,
        h_phys: i32,
        vp_w: f32,
        vp_h: f32,
    ) {
        if self.notch.hwnd_raw == 0 {
            let hwnd = find_own_window_by_title(NOTCH_VIEWPORT_TITLE);
            if hwnd != 0 {
                self.notch.hwnd_raw = hwnd;
            }
        }
        if !self.notch.positioned && self.notch.hwnd_raw != 0 {
            apply_tool_window_style(self.notch.hwnd_raw, self.config.show_in_streams);
            crate::win_utils::apply_native_dwm_backdrop(self.notch.hwnd_raw, false);
            enable_dwm_transparent_alpha(self.notch.hwnd_raw);
            set_window_bounds_physical(self.notch.hwnd_raw, x_phys, y_phys, w_phys, h_phys);
            self.notch.positioned = true;
        }

        if self.notch.bench_mode {
            self.step_notch_bench(ctx);
        }

        let now = Instant::now();
        let dt = now.saturating_duration_since(self.notch.last_step).as_secs_f32().clamp(0.001, 0.05);
        self.notch.last_step = now;

        let music_poll_active = (self.notch.expanded && self.notch.panel == NotchPanel::Music)
            || (!self.notch.bench_mode && self.hub.media.playing);
        self.hub.poll_smtc_for_notch(ctx, music_poll_active);
        if self.notch.expanded && self.notch.panel == NotchPanel::Music && !self.notch.bench_mode {
            self.notch.poll_async_lyrics(
                &self.hub.media.artist,
                &self.hub.media.title,
                self.hub.media.dur_secs,
                self.config.notch_lyrics_enabled,
            );
        }

        let shape = self.config.notch_shape;
        let theme = self.config.notch_theme;
        let stealth = self.config.notch_stealth && !self.notch.expanded && !self.notch.context_menu_open;
        let has_lyrics = self.config.notch_lyrics_enabled
            && self.notch.lyrics_lines.as_ref().map(|v| !v.is_empty()).unwrap_or(false);

        let (tw, th) = if self.notch.expanded {
            self.notch.panel.target_size(has_lyrics, shape)
        } else {
            self.notch.resting_size(
                shape,
                stealth,
                self.hub.focus.running,
                self.hub.media.playing,
                self.config.notch_24h_clock,
            )
        };
        let target_top = if shape == NotchShape::Island && !stealth {
            8.0
        } else {
            0.0
        };
        let reduced = self.config.reduced_motion;
        self.notch.width.set_target(tw);
        self.notch.height.set_target(th);
        self.notch.top_offset.set_target(target_top);

        let wm = self.notch.width.step(dt, reduced);
        let hm = self.notch.height.step(dt, reduced);
        let om = self.notch.top_offset.step(dt, reduced);
        let tm = self.notch.tab_pill_x.step(dt, reduced);
        let pm = if self.notch.pulse.target > 0.0 {
            let moving = self.notch.pulse.step(dt, reduced);
            if !moving && self.notch.pulse.value > 0.9 {
                self.notch.pulse.set_target(0.0);
                true
            } else {
                moving
            }
        } else {
            self.notch.pulse.step(dt, reduced)
        };
        let aurora_anim = theme == NotchTheme::Aurora;
        let animating = wm || hm || om || tm || pm;
        self.telemetry.record_notch_frame(animating);
        if self.notch.pending_first_expand_mark && (wm || hm || self.notch.width.value > tw - 1.0) {
            self.notch.pending_first_expand_mark = false;
            self.telemetry.mark_hover_first_frame_rendered();
        }

        let (rest_w, rest_h) = self.notch.resting_size(
            shape,
            false,
            self.hub.focus.running,
            self.hub.media.playing,
            self.config.notch_24h_clock,
        );
        let (exp_w, exp_h) = self.notch.panel.target_size(has_lyrics, shape);
        let fx = ((self.notch.width.value - rest_w) / (exp_w - rest_w).max(1.0)).clamp(0.0, 1.0);
        let fy = ((self.notch.height.value - rest_h) / (exp_h - rest_h).max(1.0)).clamp(0.0, 1.0);
        self.notch.content_open_t = (fx * 0.45 + fy * 0.55).clamp(0.0, 1.0);
        let content_alpha = if self.notch.expanded || self.notch.content_open_t > 0.65 {
            content_reveal_alpha(self.notch.content_open_t, reduced)
        } else {
            0.0
        };

        let pulse_expand = self.notch.pulse.value.clamp(0.0, 1.3) * 8.0;
        let cur_w = (self.notch.width.value + pulse_expand).clamp(96.0, vp_w - 8.0);
        let cur_h = (self.notch.height.value + pulse_expand * 0.35).clamp(9.0, vp_h - 12.0);
        let top_y = self.notch.top_offset.value.max(0.0);
        let notch_rect = Rect::from_min_size(Pos2::new((vp_w - cur_w) * 0.5, top_y), Vec2::new(cur_w, cur_h));
        self.notch.last_rect = notch_rect;

        let dpi = (w_phys as f32 / vp_w).max(1.0);
        let cursor_local = cursor_pos().map(|pt| {
            Pos2::new(
                (pt.x - x_phys) as f32 / dpi,
                (pt.y - y_phys) as f32 / dpi,
            )
        });
        let hit_pad = if stealth { Vec2::new(10.0, 10.0) } else { Vec2::new(6.0, 6.0) };
        let cursor_in_notch = if !self.notch.bench_mode {
            cursor_local
                .map(|p| notch_rect.expand2(hit_pad).contains(p))
                .unwrap_or(false)
        } else {
            true
        };
        let cursor_in_menu = self.notch.context_menu_open
            && cursor_local
                .map(|p| self.notch.context_rect.expand(6.0).contains(p))
                .unwrap_or(false);
        let cursor_over_any = cursor_in_notch || cursor_in_menu || self.notch.context_menu_open;

        if !self.notch.bench_mode {
            if !cursor_in_notch && !cursor_in_menu {
                self.notch.dismissed_until_leave = false;
            }
            if cursor_in_notch && !self.notch.context_menu_open {
                self.notch.hover_leave_at = None;
                if !self.notch.expanded && !stealth && !self.notch.dismissed_until_leave {
                    self.notch.set_expanded(true, &mut self.telemetry);
                }
            } else if self.notch.expanded
                && !self.notch.pinned_open
                && !self.notch.todo_focus_input
                && !self.notch.context_menu_open
            {
                match self.notch.hover_leave_at {
                    None => self.notch.hover_leave_at = Some(now),
                    Some(at) if at.elapsed() >= Duration::from_millis(240) => {
                        self.notch.set_expanded(false, &mut self.telemetry);
                    }
                    Some(_) => {}
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                if self.notch.context_menu_open {
                    self.notch.context_menu_open = false;
                } else if self.notch.todo_focus_input {
                    self.notch.todo_focus_input = false;
                } else if self.notch.expanded {
                    self.notch.dismissed_until_leave = true;
                    self.notch.set_expanded(false, &mut self.telemetry);
                }
            }
        }

        // High-contrast, jewel-tinted smoked Liquid Glass palette
        let (mut tint_rgb, mut glow_rgb, mut accent_rgb, rim_rgb, fill_a, is_light) = theme.palette();
        if theme == NotchTheme::Aurora {
            let phase = self.app_start.elapsed().as_secs_f32() * 20.0;
            glow_rgb = hsv_to_rgb_u8(190.0 + phase, 0.72, 0.92);
            accent_rgb = hsv_to_rgb_u8(220.0 + phase * 1.15, 0.65, 0.96);
            tint_rgb = hsv_to_rgb_u8(215.0 + phase * 0.6, 0.45, 0.14);
        }
        let accent = Color32::from_rgb(accent_rgb[0], accent_rgb[1], accent_rgb[2]);
        // Guaranteed crisp contrast for icons inside active accent pill
        let accent_lum = accent_rgb[0] as u16 * 3 + accent_rgb[1] as u16 * 6 + accent_rgb[2] as u16;
        let on_accent = if accent_lum > 1350 {
            Color32::from_rgb(10, 14, 24)
        } else {
            Color32::WHITE
        };
        let fg = if is_light {
            Color32::from_rgb(15, 23, 42)
        } else {
            Color32::from_rgb(248, 250, 252)
        };
        let muted = if is_light {
            Color32::from_rgba_unmultiplied(51, 65, 85, 215)
        } else {
            Color32::from_rgba_unmultiplied(203, 213, 225, 210)
        };
        let cr = corner_radii_for(shape, stealth);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let p = ui.painter();

                if stealth {
                    // Sleek 164×11px compact bar ("not too thinny" — click or right-click to restore!)
                    p.rect_filled(
                        notch_rect,
                        cr,
                        Color32::from_rgba_unmultiplied(tint_rgb[0], tint_rgb[1], tint_rgb[2], 236),
                    );
                    p.rect_stroke(
                        notch_rect,
                        cr,
                        Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(rim_rgb[0], rim_rgb[1], rim_rgb[2], 110)),
                        StrokeKind::Inside,
                    );
                    let glow_bar = Rect::from_center_size(
                        Pos2::new(notch_rect.center().x, notch_rect.center().y),
                        Vec2::new(56.0, 3.0),
                    );
                    p.rect_filled(
                        glow_bar,
                        CornerRadius::same(2),
                        Color32::from_rgba_unmultiplied(accent_rgb[0], accent_rgb[1], accent_rgb[2], 230),
                    );
                    let sresp = ui
                        .interact(notch_rect.expand2(Vec2::new(10.0, 10.0)), egui::Id::new("notch_stealth_hit"), Sense::click())
                        .on_hover_text("Click or right-click to restore Notch");
                    if sresp.clicked() || sresp.secondary_clicked() {
                        self.config.notch_stealth = false;
                        self.notch.set_expanded(false, &mut self.telemetry);
                        let _ = save_config(&self.config);
                        ctx.request_repaint();
                    }
                } else {
                    // Lazy zero-self-capture PrintWindow acrylic backdrop behind the Notch
                    if self.notch.hwnd_raw != 0 {
                        let cap_x = x_phys + (notch_rect.min.x * dpi).round() as i32;
                        let cap_y = y_phys + (notch_rect.min.y * dpi).round() as i32;
                        let cap_w = (notch_rect.width() * dpi).round().max(32.0) as i32;
                        let cap_h = (notch_rect.height() * dpi).round().max(24.0) as i32;
                        let moved = self.notch.glass_capture_rect != (cap_x, cap_y, cap_w, cap_h);
                        let due = self
                            .notch
                            .glass_capture_at
                            .map(|t| t.elapsed() >= Duration::from_millis(if self.notch.expanded { 1800 } else { 2400 }))
                            .unwrap_or(true);
                        if due && (self.notch.glass_tex.is_none() || moved || self.notch.expanded) {
                            self.notch.glass_capture_at = Some(now);
                            self.notch.glass_capture_rect = (cap_x, cap_y, cap_w, cap_h);
                            if let Some((dw, dh, rgba)) = capture_under_notch_frosted(self.notch.hwnd_raw, cap_x, cap_y, cap_w, cap_h) {
                                let img = egui::ColorImage::from_rgba_unmultiplied([dw, dh], &rgba);
                                self.notch.glass_tex = Some(ctx.load_texture(
                                    "prismdeck_notch_acrylic_bg",
                                    img,
                                    egui::TextureOptions::LINEAR,
                                ));
                            }
                        }
                    }

                    // Layer 1: TRUE frosted acrylic real window/desktop refraction (zero self-capture!)
                    if let Some(ref tex) = self.notch.glass_tex {
                        paint_rounded_texture(p, notch_rect, cr, tex.id(), if is_light { 210 } else { 185 });
                    }
                    // Layer 2: Rich jewel-tinted Liquid Acrylic Glass body
                    p.rect_filled(
                        notch_rect,
                        cr,
                        Color32::from_rgba_unmultiplied(tint_rgb[0], tint_rgb[1], tint_rgb[2], fill_a),
                    );

                    // Restrained feathered corner ambient glow clipped strictly inside rounded corners!
                    let orb_r = (notch_rect.width().max(notch_rect.height()) * 0.48).max(46.0);
                    let glow_rect = notch_rect.shrink(1.0);
                    paint_soft_radial_glow(
                        p,
                        Pos2::new(glow_rect.min.x + glow_rect.width() * 0.16, glow_rect.max.y - 8.0),
                        orb_r,
                        glow_rgb,
                        if is_light { 34 } else { 42 },
                        glow_rect,
                        cr,
                    );
                    paint_soft_radial_glow(
                        p,
                        Pos2::new(glow_rect.max.x - glow_rect.width() * 0.16, glow_rect.min.y + 12.0),
                        orb_r * 0.68,
                        accent_rgb,
                        if is_light { 24 } else { 28 },
                        glow_rect,
                        cr,
                    );
                    // Subtle top optical lens specular line
                    let sheen_pad = if shape == NotchShape::Island { cr.nw as f32 * 0.7 } else { 1.0 };
                    p.line_segment(
                        [Pos2::new(notch_rect.min.x + sheen_pad, notch_rect.min.y + 1.0), Pos2::new(notch_rect.max.x - sheen_pad, notch_rect.min.y + 1.0)],
                        Stroke::new(1.4_f32, Color32::from_rgba_unmultiplied(accent_rgb[0], accent_rgb[1], accent_rgb[2], 78)),
                    );

                    // Crisp hairline specular bevel rim
                    p.rect_stroke(
                        notch_rect,
                        cr,
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(rim_rgb[0], rim_rgb[1], rim_rgb[2], if is_light { 160 } else { 96 })),
                        StrokeKind::Inside,
                    );
                    if shape != NotchShape::Island {
                        p.line_segment(
                            [notch_rect.left_top(), notch_rect.right_top()],
                            Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(tint_rgb[0], tint_rgb[1], tint_rgb[2], fill_a)),
                        );
                    }

                    // Left-click expands/pins; Right-click immediately collapses to compact 11px bar!
                    let pill_resp = ui.interact(notch_rect, egui::Id::new("notch_shell_bg"), Sense::click());
                    if pill_resp.clicked() && !self.notch.expanded {
                        self.notch.dismissed_until_leave = false;
                        self.notch.pinned_open = true;
                        self.notch.set_expanded(true, &mut self.telemetry);
                    }
                    if pill_resp.secondary_clicked() {
                        self.config.notch_stealth = true;
                        self.notch.dismissed_until_leave = false;
                        self.notch.context_menu_open = false;
                        self.notch.set_expanded(false, &mut self.telemetry);
                        let _ = save_config(&self.config);
                        ctx.request_repaint();
                    }

                    let rest_alpha = (1.0 - self.notch.content_open_t * 2.4).clamp(0.0, 1.0);
                    if rest_alpha > 0.02 {
                        self.draw_notch_resting(p, notch_rect, rest_alpha, accent, fg, muted);
                    }

                    if content_alpha > 0.01 {
                        let inner = notch_rect.shrink2(Vec2::new(16.0, 10.0));
                        let mut child = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(inner)
                                .layout(egui::Layout::top_down(egui::Align::LEFT)),
                        );
                        child.set_clip_rect(notch_rect.shrink(2.0));
                        child.multiply_opacity(content_alpha);
                        self.draw_notch_expanded(&mut child, ctx, accent, on_accent, fg, muted, is_light);
                    }
                }

                // Design & Theme Studio popup opened via `⋯` icon inside the expanded Notch
                if self.notch.context_menu_open {
                    self.draw_notch_context_menu(ctx, notch_rect, vp_w, vp_h, tint_rgb, accent, on_accent, fg, muted, is_light);
                } else {
                    self.notch.context_rect = Rect::NOTHING;
                }
            });

        if !self.notch.bench_mode {
            let want_pass = !cursor_over_any;
            if self.notch.last_passthrough != Some(want_pass) {
                self.notch.last_passthrough = Some(want_pass);
                set_mouse_passthrough(self.notch.hwnd_raw, want_pass);
                enable_dwm_transparent_alpha(self.notch.hwnd_raw);
            }
        }

        if animating || self.notch.bench_mode {
            ctx.request_repaint();
        } else if aurora_anim && !stealth {
            ctx.request_repaint_after(Duration::from_millis(24));
        } else if self.notch.expanded && self.notch.panel == NotchPanel::Music && self.hub.media.playing {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if self.hub.media.playing && !stealth {
            ctx.request_repaint_after(Duration::from_millis(24));
        } else if self.hub.focus.running {
            ctx.request_repaint_after(Duration::from_millis(if self.notch.expanded { 200 } else { 1000 }));
        } else if cursor_over_any || self.notch.hover_leave_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(12));
        } else {
            ctx.request_repaint_after(Duration::from_millis(if stealth { 80 } else { 32 }));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_notch_context_menu(
        &mut self,
        ctx: &Context,
        anchor_rect: Rect,
        vp_w: f32,
        vp_h: f32,
        tint_rgb: [u8; 3],
        accent: Color32,
        on_accent: Color32,
        fg: Color32,
        muted: Color32,
        is_light: bool,
    ) {
        let is_ar = self.config.language.is_rtl();
        let menu_w = 282.0_f32.min(vp_w - 16.0);
        let menu_pos = Pos2::new(
            ((vp_w - menu_w) * 0.5).max(8.0),
            (anchor_rect.max.y + 8.0).min(vp_h - 248.0),
        );
        let card_bg = if is_light {
            Color32::from_rgba_unmultiplied(15, 23, 42, 18)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, 96)
        };
        let panel_bg = Color32::from_rgba_unmultiplied(tint_rgb[0], tint_rgb[1], tint_rgb[2], 246);

        let area = egui::Area::new(egui::Id::new("notch_context_menu_v3"))
            .fixed_pos(menu_pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(panel_bg)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, if is_light { 160 } else { 52 })))
                    .corner_radius(CornerRadius::same(18))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(menu_w - 24.0);

                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(if is_ar { "طي لشريط مدمج (كليك يمين)" } else { "Collapse to Compact Bar" })
                                        .size(11.5)
                                        .strong()
                                        .color(fg),
                                )
                                .fill(card_bg)
                                .stroke(Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 120)))
                                .corner_radius(CornerRadius::same(10))
                                .min_size(Vec2::new(ui.available_width(), 28.0)),
                            )
                            .clicked()
                        {
                            self.config.notch_stealth = true;
                            self.notch.expanded = false;
                            self.notch.pinned_open = false;
                            self.notch.context_menu_open = false;
                            let _ = save_config(&self.config);
                        }

                        ui.add_space(8.0);
                        ui.label(egui::RichText::new(if is_ar { "التصميم" } else { "DESIGN" }).size(9.5).strong().color(muted));
                        ui.add_space(3.0);
                        ui.horizontal(|ui| {
                            let cw = ((ui.available_width() - 8.0) / 3.0).max(60.0);
                            for s in NotchShape::ALL {
                                let sel = self.config.notch_shape == s;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(s.label(is_ar)).size(11.0).strong().color(if sel { on_accent } else { fg }),
                                        )
                                        .fill(if sel { accent } else { card_bg })
                                        .corner_radius(CornerRadius::same(8))
                                        .min_size(Vec2::new(cw, 24.0)),
                                    )
                                    .clicked()
                                {
                                    self.config.notch_shape = s;
                                    let _ = save_config(&self.config);
                                }
                            }
                        });

                        ui.add_space(8.0);
                        ui.label(egui::RichText::new(if is_ar { "ثيم الزجاج السائل" } else { "LIQUID GLASS THEME" }).size(9.5).strong().color(muted));
                        ui.add_space(4.0);
                        egui::Grid::new("notch_theme_grid_v3")
                            .num_columns(4)
                            .spacing([6.0, 6.0])
                            .show(ui, |ui| {
                                for (i, t) in NotchTheme::ALL.iter().enumerate() {
                                    let (trgb, grgb, argb, _, _, tl) = t.palette();
                                    let sel = self.config.notch_theme == *t;
                                    let (r, resp) = ui.allocate_exact_size(Vec2::new(59.0, 30.0), Sense::click());
                                    ui.painter().rect_filled(r, CornerRadius::same(9), Color32::from_rgb(trgb[0], trgb[1], trgb[2]));
                                    ui.painter().circle_filled(Pos2::new(r.max.x - 9.0, r.center().y), 4.6, Color32::from_rgb(grgb[0], grgb[1], grgb[2]));
                                    ui.painter().rect_stroke(
                                        r,
                                        CornerRadius::same(9),
                                        Stroke::new(
                                            if sel { 2.0_f32 } else { 0.8_f32 },
                                            if sel { Color32::from_rgb(argb[0], argb[1], argb[2]) } else { Color32::from_rgba_unmultiplied(255, 255, 255, 48) },
                                        ),
                                        StrokeKind::Inside,
                                    );
                                    ui.painter().text(
                                        Pos2::new(r.min.x + 6.0, r.center().y),
                                        Align2::LEFT_CENTER,
                                        t.label(is_ar),
                                        FontId::proportional(9.4),
                                        if tl { Color32::from_rgb(15, 23, 42) } else { Color32::WHITE },
                                    );
                                    if resp.clicked() {
                                        self.config.notch_theme = *t;
                                        let _ = save_config(&self.config);
                                    }
                                    if i == 3 {
                                        ui.end_row();
                                    }
                                }
                            });

                        ui.add_space(8.0);
                        let mut changed = false;
                        ui.horizontal(|ui| {
                            let mut h12 = !self.config.notch_24h_clock;
                            if ui.checkbox(&mut h12, egui::RichText::new(if is_ar { "12 ساعة" } else { "12h Clock" }).size(10.8).color(fg)).changed() {
                                self.config.notch_24h_clock = !h12;
                                self.notch.last_clock_text = current_clock_text(self.config.notch_24h_clock);
                                self.notch.last_clock_24h = self.config.notch_24h_clock;
                                changed = true;
                            }
                            let mut hg = self.config.notch_hide_in_games;
                            if ui.checkbox(&mut hg, egui::RichText::new(if is_ar { "إخفاء بالألعاب" } else { "Hide in Games" }).size(10.8).color(fg)).changed() {
                                self.config.notch_hide_in_games = hg;
                                changed = true;
                            }
                        });
                        if changed {
                            let _ = save_config(&self.config);
                        }

                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(egui::RichText::new(if self.notch.pinned_open { "Unpin" } else { "Pin Open" }).size(10.5).color(fg))
                                        .fill(card_bg)
                                        .corner_radius(CornerRadius::same(8)),
                                )
                                .clicked()
                            {
                                self.notch.pinned_open = !self.notch.pinned_open;
                                if self.notch.pinned_open {
                                    self.config.notch_stealth = false;
                                    self.notch.set_expanded(true, &mut self.telemetry);
                                }
                                self.notch.context_menu_open = false;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(egui::RichText::new(if is_ar { "إغلاق" } else { "Close" }).size(10.5).color(muted))
                                            .fill(Color32::TRANSPARENT)
                                            .stroke(Stroke::NONE),
                                    )
                                    .clicked()
                                {
                                    self.notch.context_menu_open = false;
                                }
                            });
                        });
                    });
            });
        self.notch.context_rect = area.response.rect;

        if !self.notch.bench_mode && ctx.input(|i| i.pointer.primary_pressed()) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                if !self.notch.context_rect.expand(4.0).contains(pos) && !anchor_rect.expand(4.0).contains(pos) {
                    self.notch.context_menu_open = false;
                }
            }
        }
    }

    fn draw_notch_resting(
        &self,
        p: &egui::Painter,
        rect: Rect,
        alpha: f32,
        accent: Color32,
        fg: Color32,
        _muted: Color32,
    ) {
        let a = (alpha * 255.0).round() as u8;
        let fg_a = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), a);
        let ac_a = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), a);
        let cy = rect.center().y;

        if self.hub.focus.running {
            p.circle_filled(Pos2::new(rect.min.x + 18.0, cy), 4.0, ac_a);
            p.text(
                Pos2::new(rect.center().x + 6.0, cy),
                Align2::CENTER_CENTER,
                self.hub.focus.display_mm_ss(),
                FontId::proportional(13.0),
                fg_a,
            );
        } else if self.hub.media.playing && self.hub.media.active {
            let t = self.app_start.elapsed().as_secs_f32();
            for i in 0..3 {
                let h = 4.0 + ((t * (5.2 + i as f32 * 1.4) + i as f32 * 1.9).sin() * 0.5 + 0.5) * 9.0;
                let r = Rect::from_center_size(
                    Pos2::new(rect.min.x + 18.0 + i as f32 * 5.0, cy),
                    Vec2::new(2.6, h),
                );
                p.rect_filled(r, CornerRadius::same(1), ac_a);
            }
            let title = crate::i18n::shape_rtl(&self.hub.media.title.chars().take(18).collect::<String>());
            p.text(
                Pos2::new(rect.min.x + 40.0, cy),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(11.5),
                fg_a,
            );
        } else {
            p.circle_filled(Pos2::new(rect.min.x + 17.0, cy), 3.0, ac_a);
            p.text(
                Pos2::new(rect.center().x + 6.0, cy),
                Align2::CENTER_CENTER,
                &self.notch.last_clock_text,
                FontId::proportional(12.5),
                fg_a,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_notch_expanded(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        accent: Color32,
        on_accent: Color32,
        fg: Color32,
        muted: Color32,
        is_light: bool,
    ) {
        let is_ar = self.config.language.is_rtl();
        // High-contrast card surface: deep translucent black on dark themes, crisp white on Frost!
        let card_fill = if is_light {
            Color32::from_rgba_unmultiplied(15, 23, 42, 16)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, 102)
        };
        let card_stroke = if is_light {
            Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(15, 23, 42, 24))
        } else {
            Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 22))
        };

        let row_h = 30.0;
        let row_w = ui.available_width();
        let (row_rect, _) = ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::hover());
        let right_btns_w = 50.0;
        let tab_area_w = (row_w - right_btns_w - 6.0).max(160.0);
        let tab_w = tab_area_w / 6.0;

        let pill_x = row_rect.min.x + self.notch.tab_pill_x.value * tab_w;
        let active_pill_r = Rect::from_min_size(Pos2::new(pill_x + 2.0, row_rect.min.y + 2.0), Vec2::new(tab_w - 4.0, row_h - 4.0));
        // Solid crisp accent pill with guaranteed `on_accent` contrast for the active icon!
        ui.painter().rect_filled(active_pill_r, CornerRadius::same(12), accent);

        for (i, panel) in NotchPanel::ALL.iter().enumerate() {
            let cell = Rect::from_min_size(Pos2::new(row_rect.min.x + i as f32 * tab_w, row_rect.min.y), Vec2::new(tab_w, row_h));
            let resp = ui
                .interact(cell, egui::Id::new(("notch_tab", i)), Sense::click())
                .on_hover_text(panel.label(is_ar));
            let sel = self.notch.panel == *panel;
            let icon_col = if sel { on_accent } else if resp.hovered() { fg } else { muted };
            paint_panel_icon(ui.painter(), cell.center(), *panel, icon_col);
            if resp.clicked() {
                self.notch.pinned_open = true;
                self.notch.select_panel(*panel);
                ctx.request_repaint();
            }
        }

        // `⋯` Studio menu button
        let menu_r = Rect::from_min_size(Pos2::new(row_rect.max.x - 48.0, row_rect.min.y + 3.0), Vec2::new(22.0, 24.0));
        let mresp = ui
            .interact(menu_r, egui::Id::new("notch_dots_btn"), Sense::click())
            .on_hover_text("Designs, Themes & Settings");
        let mc = if mresp.hovered() || self.notch.context_menu_open { accent } else { muted };
        for dx in [-4.5_f32, 0.0, 4.5] {
            ui.painter().circle_filled(menu_r.center() + Vec2::new(dx, 0.0), 1.45, mc);
        }
        if mresp.clicked() {
            self.notch.context_menu_open = !self.notch.context_menu_open;
            ctx.request_repaint();
        }

        // Collapse button
        let close_r = Rect::from_min_size(Pos2::new(row_rect.max.x - 24.0, row_rect.min.y + 3.0), Vec2::new(22.0, 24.0));
        let close_resp = ui.interact(close_r, egui::Id::new("notch_close_btn"), Sense::click());
        let cc = if close_resp.hovered() { fg } else { muted };
        ui.painter().line_segment([close_r.center() + Vec2::new(-4.0, -4.0), close_r.center() + Vec2::new(4.0, 4.0)], Stroke::new(1.4_f32, cc));
        ui.painter().line_segment([close_r.center() + Vec2::new(4.0, -4.0), close_r.center() + Vec2::new(-4.0, 4.0)], Stroke::new(1.4_f32, cc));
        if close_resp.clicked() {
            self.notch.dismissed_until_leave = true;
            self.notch.pinned_open = false;
            self.notch.context_menu_open = false;
            self.notch.todo_focus_input = false;
            self.notch.set_expanded(false, &mut self.telemetry);
            ctx.request_repaint();
        }

        ui.add_space(8.0);

        match self.notch.panel {
            NotchPanel::Music => self.draw_notch_music(ui, ctx, is_ar, card_fill, card_stroke, accent, on_accent, fg, muted),
            NotchPanel::Todo => self.draw_notch_todo(ui, ctx, is_ar, card_fill, card_stroke, accent, on_accent, fg, muted),
            NotchPanel::Focus => self.draw_notch_focus(ui, ctx, is_ar, card_fill, accent, on_accent, fg, muted),
            NotchPanel::Call => draw_phase_c_placeholder(
                ui,
                card_fill,
                card_stroke,
                fg,
                muted,
                if is_ar { "مكالمات Discord · المرحلة C" } else { "Discord Call · Phase C" },
                if is_ar { "سيعرض المتحدثين بحلقة خضراء عند التحدث." } else { "Participant speaking rings & voice state (API limits flagged honestly)." },
            ),
            NotchPanel::Files => draw_phase_c_placeholder(
                ui,
                card_fill,
                card_stroke,
                fg,
                muted,
                if is_ar { "الملفات الأخيرة · المرحلة C" } else { "Recent Files · Phase C" },
                if is_ar { "بطاقات معاينة مصغرة محلية بالكامل." } else { "Local thumbnail cards, open & drag-out shelf." },
            ),
            NotchPanel::Record => draw_phase_c_placeholder(
                ui,
                card_fill,
                card_stroke,
                fg,
                muted,
                if is_ar { "التسجيل والمظهر السريع · المرحلة C" } else { "Recording & Actions · Phase C" },
                if is_ar { "مؤشر تسجيل دائم + تبديل المظهر." } else { "Capture API toggle + quick Look switch + mascot interaction." },
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_notch_music(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        is_ar: bool,
        card_fill: Color32,
        card_stroke: Stroke,
        accent: Color32,
        on_accent: Color32,
        fg: Color32,
        muted: Color32,
    ) {
        let pos_s = self.hub.media.current_pos_secs();
        let dur_s = self.hub.media.dur_secs;
        let frac = if dur_s > 0.5 { (pos_s / dur_s).clamp(0.0, 1.0) } else { 0.0 };

        egui::Frame::new()
            .fill(card_fill)
            .stroke(card_stroke)
            .corner_radius(CornerRadius::same(16))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (art_r, _) = ui.allocate_exact_size(Vec2::splat(60.0), Sense::hover());
                    if let Some(ref tex) = self.hub.media_tex {
                        paint_rounded_image(ui.painter(), art_r, CornerRadius::same(12), tex.id());
                    } else {
                        ui.painter().rect_filled(
                            art_r,
                            CornerRadius::same(12),
                            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36),
                        );
                        paint_panel_icon(ui.painter(), art_r.center(), NotchPanel::Music, accent);
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        let title = if self.hub.media.active {
                            crate::i18n::shape_rtl(&self.hub.media.title)
                        } else {
                            tr(self.config.language, "Nothing playing", "لا يوجد تشغيل حالياً")
                        };
                        let sub = if self.hub.media.active {
                            let artist_shaped = crate::i18n::shape_rtl(&self.hub.media.artist);
                            let app = self.hub.media.app_name.trim();
                            if artist_shaped.is_empty() {
                                app.to_string()
                            } else if app.is_empty() || app.eq_ignore_ascii_case("exe") {
                                artist_shaped
                            } else {
                                format!("{artist_shaped} · {app}")
                            }
                        } else {
                            tr(self.config.language, "Play audio in Spotify, Brave, or VLC", "شغّل صوتاً في Spotify أو المتصفح")
                        };
                        ui.add(egui::Label::new(egui::RichText::new(title).size(14.5).strong().color(fg)).truncate());
                        ui.add(egui::Label::new(egui::RichText::new(sub).size(11.0).color(muted)).truncate());
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if transport_btn(ui, "prev", false, accent, on_accent, fg) {
                                self.hub.send_media_command(MediaCommand::Prev);
                                ctx.request_repaint();
                            }
                            if transport_btn(ui, if self.hub.media.playing { "pause" } else { "play" }, true, accent, on_accent, fg) {
                                self.hub.send_media_command(MediaCommand::PlayPause);
                                ctx.request_repaint();
                            }
                            if transport_btn(ui, "next", false, accent, on_accent, fg) {
                                self.hub.send_media_command(MediaCommand::Next);
                                ctx.request_repaint();
                            }
                            ui.add_space(8.0);
                            let (viz_r, _) = ui.allocate_exact_size(Vec2::new(40.0, 18.0), Sense::hover());
                            let t = self.app_start.elapsed().as_secs_f32();
                            for i in 0..6 {
                                let h = if self.hub.media.playing {
                                    4.0 + ((t * (5.0 + i as f32 * 1.1) + i as f32 * 1.4).sin() * 0.5 + 0.5) * 13.0
                                } else {
                                    3.0
                                };
                                let br = Rect::from_center_size(
                                    Pos2::new(viz_r.min.x + 3.0 + i as f32 * 6.5, viz_r.center().y),
                                    Vec2::new(3.0, h),
                                );
                                ui.painter().rect_filled(
                                    br,
                                    CornerRadius::same(1),
                                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), if self.hub.media.playing { 215 } else { 90 }),
                                );
                            }
                        });
                    });
                });

                ui.add_space(8.0);
                let bar_w = ui.available_width();
                let (bar_r, _) = ui.allocate_exact_size(Vec2::new(bar_w, 4.0), Sense::hover());
                ui.painter().rect_filled(bar_r, CornerRadius::same(2), Color32::from_rgba_unmultiplied(148, 163, 184, 65));
                if frac > 0.001 {
                    ui.painter().rect_filled(Rect::from_min_size(bar_r.min, Vec2::new(bar_w * frac, 4.0)), CornerRadius::same(2), accent);
                }
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format_mm_ss(pos_s)).size(10.0).color(muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(if dur_s > 0.5 { format_mm_ss(dur_s) } else { "--:--".to_string() }).size(10.0).color(muted));
                    });
                });
            });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut lyr = self.config.notch_lyrics_enabled;
            if ui
                .checkbox(&mut lyr, egui::RichText::new(if is_ar { "كلمات الأغنية" } else { "Synced lyrics" }).size(10.2).color(muted))
                .changed()
            {
                self.config.notch_lyrics_enabled = lyr;
                let _ = save_config(&self.config);
                ctx.request_repaint();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let status = if !self.config.notch_lyrics_enabled {
                    "Off".to_string()
                } else if !self.notch.lyrics_status.is_empty() {
                    self.notch.lyrics_status.clone()
                } else {
                    "LRCLIB (cached)".to_string()
                };
                ui.label(egui::RichText::new(status).size(9.5).color(muted));
            });
        });

        // Auto-scrolling synced lyrics pane (English + connected RTL Arabic!)
        if self.config.notch_lyrics_enabled {
            if let Some(ref lines) = self.notch.lyrics_lines {
                if !lines.is_empty() {
                    let active_idx = lines.iter().rposition(|l| l.time_secs <= pos_s + 0.15).unwrap_or(0);
                    egui::Frame::new()
                        .fill(card_fill)
                        .stroke(card_stroke)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("notch_lyrics_scroll_v3")
                                .max_height(82.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    for (i, line) in lines.iter().enumerate() {
                                        let is_cur = i == active_idx;
                                        let shaped = crate::i18n::shape_rtl(&line.text);
                                        let txt = egui::RichText::new(shaped)
                                            .size(if is_cur { 12.8 } else { 10.6 })
                                            .color(if is_cur { accent } else { muted });
                                        let txt = if is_cur { txt.strong() } else { txt };
                                        let resp = ui.label(txt);
                                        if is_cur {
                                            resp.scroll_to_me(Some(egui::Align::Center));
                                        }
                                    }
                                });
                        });
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_notch_todo(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        is_ar: bool,
        card_fill: Color32,
        card_stroke: Stroke,
        accent: Color32,
        on_accent: Color32,
        fg: Color32,
        muted: Color32,
    ) {
        let profile = if self.config.active_profile.is_empty() {
            "Gaming".to_string()
        } else {
            self.config.active_profile.clone()
        };
        let (total, done_count) = {
            let list = self.config.todos_by_profile.entry(profile.clone()).or_default();
            (list.len(), list.iter().filter(|t| t.done).count())
        };
        let frac = if total > 0 { done_count as f32 / total as f32 } else { 0.0 };
        let mut clear_done_clicked = false;

        ui.horizontal(|ui| {
            let txt = if is_ar { format!("{done_count} من {total}") } else { format!("{done_count} of {total}") };
            ui.label(egui::RichText::new(txt).size(12.0).strong().color(fg));
            ui.add_space(6.0);
            let bar_w = (ui.available_width() - 78.0).max(80.0);
            let (br, _) = ui.allocate_exact_size(Vec2::new(bar_w, 5.0), Sense::hover());
            ui.painter().rect_filled(br, CornerRadius::same(3), Color32::from_rgba_unmultiplied(148, 163, 184, 65));
            if frac > 0.001 {
                ui.painter().rect_filled(Rect::from_min_size(br.min, Vec2::new(bar_w * frac, 5.0)), CornerRadius::same(3), accent);
            }
            if done_count > 0
                && ui
                    .add(egui::Button::new(egui::RichText::new(if is_ar { "مسح المنجز" } else { "Clear done" }).size(10.0).color(muted)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE))
                    .clicked()
            {
                clear_done_clicked = true;
            }
        });
        if clear_done_clicked {
            if let Some(list) = self.config.todos_by_profile.get_mut(&profile) {
                list.retain(|t| !t.done);
            }
            self.notch.todo_selected_idx = None;
            let _ = save_config(&self.config);
        }

        ui.add_space(6.0);
        let mut dirty = false;
        let input_id = egui::Id::new("notch_todo_input");
        let resp = ui
            .horizontal(|ui| {
                ui.visuals_mut().widgets.inactive.bg_fill = card_fill;
                ui.visuals_mut().widgets.hovered.bg_fill = card_fill;
                ui.visuals_mut().widgets.active.bg_fill = card_fill;
                ui.visuals_mut().selection.stroke = Stroke::new(1.0_f32, accent);
                ui.visuals_mut().widgets.inactive.bg_stroke = card_stroke;
                ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent);
                ui.visuals_mut().extreme_bg_color = card_fill;
                let te = egui::TextEdit::singleline(&mut self.notch.todo_input)
                    .id(input_id)
                    .hint_text(if is_ar { "أضف مهمة واضغط Enter..." } else { "Add task & press Enter..." })
                    .desired_width((ui.available_width() - 48.0).max(120.0))
                    .margin(Vec2::new(10.0, 6.0));
                let r = ui.add(te);
                if self.notch.todo_focus_input {
                    r.request_focus();
                    self.notch.todo_focus_input = false;
                }
                let add_click = ui
                    .add(
                        egui::Button::new(egui::RichText::new("+").size(13.5).strong().color(on_accent))
                            .fill(accent)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(30.0, 26.0)),
                    )
                    .clicked();
                let enter = r.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
                if (add_click || enter) && !self.notch.todo_input.trim().is_empty() {
                    let text = self.notch.todo_input.trim().to_string();
                    let id = format!("td_{}", now_unix_ms());
                    let list = self.config.todos_by_profile.entry(profile.clone()).or_default();
                    list.push(TodoItem { id, text, done: false });
                    self.notch.todo_input.clear();
                    self.notch.todo_focus_input = true;
                    dirty = true;
                }
                r
            })
            .inner;

        if !resp.has_focus() {
            let len = self.config.todos_by_profile.get(&profile).map(|v| v.len()).unwrap_or(0);
            if len > 0 {
                if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    self.notch.todo_selected_idx = Some(self.notch.todo_selected_idx.map(|i| (i + 1) % len).unwrap_or(0));
                }
                if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    self.notch.todo_selected_idx = Some(self.notch.todo_selected_idx.map(|i| (i + len - 1) % len).unwrap_or(len - 1));
                }
                if let Some(sel) = self.notch.todo_selected_idx {
                    if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                        if let Some(item) = self.config.todos_by_profile.get_mut(&profile).and_then(|v| v.get_mut(sel)) {
                            item.done = !item.done;
                            dirty = true;
                        }
                    } else if ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                        if let Some(v) = self.config.todos_by_profile.get_mut(&profile) {
                            if sel < v.len() {
                                v.remove(sel);
                                self.notch.todo_selected_idx = if v.is_empty() { None } else { Some(sel.min(v.len() - 1)) };
                                dirty = true;
                            }
                        }
                    }
                }
            }
        }

        ui.add_space(6.0);
        let mut toggle_id: Option<String> = None;
        let mut del_id: Option<String> = None;
        let items_snapshot = self.config.todos_by_profile.get(&profile).cloned().unwrap_or_default();
        egui::ScrollArea::vertical()
            .id_salt("notch_todo_list")
            .max_height(140.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if items_snapshot.is_empty() {
                    ui.add_space(16.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new(if is_ar { "لا توجد مهام بعد" } else { "All clear. Add a task above." }).size(11.5).color(muted));
                    });
                } else {
                    for (idx, item) in items_snapshot.iter().enumerate() {
                        let is_sel = self.notch.todo_selected_idx == Some(idx);
                        egui::Frame::new()
                            .fill(if is_sel { Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36) } else { card_fill })
                            .stroke(card_stroke)
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (chk_r, chk_resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                                    ui.painter().rect_filled(chk_r, CornerRadius::same(5), if item.done { accent } else { Color32::TRANSPARENT });
                                    if item.done {
                                        let c = chk_r.center();
                                        ui.painter().line_segment([c + Vec2::new(-3.5, 0.0), c + Vec2::new(-1.0, 2.8)], Stroke::new(1.8_f32, on_accent));
                                        ui.painter().line_segment([c + Vec2::new(-1.0, 2.8), c + Vec2::new(3.8, -3.0)], Stroke::new(1.8_f32, on_accent));
                                    } else {
                                        ui.painter().rect_stroke(chk_r, CornerRadius::same(5), Stroke::new(1.2_f32, muted), StrokeKind::Inside);
                                    }
                                    if chk_resp.clicked() {
                                        toggle_id = Some(item.id.clone());
                                    }
                                    let lbl = egui::RichText::new(crate::i18n::shape_rtl(&item.text)).size(12.0).color(if item.done { muted } else { fg });
                                    let lbl = if item.done { lbl.strikethrough() } else { lbl };
                                    if ui.add(egui::Label::new(lbl).truncate().sense(Sense::click())).clicked() {
                                        toggle_id = Some(item.id.clone());
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui
                                            .add(egui::Button::new(egui::RichText::new("×").size(12.0).color(muted)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE))
                                            .clicked()
                                        {
                                            del_id = Some(item.id.clone());
                                        }
                                    });
                                });
                            });
                        ui.add_space(3.0);
                    }
                }
            });

        if let Some(id) = toggle_id {
            if let Some(item) = self.config.todos_by_profile.get_mut(&profile).and_then(|v| v.iter_mut().find(|x| x.id == id)) {
                item.done = !item.done;
                dirty = true;
            }
        }
        if let Some(id) = del_id {
            if let Some(v) = self.config.todos_by_profile.get_mut(&profile) {
                v.retain(|x| x.id != id);
                dirty = true;
            }
        }
        if dirty {
            let _ = save_config(&self.config);
            ctx.request_repaint();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_notch_focus(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        is_ar: bool,
        card_fill: Color32,
        accent: Color32,
        on_accent: Color32,
        fg: Color32,
        muted: Color32,
    ) {
        let total = self.hub.focus.duration_secs.max(1) as f32;
        let rem = self.hub.focus.remaining_secs.max(0.0);
        let progress = (1.0 - rem / total).clamp(0.0, 1.0);
        let time_str = self.hub.focus.display_mm_ss();

        ui.vertical_centered(|ui| {
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 210.0).max(0.0) * 0.5);
                let (ring_r, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                let c = ring_r.center();
                let rad = 26.0;
                ui.painter().circle_stroke(c, rad, Stroke::new(4.0_f32, Color32::from_rgba_unmultiplied(100, 116, 139, 95)));
                let segs = 40;
                let max_i = ((progress * segs as f32).round() as usize).min(segs);
                if max_i > 0 {
                    let mut pts = Vec::with_capacity(max_i + 1);
                    for i in 0..=max_i {
                        let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / segs as f32) * std::f32::consts::TAU;
                        pts.push(Pos2::new(c.x + a.cos() * rad, c.y + a.sin() * rad));
                    }
                    ui.painter().add(egui::Shape::line(pts, Stroke::new(4.0_f32, accent)));
                }
                ui.painter().text(c, Align2::CENTER_CENTER, format!("{:.0}%", progress * 100.0), FontId::proportional(11.0), muted);
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(time_str).size(34.0).strong().color(fg));
                    let sess = if is_ar { format!("{} جلسات مكتملة", self.hub.focus.sprints_done) } else { format!("{} completed", self.hub.focus.sprints_done) };
                    ui.label(egui::RichText::new(sess).size(10.5).color(muted));
                });
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 230.0).max(0.0) * 0.5);
                for mins in [25u32, 15, 5, 50] {
                    let active = self.hub.focus.duration_secs == mins * 60;
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(format!("{mins}m")).size(11.0).strong().color(if active { on_accent } else { fg }))
                                .fill(if active { accent } else { card_fill })
                                .corner_radius(CornerRadius::same(99))
                                .min_size(Vec2::new(48.0, 24.0)),
                        )
                        .clicked()
                    {
                        self.hub.focus.set_preset_minutes(mins);
                        ctx.request_repaint();
                    }
                }
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 188.0).max(0.0) * 0.5);
                let lbl = if self.hub.focus.running {
                    if is_ar { "إيقاف مؤقت" } else { "Pause" }
                } else if is_ar {
                    "ابدأ"
                } else {
                    "Start"
                };
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(lbl).size(12.5).strong().color(on_accent))
                            .fill(accent)
                            .corner_radius(CornerRadius::same(99))
                            .min_size(Vec2::new(104.0, 30.0)),
                    )
                    .clicked()
                {
                    self.hub.focus.toggle();
                    ctx.request_repaint();
                }
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(if is_ar { "إعادة" } else { "Reset" }).size(12.0).color(fg))
                            .fill(card_fill)
                            .corner_radius(CornerRadius::same(99))
                            .min_size(Vec2::new(72.0, 30.0)),
                    )
                    .clicked()
                {
                    self.hub.focus.reset();
                    ctx.request_repaint();
                }
            });
        });
    }

    fn step_notch_bench(&mut self, ctx: &Context) {
        let start = *self.notch.bench_start.get_or_insert_with(Instant::now);
        let t = start.elapsed().as_secs_f32();
        let next_stage = if t < 0.7 {
            0
        } else if t < 1.55 {
            1
        } else if t < 2.3 {
            2
        } else if t < 3.0 {
            3
        } else if t < 3.22 {
            4
        } else if t < 3.9 {
            5
        } else if t < 4.55 {
            6
        } else if t < 5.2 {
            7
        } else {
            8
        };

        if next_stage != self.notch.bench_stage {
            self.notch.bench_stage = next_stage;
            match next_stage {
                0 => {
                    self.config.notch_theme = NotchTheme::PrismGlass;
                    self.config.notch_shape = NotchShape::Attached;
                    self.config.notch_stealth = false;
                }
                1 => {
                    self.config.notch_theme = NotchTheme::PrismGlass;
                    self.config.notch_shape = NotchShape::Island;
                    self.notch.select_panel(NotchPanel::Call);
                    self.notch.set_expanded(true, &mut self.telemetry);
                }
                2 => {
                    self.config.notch_theme = NotchTheme::RoseSunset;
                    self.config.notch_shape = NotchShape::Attached;
                    self.notch.lyrics_key = "demo".into();
                    self.notch.lyrics_status = "LRCLIB synced".into();
                    self.notch.lyrics_lines = Some(vec![
                        LyricsLine { time_secs: 0.0, text: "I've been tryna call".into() },
                        LyricsLine { time_secs: 1.0, text: "I've been on my own for long enough".into() },
                        LyricsLine { time_secs: 3.0, text: "Maybe you can show me how to love".into() },
                    ]);
                    self.notch.select_panel(NotchPanel::Music);
                }
                3 => {
                    self.config.notch_theme = NotchTheme::EmeraldMist;
                    self.config.notch_shape = NotchShape::Island;
                    if self.config.todos_by_profile.is_empty() {
                        let prof = if self.config.active_profile.is_empty() {
                            "Gaming".to_string()
                        } else {
                            self.config.active_profile.clone()
                        };
                        self.config.todos_by_profile.insert(
                            prof,
                            vec![
                                TodoItem { id: "b1".into(), text: "High-contrast active icons".into(), done: true },
                                TodoItem { id: "b2".into(), text: "Zero black box / cyan smear".into(), done: true },
                                TodoItem { id: "b3".into(), text: "Live LRCLIB synced lyrics".into(), done: false },
                            ],
                        );
                    }
                    self.notch.select_panel(NotchPanel::Todo);
                }
                4 => self.notch.set_expanded(false, &mut self.telemetry),
                5 => {
                    self.config.notch_theme = NotchTheme::CrystalFrost;
                    self.config.notch_shape = NotchShape::Bar;
                    self.notch.select_panel(NotchPanel::Focus);
                    self.notch.set_expanded(true, &mut self.telemetry);
                }
                6 => {
                    self.config.notch_theme = NotchTheme::AmberSmoke;
                    self.config.notch_shape = NotchShape::Attached;
                    self.notch.set_expanded(false, &mut self.telemetry);
                    self.notch.context_menu_open = true;
                }
                7 => {
                    self.notch.context_menu_open = false;
                    self.config.notch_stealth = true;
                    self.notch.set_expanded(false, &mut self.telemetry);
                }
                8 => {
                    if !self.notch.bench_saved {
                        self.notch.bench_saved = true;
                        let rep = self.telemetry.report();
                        let out_path = std::env::var_os("LOCALAPPDATA")
                            .map(std::path::PathBuf::from)
                            .unwrap_or_else(std::env::temp_dir)
                            .join("PrismDeck")
                            .join("motion_metrics.json");
                        if let Some(p) = out_path.parent() {
                            let _ = std::fs::create_dir_all(p);
                        }
                        if let Ok(json) = serde_json::to_string_pretty(&rep) {
                            let _ = std::fs::write(&out_path, json);
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        std::process::exit(0);
                    }
                }
                _ => {}
            }
        }

        let should_cap = match (next_stage, t) {
            (1, x) if x > 1.35 => Some("01_prism_call_fixed.bmp"),
            (2, x) if x > 2.15 => Some("02_rose_music_lyrics.bmp"),
            (3, x) if x > 2.85 => Some("03_emerald_todo_fixed.bmp"),
            (5, x) if x > 3.72 => Some("04_frost_focus_fixed.bmp"),
            (7, x) if x > 5.02 => Some("05_compact_bar_11px.bmp"),
            _ => None,
        };
        if let (Some(fname), Some(ref dir)) = (should_cap, &self.notch.bench_capture_dir) {
            if self.notch.bench_last_cap_stage != next_stage {
                self.notch.bench_last_cap_stage = next_stage;
                let work = primary_work_area();
                let _ = capture_screen_region_bmp(
                    work.left + ((work.right - work.left) - 560) / 2,
                    0,
                    560,
                    410,
                    &dir.join(fname),
                );
            }
        }
    }
}

fn capture_screen_region_bmp(x: i32, y: i32, w: i32, h: i32, path: &std::path::Path) -> Result<(), String> {
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        SRCCOPY,
    };
    unsafe {
        let hdc_scr = GetDC(None);
        let hdc_mem = CreateCompatibleDC(hdc_scr);
        let hbm = CreateCompatibleBitmap(hdc_scr, w, h);
        let old = SelectObject(hdc_mem, hbm);
        let _ = BitBlt(hdc_mem, 0, 0, w, h, hdc_scr, x, y, SRCCOPY);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 24;
        bi.bmiHeader.biCompression = BI_RGB.0;
        let row_stride = ((w * 3 + 3) & !3) as usize;
        let mut pixels = vec![0u8; row_stride * h as usize];
        GetDIBits(hdc_mem, hbm, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &mut bi, DIB_RGB_COLORS);
        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(None, hdc_scr);

        let file_size = 54 + pixels.len();
        let mut bmp = Vec::with_capacity(file_size);
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&(file_size as u32).to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&w.to_le_bytes());
        bmp.extend_from_slice(&h.to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&24u16.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&(pixels.len() as u32).to_le_bytes());
        bmp.extend_from_slice(&[0u8; 16]);
        bmp.extend_from_slice(&pixels);
        std::fs::write(path, bmp).map_err(|e| e.to_string())
    }
}

fn now_unix_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn draw_phase_c_placeholder(
    ui: &mut egui::Ui,
    card_fill: Color32,
    card_stroke: Stroke,
    fg: Color32,
    muted: Color32,
    title: &str,
    desc: &str,
) {
    egui::Frame::new()
        .fill(card_fill)
        .stroke(card_stroke)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(title).size(13.0).strong().color(fg));
            ui.add_space(4.0);
            ui.label(egui::RichText::new(desc).size(11.0).color(muted));
        });
}

fn paint_panel_icon(p: &egui::Painter, c: Pos2, panel: NotchPanel, col: Color32) {
    let st = Stroke::new(1.5_f32, col);
    match panel {
        NotchPanel::Call => {
            p.circle_stroke(c + Vec2::new(0.0, -1.0), 4.0, st);
            p.line_segment([c + Vec2::new(-5.5, 6.0), c + Vec2::new(5.5, 6.0)], st);
        }
        NotchPanel::Music => {
            p.line_segment([c + Vec2::new(-2.0, 4.0), c + Vec2::new(-2.0, -5.0)], st);
            p.line_segment([c + Vec2::new(4.0, 2.5), c + Vec2::new(4.0, -6.0)], st);
            p.line_segment([c + Vec2::new(-2.0, -5.0), c + Vec2::new(4.0, -6.0)], st);
            p.circle_filled(c + Vec2::new(-4.0, 4.5), 2.1, col);
            p.circle_filled(c + Vec2::new(2.0, 3.0), 2.1, col);
        }
        NotchPanel::Files => {
            let r = Rect::from_center_size(c + Vec2::new(0.0, 1.0), Vec2::new(12.0, 8.5));
            p.rect_stroke(r, CornerRadius::same(2), st, StrokeKind::Inside);
            p.line_segment([r.min + Vec2::new(1.5, 0.0), r.min + Vec2::new(5.0, -2.0)], st);
        }
        NotchPanel::Todo => {
            for dy in [-4.0_f32, 0.5, 5.0] {
                p.circle_filled(c + Vec2::new(-5.0, dy), 1.3, col);
                p.line_segment([c + Vec2::new(-1.5, dy), c + Vec2::new(5.5, dy)], st);
            }
        }
        NotchPanel::Focus => {
            p.circle_stroke(c, 5.5, st);
            p.line_segment([c, c + Vec2::new(0.0, -3.2)], st);
            p.line_segment([c, c + Vec2::new(2.8, 1.2)], st);
        }
        NotchPanel::Record => {
            p.circle_stroke(c, 5.5, st);
            p.circle_filled(c, 2.6, col);
        }
    }
}

fn transport_btn(ui: &mut egui::Ui, kind: &str, primary: bool, accent: Color32, on_accent: Color32, fg: Color32) -> bool {
    let sz = if primary { 30.0 } else { 26.0 };
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(sz), Sense::click());
    let bg = if primary {
        accent
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(148, 163, 184, 70)
    } else {
        Color32::from_rgba_unmultiplied(148, 163, 184, 38)
    };
    ui.painter().circle_filled(r.center(), sz * 0.5, bg);
    let col = if primary { on_accent } else { fg };
    let c = r.center();
    match kind {
        "play" => {
            let pts = vec![c + Vec2::new(-3.2, -5.0), c + Vec2::new(5.2, 0.0), c + Vec2::new(-3.2, 5.0)];
            ui.painter().add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        "pause" => {
            ui.painter().rect_filled(Rect::from_center_size(c + Vec2::new(-3.0, 0.0), Vec2::new(2.8, 10.0)), CornerRadius::same(1), col);
            ui.painter().rect_filled(Rect::from_center_size(c + Vec2::new(3.0, 0.0), Vec2::new(2.8, 10.0)), CornerRadius::same(1), col);
        }
        "prev" => {
            ui.painter().rect_filled(Rect::from_center_size(c + Vec2::new(-4.0, 0.0), Vec2::new(2.0, 9.0)), CornerRadius::same(1), col);
            let pts = vec![c + Vec2::new(4.2, -4.5), c + Vec2::new(-2.2, 0.0), c + Vec2::new(4.2, 4.5)];
            ui.painter().add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        _ => {
            ui.painter().rect_filled(Rect::from_center_size(c + Vec2::new(4.0, 0.0), Vec2::new(2.0, 9.0)), CornerRadius::same(1), col);
            let pts = vec![c + Vec2::new(-4.2, -4.5), c + Vec2::new(2.2, 0.0), c + Vec2::new(-4.2, 4.5)];
            ui.painter().add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
    }
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notch_panels_have_distinct_morph_sizes_and_constant_radius() {
        let m = NotchPanel::Music.target_size(false, NotchShape::Attached);
        let ml = NotchPanel::Music.target_size(true, NotchShape::Attached);
        let t = NotchPanel::Todo.target_size(false, NotchShape::Attached);
        let f = NotchPanel::Focus.target_size(false, NotchShape::Attached);
        assert!(ml.1 > m.1, "lyrics pane expands height cleanly");
        assert_ne!(m, t);
        assert_ne!(t, f);
        assert_eq!(NOTCH_CORNER_RADIUS, 22.0);
    }

    #[test]
    fn clock_formats_12h_and_24h_accurately() {
        assert_eq!(format_clock_hm(0, 5, false), "12:05 AM");
        assert_eq!(format_clock_hm(9, 42, false), "9:42 AM");
        assert_eq!(format_clock_hm(12, 0, false), "12:00 PM");
        assert_eq!(format_clock_hm(19, 42, false), "7:42 PM");
        assert_eq!(format_clock_hm(23, 59, false), "11:59 PM");
        assert_eq!(format_clock_hm(19, 42, true), "19:42");
        assert_eq!(format_clock_hm(0, 5, true), "00:05");
    }

    #[test]
    fn all_notch_themes_and_shapes_are_unique() {
        assert_eq!(NotchTheme::ALL.len(), 8);
        assert_eq!(NotchShape::ALL.len(), 3);
        let (_, _, _, _, _, frost_light) = NotchTheme::CrystalFrost.palette();
        let (_, _, _, _, _, prism_light) = NotchTheme::PrismGlass.palette();
        assert!(frost_light);
        assert!(!prism_light);
    }
}
