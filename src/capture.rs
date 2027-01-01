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
use crate::storage::DockEdge;
use crate::ui::helpers::{
    is_cursor_at_dock_center_spot, is_cursor_at_dock_edge, VP_HORIZ_H, VP_HORIZ_W,
};
use crate::win_utils::{
    cursor_pos, find_window_under_rect, foreground_exe_name, foreground_hwnd_raw,
    hide_window_for_capture, is_window_visible, monitor_bounds_for_point,
    monitor_dpi_scale_for_point, show_window_after_capture, window_rect_physical, ShellAction,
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
            let mut last_frame_sig: Option<(u32, u32, i32, i32, u64)> = None;
            let mut last_fg_hwnd: isize = 0;
            let mut last_pw_tick: u32 = 0;
            let mut ticks: u32 = 0;
            let mut edge_rearmed = true;
            let mut edge_dwell_since: Option<std::time::Instant> = None;
            let mut hidden_park_stage: u8 = 0;
            let mut clear_game_streak: u32 = 0;
            let mut pill_gpu_sampler: Option<crate::tiles::PdhGpuSampler> = None;
            let mut pill_heavy_gpu = false;

            loop {
                if crate::win_utils::is_app_shutting_down() {
                    break;
                }
                let (
                    is_open,
                    window_hidden,
                    ambient_pill_active,
                    ambient_want_pill,
                    ambient_pill_suppressed,
                    ambient_pill_trigger,
                    ambient_trigger_half_px,
                    ambient_pill_show,
                    tracked_game_exes,
                    hidden_at,
                    show_in_streams,
                    auto_hide_edge,
                    auto_hide_delay_ms,
                    auto_game_mode,
                    suppress_edge_in_fullscreen,
                    game_mode_active,
                    dock_edge,
                    anchor_phys,
                    is_dragging,
                    overlay_open,
                    backdrop_dirty,
                    vp_log,
                    rect_opt,
                    pill_opt,
                    active_exes,
                ) = match h.shared.lock() {
                    Ok(mut s) => {
                        let dirty = std::mem::take(&mut s.backdrop_dirty);
                        (
                            s.is_open,
                            s.window_hidden,
                            s.ambient_pill_active,
                            s.ambient_want_pill,
                            s.ambient_pill_suppressed,
                            s.ambient_pill_trigger,
                            s.ambient_trigger_half_px,
                            s.ambient_pill_show,
                            s.tracked_game_exes.clone(),
                            s.hidden_at,
                            s.show_in_streams,
                            s.auto_hide_edge,
                            s.auto_hide_delay_ms,
                            s.auto_game_mode,
                            s.suppress_edge_in_fullscreen,
                            s.game_mode_active,
                            s.dock_edge,
                            s.anchor_phys,
                            s.is_dragging,
                            s.overlay_open,
                            dirty,
                            s.viewport_logical,
                            s.interactive_rect_local,
                            s.pill_rect_local,
                            s.active_game_exes.clone(),
                        )
                    }
                    Err(_) => (
                        false,
                        false,
                        false,
                        false,
                        false,
                        crate::storage::AmbientPillTrigger::PillOnly,
                        92u32,
                        crate::storage::AmbientPillShow::Always,
                        Vec::new(),
                        None,
                        true,
                        false,
                        250,
                        true,
                        true,
                        false,
                        DockEdge::Bottom,
                        (0, 0),
                        false,
                        false,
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
                    edge_rearmed = false;
                    edge_dwell_since = None;
                    hidden_park_stage = 0;
                    let hwnd = h.hwnd_raw.load(Ordering::Relaxed);
                    if let Some(win_rc) = window_rect_physical(hwnd) {
                        let win_w_phys = (win_rc.2 - win_rc.0).max(1);
                        let win_h_phys = (win_rc.3 - win_rc.1).max(1);

                        if game_mode_active {
                            // Game Mode (Eco Glass): skip live BitBlt/PrintWindow captures & GPU texture uploads!
                        } else if !show_in_streams {
                            // WDA_EXCLUDEFROMCAPTURE: live BitBlt strictly of the small pill rect
                            // at ~4 fps (6x smaller & 3x slower than full-viewport 12.5 fps!).
                            if ticks.is_multiple_of(6) {
                                // When Settings / Context Menu / Picker is open, capture the full
                                // viewport rect so panels above/beside the Dock never sample
                                // out-of-bounds UVs or smear vertically.
                                let cap_rc = if overlay_open {
                                    win_rc
                                } else {
                                    compute_pill_capture_rect(
                                        win_rc,
                                        win_w_phys,
                                        win_h_phys,
                                        vp_log,
                                        pill_opt,
                                        64.0,
                                    )
                                };
                                let pw = (cap_rc.2 - cap_rc.0).max(1);
                                let ph = (cap_rc.3 - cap_rc.1).max(1);
                                let v = h.backdrop_ver.fetch_add(1, Ordering::Relaxed) + 1;
                                if let Some(frame) =
                                    capture_screen_rect_rgba(cap_rc.0, cap_rc.1, pw, ph, v)
                                {
                                    let sig = (
                                        frame.width,
                                        frame.height,
                                        frame.screen_x,
                                        frame.screen_y,
                                        frame.content_hash,
                                    );
                                    if last_frame_sig != Some(sig) {
                                        last_frame_sig = Some(sig);
                                        if let Ok(mut slot) = h.backdrop_slot.lock() {
                                            *slot = Some(frame);
                                        }
                                        wake = true;
                                    }
                                }
                            }
                        } else if !is_dragging {
                            // Stream-visible (WDA_NONE): refresh on foreground/window change,
                            // dock interaction (`backdrop_dirty`), or 1.0s periodic refresh while
                            // open (throttled to <= 5 Hz; 0 captures while SW_HIDE).
                            if backdrop_dirty || ticks.is_multiple_of(5) {
                                let cap_rc = if overlay_open {
                                    win_rc
                                } else {
                                    compute_pill_capture_rect(
                                        win_rc,
                                        win_w_phys,
                                        win_h_phys,
                                        vp_log,
                                        pill_opt,
                                        64.0,
                                    )
                                };
                                let cur_fg = foreground_hwnd_raw();
                                let fg_changed = cur_fg != 0 && cur_fg != hwnd && cur_fg != last_fg_hwnd;
                                if cur_fg != 0 && cur_fg != hwnd {
                                    last_fg_hwnd = cur_fg;
                                }
                                let under = find_window_under_rect(hwnd, cap_rc);
                                let sig_changed = under != last_under_sig;
                                let periodic_due = ticks.wrapping_sub(last_pw_tick) >= 75;

                                if let Some((under_hwnd, _sig)) = under {
                                    if sig_changed || fg_changed || backdrop_dirty || periodic_due {
                                        let base_copy =
                                            h.base_monitor_slot.lock().ok().and_then(|g| g.clone());
                                        let v = h.backdrop_ver.fetch_add(1, Ordering::Relaxed) + 1;
                                        if let Some(frame) = capture_window_region_rgba(
                                            under_hwnd,
                                            cap_rc,
                                            v,
                                            base_copy.as_ref(),
                                        ) {
                                            let sig = (
                                                frame.width,
                                                frame.height,
                                                frame.screen_x,
                                                frame.screen_y,
                                                frame.content_hash,
                                            );
                                            last_under_sig = under;
                                            last_pw_tick = ticks;
                                            if last_frame_sig != Some(sig) {
                                                last_frame_sig = Some(sig);
                                                if let Ok(mut slot) = h.backdrop_slot.lock() {
                                                    *slot = Some(frame);
                                                }
                                                wake = true;
                                            }
                                        }
                                    }
                                } else if sig_changed || fg_changed || backdrop_dirty {
                                    // Desktop visible under pill: restore base monitor wallpaper via Arc clone.
                                    last_under_sig = None;
                                    let base_copy =
                                        h.base_monitor_slot.lock().ok().and_then(|g| g.clone());
                                    if let Some(mut b) = base_copy {
                                        let sig = (
                                            b.width,
                                            b.height,
                                            b.screen_x,
                                            b.screen_y,
                                            b.content_hash,
                                        );
                                        last_pw_tick = ticks;
                                        if last_frame_sig != Some(sig) {
                                            last_frame_sig = Some(sig);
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
                    last_under_sig = None;
                    last_frame_sig = None;
                    if last_inside {
                        last_inside = false;
                        h.cursor_inside_local.store(false, Ordering::Relaxed);
                    }
                    // Workaround for eframe 0.31 / winit ControlFlow::Poll spin bug (#5229):
                    // `ShowWindow(SW_HIDE)` delivers `WindowEvent::Focused(false)` -> `RepaintNext`
                    // -> `ControlFlow::Poll` + `request_redraw()`, and Windows drops `WM_PAINT` on a
                    // hidden HWND so `ControlFlow::Poll` spins the main thread at 100% of 1 CPU core.
                    // Sending a far-future `request_repaint_after(1h)` once after `SW_HIDE` settles
                    // forces `check_redraw_requests` back to `ControlFlow::WaitUntil(+1h)` -> 0.0% CPU,
                    // while any subsequent `request_repaint()` still wakes the window instantaneously.
                    if window_hidden {
                        let keep_music_poll = ambient_want_pill
                            && !ambient_pill_suppressed
                            && ambient_pill_show == crate::storage::AmbientPillShow::MusicOnly;
                        if !keep_music_poll {
                            let elapsed = hidden_at.map(|t| t.elapsed()).unwrap_or_default();
                            if hidden_park_stage == 0 && elapsed >= Duration::from_millis(120) {
                                hidden_park_stage = 1;
                                h.ctx.request_repaint_after(Duration::from_secs(3600));
                            } else if hidden_park_stage == 1 && elapsed >= Duration::from_millis(500) {
                                hidden_park_stage = 2;
                                h.ctx.request_repaint_after(Duration::from_secs(3599));
                            }
                        } else {
                            hidden_park_stage = 0;
                        }
                    } else {
                        hidden_park_stage = 0;
                    }

                    // Cropped live backdrop refresh for the slim liquid-glass Ambient Edge Pill
                    // (~0.65s interval, tiny rect strictly around the pill) so GLSL frost blurs live pixels!
                    if ambient_pill_active && !game_mode_active && ticks.is_multiple_of(8) {
                        let hwnd = h.hwnd_raw.load(Ordering::Relaxed);
                        if let Some(win_rc) = window_rect_physical(hwnd) {
                            let win_w_phys = (win_rc.2 - win_rc.0).max(1);
                            let win_h_phys = (win_rc.3 - win_rc.1).max(1);
                            let cap_rc = compute_pill_capture_rect(
                                win_rc,
                                win_w_phys,
                                win_h_phys,
                                vp_log,
                                pill_opt,
                                48.0,
                            );
                            if !show_in_streams {
                                let pw = (cap_rc.2 - cap_rc.0).max(1);
                                let ph = (cap_rc.3 - cap_rc.1).max(1);
                                let v = h.backdrop_ver.fetch_add(1, Ordering::Relaxed) + 1;
                                if let Some(frame) = capture_screen_rect_rgba(cap_rc.0, cap_rc.1, pw, ph, v) {
                                    let sig = (frame.width, frame.height, frame.screen_x, frame.screen_y, frame.content_hash);
                                    if last_frame_sig != Some(sig) {
                                        last_frame_sig = Some(sig);
                                        if let Ok(mut slot) = h.backdrop_slot.lock() {
                                            *slot = Some(frame);
                                        }
                                        wake = true;
                                    }
                                }
                            } else if let Some((under_hwnd, _sig)) = find_window_under_rect(hwnd, cap_rc) {
                                let base_copy = h.base_monitor_slot.lock().ok().and_then(|g| g.clone());
                                let v = h.backdrop_ver.fetch_add(1, Ordering::Relaxed) + 1;
                                if let Some(frame) = capture_window_region_rgba(under_hwnd, cap_rc, v, base_copy.as_ref()) {
                                    let sig = (frame.width, frame.height, frame.screen_x, frame.screen_y, frame.content_hash);
                                    if last_frame_sig != Some(sig) {
                                        last_frame_sig = Some(sig);
                                        if let Ok(mut slot) = h.backdrop_slot.lock() {
                                            *slot = Some(frame);
                                        }
                                        wake = true;
                                    }
                                }
                            } else {
                                let base_copy = h.base_monitor_slot.lock().ok().and_then(|g| g.clone());
                                if let Some(mut b) = base_copy {
                                    let sig = (b.width, b.height, b.screen_x, b.screen_y, b.content_hash);
                                    if last_frame_sig != Some(sig) {
                                        last_frame_sig = Some(sig);
                                        b.version = h.backdrop_ver.fetch_add(1, Ordering::Relaxed) + 1;
                                        if let Ok(mut slot) = h.backdrop_slot.lock() {
                                            *slot = Some(b);
                                        }
                                        wake = true;
                                    }
                                }
                            }
                        }
                    }

                    // Lightweight heavy-GPU monitor for Ambient Edge Pill (~0.5 Hz ONLY when pill mode is ON).
                    // Hides pill to literal 0.00% SW_HIDE at >= 65% 3D GPU load; restores cleanly at <= 45%.
                    if !is_open && ambient_want_pill && ticks.is_multiple_of(20) {
                        if pill_gpu_sampler.is_none() {
                            pill_gpu_sampler = crate::tiles::PdhGpuSampler::new();
                        }
                        if let Some(pct) = pill_gpu_sampler.as_mut().and_then(|s| s.sample()) {
                            let next_heavy = if pill_heavy_gpu {
                                pct > 45.0
                            } else {
                                pct >= 65.0
                            };
                            if next_heavy != pill_heavy_gpu {
                                pill_heavy_gpu = next_heavy;
                                if let Ok(mut s) = h.shared.lock() {
                                    s.heavy_gpu_active = next_heavy;
                                }
                                if !window_hidden {
                                    h.ctx.request_repaint();
                                }
                            }
                        }
                    } else if !ambient_want_pill && pill_gpu_sampler.is_some() {
                        pill_gpu_sampler = None;
                        pill_heavy_gpu = false;
                        if let Ok(mut s) = h.shared.lock() {
                            s.heavy_gpu_active = false;
                        }
                    }

                    // Auto-restore the Ambient Edge Pill only after 2 consecutive non-game checks (~2s)
                    // so brief Unreal/overlay focus flickers inside games never flash the pill back!
                    if !is_open && ambient_want_pill && ambient_pill_suppressed && window_hidden && ticks.is_multiple_of(10) {
                        let own_hwnd = h.hwnd_raw.load(Ordering::Relaxed);
                        if !pill_heavy_gpu
                            && !crate::win_utils::is_game_active_foreground(own_hwnd, &tracked_game_exes)
                        {
                            clear_game_streak = clear_game_streak.saturating_add(1);
                            if clear_game_streak >= 2 {
                                clear_game_streak = 0;
                                if let Ok(mut s) = h.shared.lock() {
                                    s.ambient_pill_suppressed = false;
                                }
                                show_window_after_capture(own_hwnd);
                                h.ctx.request_repaint();
                            }
                        } else {
                            clear_game_streak = 0;
                        }
                    } else if !ambient_pill_suppressed {
                        clear_game_streak = 0;
                    }

                    // Ambient Edge Auto-Hide (10 Hz wake-up budget, zero global hooks, ~0% idle GPU):
                    // Works in BOTH `FullyHidden` (`SW_HIDE`) and `EdgePill` (slim living handle pill)
                    // modes; honors `auto_hide_delay_ms` dwell and ALWAYS blocks during games!
                    if auto_hide_edge && (window_hidden || ambient_pill_active) {
                        let cooldown_ok = hidden_at
                            .map(|t| t.elapsed() >= Duration::from_millis(400))
                            .unwrap_or(true);
                        if let Some(pt) = cursor_pos() {
                            let mon = monitor_bounds_for_point(anchor_phys.0, anchor_phys.1);
                            let dpi = monitor_dpi_scale_for_point(anchor_phys.0, anchor_phys.1);
                            let trigger_px = if ambient_pill_active {
                                (10.0 * dpi).round() as i32
                            } else {
                                (6.0 * dpi).round() as i32
                            };
                            let own_hwnd = h.hwnd_raw.load(Ordering::Relaxed);
                            let game_blocking = ambient_pill_suppressed
                                || crate::win_utils::is_game_active_foreground(own_hwnd, &tracked_game_exes)
                                || (auto_game_mode && suppress_edge_in_fullscreen && crate::win_utils::is_fullscreen_app_active());
                            let at_edge = if game_blocking {
                                false
                            } else {
                                is_cursor_at_dock_edge(pt.x, pt.y, mon, dock_edge, trigger_px)
                            };
                            let half_span_log = ambient_trigger_half_px.clamp(40, 600) as f32;
                            let at_center_spot = if game_blocking {
                                false
                            } else {
                                let half_span = (half_span_log * dpi).round() as i32;
                                is_cursor_at_dock_center_spot(
                                    pt.x,
                                    pt.y,
                                    mon,
                                    anchor_phys,
                                    dock_edge,
                                    half_span,
                                    trigger_px,
                                )
                            };
                            // Hovering directly over the ambient pill (honors custom Trigger Width!).
                            let over_pill = !game_blocking
                                && ambient_pill_active
                                && pill_opt
                                    .zip(window_rect_physical(own_hwnd))
                                    .map(|(pr, wrc)| {
                                        let win_w = (wrc.2 - wrc.0).max(1) as f32;
                                        let win_h = (wrc.3 - wrc.1).max(1) as f32;
                                        let lx = (pt.x - wrc.0) as f32 * (vp_log[0] / win_w);
                                        let ly = (pt.y - wrc.1) as f32 * (vp_log[1] / win_h);
                                        if let Ok(mut cp) = h.cursor_local.lock() {
                                            *cp = Some([lx, ly]);
                                        }
                                        let cx = (pr[0] + pr[2]) * 0.5;
                                        let cy = (pr[1] + pr[3]) * 0.5;
                                        let pill_hw = ((pr[2] - pr[0]) * 0.5).max(half_span_log);
                                        let pill_hh = ((pr[3] - pr[1]) * 0.5).max(half_span_log);
                                        match dock_edge {
                                            DockEdge::Bottom => {
                                                (lx - cx).abs() <= pill_hw + 6.0
                                                    && ly >= pr[1] - 6.0
                                                    && ly <= pr[3] + 6.0
                                            }
                                            DockEdge::Left | DockEdge::Right => {
                                                (ly - cy).abs() <= pill_hh + 6.0
                                                    && lx >= pr[0] - 6.0
                                                    && lx <= pr[2] + 6.0
                                            }
                                        }
                                    })
                                    .unwrap_or(false);
                            if ambient_pill_active && over_pill != last_inside {
                                last_inside = over_pill;
                                h.cursor_inside_local.store(over_pill, Ordering::Relaxed);
                                wake = true;
                            }
                            // For `AmbientPillShow::HoverSpot`: peek pill ONLY near the configured center spot!
                            if !game_blocking && ambient_pill_show == crate::storage::AmbientPillShow::HoverSpot {
                                let spot_half = (half_span_log * dpi).round() as i32;
                                let spot_depth = (14.0 * dpi).round() as i32;
                                let in_spot = is_cursor_at_dock_center_spot(
                                    pt.x,
                                    pt.y,
                                    mon,
                                    anchor_phys,
                                    dock_edge,
                                    spot_half,
                                    spot_depth,
                                );
                                let changed = if let Ok(mut s) = h.shared.lock() {
                                    let prev = s.ambient_spot_hovered;
                                    s.ambient_spot_hovered = in_spot || over_pill;
                                    s.ambient_spot_hovered != prev
                                } else {
                                    false
                                };
                                if changed {
                                    h.ctx.request_repaint();
                                }
                            }
                            // STRICT trigger check across ALL hide modes (`EdgePill`, `FullyHidden`, `MusicOnly`):
                            // When `PillOnly` (default) is selected, hovering away from the center/pill
                            // along the bottom/left/right edge NEVER triggers the dock!
                            let hit = if ambient_pill_active {
                                match ambient_pill_trigger {
                                    crate::storage::AmbientPillTrigger::PillOnly => over_pill,
                                    crate::storage::AmbientPillTrigger::FullEdge => at_edge || over_pill,
                                }
                            } else if ambient_pill_show == crate::storage::AmbientPillShow::HoverSpot {
                                // In HoverSpot mode, approaching the center spot peeks the *pill*
                                // first; only hovering/clicking the pill opens the full dock!
                                false
                            } else {
                                match ambient_pill_trigger {
                                    crate::storage::AmbientPillTrigger::PillOnly => at_center_spot,
                                    crate::storage::AmbientPillTrigger::FullEdge => at_edge,
                                }
                            };
                            if !hit {
                                edge_rearmed = true;
                                edge_dwell_since = None;
                            } else if edge_rearmed && cooldown_ok {
                                let dwell_req = Duration::from_millis(u64::from(auto_hide_delay_ms));
                                let since = *edge_dwell_since.get_or_insert_with(std::time::Instant::now);
                                if since.elapsed() >= dwell_req {
                                    edge_rearmed = false;
                                    edge_dwell_since = None;
                                    if let Ok(mut s) = h.shared.lock() {
                                        if !s.actions.iter().any(|a| matches!(a, ShellAction::EdgeReveal)) {
                                            s.actions.push_back(ShellAction::EdgeReveal);
                                        }
                                    }
                                    let hwnd = h.hwnd_raw.load(Ordering::Relaxed);
                                    if window_hidden {
                                        show_window_after_capture(hwnd);
                                    }
                                    h.ctx.request_repaint();
                                }
                            }
                        }
                    } else if !window_hidden && !ambient_pill_active {
                        edge_rearmed = false;
                        edge_dwell_since = None;
                    }
                }

                ticks = ticks.wrapping_add(1);
                // Avoid triggering eframe 0.31's ControlFlow::Poll spin bug (#5229) when SW_HIDE is set.
                if wake && is_open && is_window_visible(h.hwnd_raw.load(Ordering::Relaxed)) {
                    h.ctx.request_repaint();
                }

                if is_open {
                    std::thread::sleep(Duration::from_millis(40));
                } else if auto_hide_edge {
                    // Poll briskly ONLY while the cursor is actively dwelling at the edge
                    // so e.g. a 150ms–250ms reveal delay fires accurately; stay at 10 Hz elsewhere.
                    let sleep_ms = if edge_dwell_since.is_some() { 30 } else { 100 };
                    std::thread::sleep(Duration::from_millis(sleep_ms));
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
