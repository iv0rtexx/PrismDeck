//! Background capture thread (`prismdeck-bg`), cursor pass-through tracking,
//! and backdrop snapshot helpers.
//!
//! # DPI & Multi-Monitor Invariants (preserved from Director Report 05)
//! 1. **Monitor source of truth:** Backdrop capture (`monitor_bounds_for_point` /
//!    `window_rect_physical`) and viewport sizing (`work_area_for_point`) must always
//!    derive from `(anchor_center_x, anchor_center_y)`, never `primary_work_area()` alone.
//! 2. **Physical <-> logical conversion:** Always scale with `shared.viewport_logical`
//!    paired with `window_rect_physical` ratios (`win_w_phys / vp_log[0]`), never
//!    hardcoded `VP_HORIZ_*` / `VP_VERT_*` constants (clamping can shrink them!).
//! 3. **Never resize OS window mid-animation:** OS viewport changes only on startup,
//!    edge morph (`switch_dock_edge`), or `apply_window_geometry(..., true)`.
//! 4. **Hotkey summon (`SW_SHOW`):** Must restore visibility on the existing
//!    `anchor_center_x, anchor_center_y` without snapping back to primary monitor.
//! 5. **Stream capture hygiene:** `show_in_streams == true` uses `find_window_under_rect`
//!    and `PrintWindow` (on-change plus lazy 12s refresh); `show_in_streams == false` uses
//!    cropped `BitBlt` strictly inside `pill_rect_local` (~4 FPS).
//!
//! Backdrop pixel buffers use `Arc<[u8]>` so cloning `base_monitor_slot` on the
//! background thread is an atomic refcount bump instead of an ~8.3 MB memcpy.

use crate::app::SharedState;
use crate::liquid_glass::{capture_screen_rect_rgba, capture_window_region_rgba, BackdropFrame};
use crate::sessions::{poll_tracked_sessions, TrackedSession};
use crate::storage::CaptureBackend;
use crate::ui::helpers::{VP_HORIZ_H, VP_HORIZ_W};
use crate::wgc_capture::WgcCaptureSession;
use crate::win_utils::{
    cursor_pos, find_window_under_rect, foreground_exe_name, hide_window_for_capture,
    is_exclusive_fullscreen, monitor_bounds_for_point, show_window_after_capture,
    window_rect_physical,
};
use egui::Context;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub(crate) struct BgThreadHandles {
    pub(crate) shared: Arc<Mutex<SharedState>>,
    pub(crate) sessions: Arc<Mutex<Vec<TrackedSession>>>,
    pub(crate) hwnd_raw: Arc<AtomicIsize>,
    pub(crate) cursor_inside_local: Arc<AtomicBool>,
    pub(crate) cursor_local: Arc<Mutex<Option<[f32; 2]>>>,
    pub(crate) backdrop_slot: Arc<Mutex<Option<BackdropFrame>>>,
    pub(crate) base_monitor_slot: Arc<Mutex<Option<BackdropFrame>>>,
    pub(crate) backdrop_ver: Arc<AtomicU64>,
    pub(crate) ctx: Context,
}

pub(crate) fn spawn_bg_thread(h: BgThreadHandles) {
    let _ = std::thread::Builder::new()
        .name("prismdeck-bg".to_string())
        .spawn(move || {
            let mut last_inside = true;
            let mut last_under_sig: Option<(isize, u64)> = None;
            let mut last_pw_tick: u32 = 0;
            let mut ticks: u32 = 0;
            let mut wgc_session: Option<WgcCaptureSession> = None;

            loop {
                let (
                    is_open,
                    show_in_streams,
                    fullscreen_guard,
                    audio_reactive_rim,
                    capture_backend,
                    is_dragging,
                    vp_log,
                    rect_opt,
                    pill_opt,
                    active_exes,
                ) = match h.shared.lock() {
                    Ok(s) => (
                        s.is_open,
                        s.show_in_streams,
                        s.fullscreen_guard,
                        s.audio_reactive_rim,
                        s.capture_backend,
                        s.is_dragging,
                        s.viewport_logical,
                        s.interactive_rect_local,
                        s.pill_rect_local,
                        s.active_game_exes.clone(),
                    ),
                    Err(_) => (
                        false,
                        true,
                        false,
                        false,
                        CaptureBackend::BitBlt,
                        false,
                        [VP_HORIZ_W, VP_HORIZ_H],
                        None,
                        None,
                        Vec::new(),
                    ),
                };

                let mut wake = false;

                if ticks.is_multiple_of(15) {
                    if poll_tracked_sessions(&h.sessions, &h.shared) {
                        wake = true;
                    }
                    if is_open && !active_exes.is_empty() {
                        if let Some(fg) = foreground_exe_name() {
                            if active_exes.iter().any(|g| g == &fg) {
                                if let Ok(mut s) = h.shared.lock() {
                                    s.launched_game_focused = true;
                                }
                                wake = true;
                            }
                        }
                    }
                }

                if is_open {
                    if audio_reactive_rim && ticks.is_multiple_of(2) {
                        let peak = crate::sys_auto::get_audio_peak_level();
                        if let Ok(mut s) = h.shared.lock() {
                            let prev = s.audio_peak;
                            s.audio_peak = prev * 0.55 + peak * 0.45;
                            if (s.audio_peak - prev).abs() > 0.015 || s.audio_peak > 0.03 {
                                wake = true;
                            }
                        }
                    }
                    let hwnd = h.hwnd_raw.load(Ordering::Relaxed);
                    if let Some(win_rc) = window_rect_physical(hwnd) {
                        let win_w_phys = (win_rc.2 - win_rc.0).max(1);
                        let win_h_phys = (win_rc.3 - win_rc.1).max(1);

                        let pause_blur = fullscreen_guard && is_exclusive_fullscreen();

                        if pause_blur {
                            wgc_session = None;
                        } else if capture_backend == CaptureBackend::Wgc && !show_in_streams {
                            if ticks.is_multiple_of(6) {
                                let pill_rc = compute_pill_capture_rect(
                                    win_rc,
                                    win_w_phys,
                                    win_h_phys,
                                    vp_log,
                                    pill_opt,
                                    32.0,
                                );
                                let cx = (pill_rc.0 + pill_rc.2) / 2;
                                let cy = (pill_rc.1 + pill_rc.3) / 2;
                                if wgc_session
                                    .as_ref()
                                    .map(|s| !s.matches_point(cx, cy))
                                    .unwrap_or(true)
                                {
                                    wgc_session = WgcCaptureSession::start_for_point(cx, cy);
                                }
                                let v = h.backdrop_ver.fetch_add(1, Ordering::Relaxed) + 1;
                                let frame_opt = wgc_session
                                    .as_mut()
                                    .and_then(|s| s.try_capture_region(pill_rc, v))
                                    .or_else(|| {
                                        let pw = (pill_rc.2 - pill_rc.0).max(1);
                                        let ph = (pill_rc.3 - pill_rc.1).max(1);
                                        capture_screen_rect_rgba(pill_rc.0, pill_rc.1, pw, ph, v)
                                    });
                                if let Some(frame) = frame_opt {
                                    if let Ok(mut slot) = h.backdrop_slot.lock() {
                                        *slot = Some(frame);
                                    }
                                    wake = true;
                                }
                            }
                        } else if !show_in_streams {
                            wgc_session = None;
                            // WDA_EXCLUDEFROMCAPTURE: live BitBlt strictly of the small pill rect
                            // at ~4 fps (6x smaller & 3x slower than full-viewport 12.5 fps!).
                            if ticks.is_multiple_of(6) {
                                let pill_rc = compute_pill_capture_rect(
                                    win_rc,
                                    win_w_phys,
                                    win_h_phys,
                                    vp_log,
                                    pill_opt,
                                    32.0,
                                );
                                let pw = (pill_rc.2 - pill_rc.0).max(1);
                                let ph = (pill_rc.3 - pill_rc.1).max(1);
                                let v = h.backdrop_ver.fetch_add(1, Ordering::Relaxed) + 1;
                                if let Some(frame) =
                                    capture_screen_rect_rgba(pill_rc.0, pill_rc.1, pw, ph, v)
                                {
                                    if let Ok(mut slot) = h.backdrop_slot.lock() {
                                        *slot = Some(frame);
                                    }
                                    wake = true;
                                }
                            }
                        } else if !is_dragging {
                            wgc_session = None;
                            // Stream-visible (WDA_NONE): capture underlying tab on switch/move
                            // OR lazy 12s refresh so DWM isn't hammered with 1080p readbacks!
                            if ticks.is_multiple_of(5) {
                                let pill_rc = compute_pill_capture_rect(
                                    win_rc,
                                    win_w_phys,
                                    win_h_phys,
                                    vp_log,
                                    pill_opt,
                                    36.0,
                                );
                                let under = find_window_under_rect(hwnd, pill_rc);
                                let sig_changed = under != last_under_sig;
                                let periodic_due = ticks.wrapping_sub(last_pw_tick) >= 300;

                                if let Some((under_hwnd, _sig)) = under {
                                    if sig_changed || periodic_due {
                                        // Cheap Arc<[u8]> clone (refcount bump only, zero 8.3 MB copy!)
                                        let base_copy =
                                            h.base_monitor_slot.lock().ok().and_then(|g| g.clone());
                                        let v = h.backdrop_ver.fetch_add(1, Ordering::Relaxed) + 1;
                                        if let Some(frame) = capture_window_region_rgba(
                                            under_hwnd,
                                            pill_rc,
                                            v,
                                            base_copy.as_ref(),
                                        ) {
                                            if let Ok(mut slot) = h.backdrop_slot.lock() {
                                                *slot = Some(frame);
                                            }
                                            last_under_sig = under;
                                            last_pw_tick = ticks;
                                            wake = true;
                                        }
                                    }
                                } else if sig_changed {
                                    // Desktop visible under pill: restore base monitor wallpaper via Arc clone.
                                    last_under_sig = None;
                                    let base_copy =
                                        h.base_monitor_slot.lock().ok().and_then(|g| g.clone());
                                    if let Some(mut b) = base_copy {
                                        b.version =
                                            h.backdrop_ver.fetch_add(1, Ordering::Relaxed) + 1;
                                        if let Ok(mut slot) = h.backdrop_slot.lock() {
                                            *slot = Some(b);
                                        }
                                        wake = true;
                                    }
                                }
                            }
                        }

                        if let (Some(pt), Some(rect)) = (cursor_pos(), rect_opt) {
                            let lx = (pt.x - win_rc.0) as f32 * (vp_log[0] / win_w_phys as f32);
                            let ly = (pt.y - win_rc.1) as f32 * (vp_log[1] / win_h_phys as f32);
                            let inside = lx >= rect[0]
                                && lx <= rect[2]
                                && ly >= rect[1]
                                && ly <= rect[3];
                            if let Ok(mut cp) = h.cursor_local.lock() {
                                *cp = Some([lx, ly]);
                            }
                            if inside != last_inside {
                                last_inside = inside;
                                h.cursor_inside_local.store(inside, Ordering::Relaxed);
                                wake = true;
                            }
                        }
                    }
                } else {
                    wgc_session = None;
                    last_under_sig = None;
                    if let Ok(mut s) = h.shared.lock() {
                        s.audio_peak = 0.0;
                    }
                    if last_inside {
                        last_inside = false;
                        h.cursor_inside_local.store(false, Ordering::Relaxed);
                    }
                }

                ticks = ticks.wrapping_add(1);
                if wake {
                    h.ctx.request_repaint();
                }

                if is_open {
                    std::thread::sleep(Duration::from_millis(40));
                } else {
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        });
}

fn compute_pill_capture_rect(
    win_rc: (i32, i32, i32, i32),
    win_w_phys: i32,
    win_h_phys: i32,
    vp_log: [f32; 2],
    pill_opt: Option<[f32; 4]>,
    pad_logical: f32,
) -> (i32, i32, i32, i32) {
    let sx = win_w_phys as f32 / vp_log[0].max(1.0);
    let sy = win_h_phys as f32 / vp_log[1].max(1.0);
    let pad_px = (pad_logical * sx).round() as i32;
    match pill_opt {
        Some(pr) => (
            (win_rc.0 + (pr[0] * sx).floor() as i32 - pad_px).max(win_rc.0),
            (win_rc.1 + (pr[1] * sy).floor() as i32 - pad_px).max(win_rc.1),
            (win_rc.0 + (pr[2] * sx).ceil() as i32 + pad_px).min(win_rc.2),
            (win_rc.1 + (pr[3] * sy).ceil() as i32 + pad_px).min(win_rc.3),
        ),
        None => win_rc,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn capture_backdrop_now(
    hwnd: isize,
    show_in_streams: bool,
    opacity: f32,
    anchor_center_x: i32,
    anchor_center_y: i32,
    backdrop_ver: &AtomicU64,
    base_monitor_slot: &Mutex<Option<BackdropFrame>>,
    backdrop_slot: &Mutex<Option<BackdropFrame>>,
) {
    let v = backdrop_ver.fetch_add(1, Ordering::Relaxed) + 1;
    let frame = if show_in_streams {
        let need_hide = opacity > 0.005;
        if need_hide {
            hide_window_for_capture(hwnd);
        }
        let (mx, my, mw, mh) = monitor_bounds_for_point(anchor_center_x, anchor_center_y);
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
        if show_in_streams {
            if let Ok(mut b) = base_monitor_slot.lock() {
                *b = Some(f.clone());
            }
        }
        if let Ok(mut slot) = backdrop_slot.lock() {
            *slot = Some(f);
        }
    }
}
