//! Unified analytical spring system & per-surface frame/latency instrumentation (Phase A).
//!
//! # Guarantees
//! - **Closed-form damped harmonic oscillator:** exact solution for underdamped, critically damped,
//!   and overdamped regimes. Frame-rate independent — identical curve at 60Hz, 120Hz, 180Hz, 240Hz.
//! - **Interruptible everywhere:** changing target keeps current `(value, velocity)` intact so
//!   reversing mid-morph never snaps or jumps.
//! - **Reduced-motion mode:** snaps instantly to `target` with zero velocity and zero extra frames.
//! - **Measurable telemetry:** ring buffer of recent frame intervals per surface (`Dock`, `Notch`),
//!   exact `p50`/`p95`/`p99`/`max`, over-budget frame count (`> 2× refresh interval`),
//!   `hover → first expansion frame` latency, and `hotkey → visible` latency.

use serde::Serialize;
use std::collections::VecDeque;
use std::time::Instant;

pub const TELEMETRY_WINDOW: usize = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpringPreset {
    /// Notch width, height, and panel-to-panel morph (~380ms settle, ~2.0% gentle overshoot).
    Morph,
    /// Active icon pill, checkmarks, Focus completion pulse (~270ms settle, ~3.8% crisp pop).
    Pop,
    /// Tab indicator slide, list shifts, subtle transitions (~300ms settle, ~0.1% overshoot).
    Slide,
    /// Staggered item entrance (ease-out settle, 20–40ms step, max total 400ms).
    #[allow(dead_code)]
    Stagger,
}

impl SpringPreset {
    /// `(omega_n rad/s, zeta damping ratio)`.
    pub const fn params(self) -> (f32, f32) {
        match self {
            SpringPreset::Morph => (16.5, 0.78),
            SpringPreset::Pop => (24.0, 0.72),
            SpringPreset::Slide => (20.0, 0.92),
            SpringPreset::Stagger => (22.0, 0.85),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub fn new(initial: f32, preset: SpringPreset) -> Self {
        let (omega, zeta) = preset.params();
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            omega,
            zeta,
        }
    }

    /// Updates target while preserving `(value, velocity)` so reversals never snap.
    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    #[allow(dead_code)]
    pub fn set_preset(&mut self, preset: SpringPreset) {
        let (omega, zeta) = preset.params();
        self.omega = omega;
        self.zeta = zeta;
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn impulse(&mut self, delta_vel: f32) {
        self.velocity += delta_vel;
    }

    pub fn is_settled(&self) -> bool {
        (self.target - self.value).abs() < 0.08 && self.velocity.abs() < 0.35
    }

    /// Advances using the closed-form solution of `x'' + 2*zeta*w*x' + w^2*(x - target) = 0`.
    /// Returns `true` while still animating, `false` once settled.
    pub fn step(&mut self, dt: f32, reduced_motion: bool) -> bool {
        if reduced_motion {
            self.snap(self.target);
            return false;
        }
        let dt = dt.clamp(0.0, 0.1);
        if dt <= 0.0 {
            return !self.is_settled();
        }
        let w = self.omega.max(0.5);
        let z = self.zeta.max(0.05);
        let x0 = self.value - self.target;
        let v0 = self.velocity;

        let (x1, v1) = if z < 0.999 {
            // Underdamped
            let wd = w * (1.0 - z * z).sqrt();
            let decay = (-z * w * dt).exp();
            let cos = (wd * dt).cos();
            let sin = (wd * dt).sin();
            let c1 = x0;
            let c2 = (v0 + z * w * x0) / wd;
            let x = decay * (c1 * cos + c2 * sin);
            let v = decay * ((c2 * wd - c1 * z * w) * cos - (c1 * wd + c2 * z * w) * sin);
            (x, v)
        } else if z <= 1.001 {
            // Critically damped
            let decay = (-w * dt).exp();
            let c2 = v0 + w * x0;
            let x = decay * (x0 + c2 * dt);
            let v = decay * (c2 - w * (x0 + c2 * dt));
            (x, v)
        } else {
            // Overdamped
            let root = (z * z - 1.0).sqrt();
            let r1 = -w * (z - root);
            let r2 = -w * (z + root);
            let c2 = (v0 - r1 * x0) / (r2 - r1);
            let c1 = x0 - c2;
            let e1 = (r1 * dt).exp();
            let e2 = (r2 * dt).exp();
            let x = c1 * e1 + c2 * e2;
            let v = c1 * r1 * e1 + c2 * r2 * e2;
            (x, v)
        };

        self.value = self.target + x1;
        self.velocity = v1;

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Computes normalized stagger progress `[0..1]` for item `index` of `count`,
/// clamping total cascade duration to `<= 0.40s` per spec.
#[allow(dead_code)]
pub fn stagger_progress(elapsed_s: f32, index: usize, count: usize, step_s: f32) -> f32 {
    if count <= 1 {
        return ease_out_cubic((elapsed_s / 0.22).clamp(0.0, 1.0));
    }
    let clamped_step = step_s.clamp(0.02, 0.04);
    let max_span = 0.40_f32;
    let total_delay_span = (clamped_step * (count - 1) as f32).min(max_span - 0.16);
    let delay = (index as f32 / (count - 1) as f32) * total_delay_span;
    let local = ((elapsed_s - delay) / 0.18).clamp(0.0, 1.0);
    ease_out_cubic(local)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Content alpha curve: stays hidden while shell is < 68% open, then smoothly cross-fades
/// in as the morph finishes so text never pops or smears during expansion.
pub fn content_reveal_alpha(open_fraction: f32, reduced_motion: bool) -> f32 {
    if reduced_motion {
        if open_fraction > 0.5 { 1.0 } else { 0.0 }
    } else {
        smoothstep(0.68, 0.96, open_fraction)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct FrameStats {
    pub samples: usize,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub p99_ms: f32,
    pub max_ms: f32,
    pub over_budget_2x: usize,
}

#[derive(Debug, Clone)]
struct SurfaceRing {
    samples_ms: VecDeque<f32>,
    last_frame: Option<Instant>,
}

impl Default for SurfaceRing {
    fn default() -> Self {
        Self {
            samples_ms: VecDeque::with_capacity(TELEMETRY_WINDOW),
            last_frame: None,
        }
    }
}

impl SurfaceRing {
    fn record_frame(&mut self, now: Instant) {
        if let Some(prev) = self.last_frame {
            let ms = now.saturating_duration_since(prev).as_secs_f32() * 1000.0;
            // Ignore idle gaps > 250ms so parked windows don't pollute animation frame stats.
            if ms > 0.25 && ms < 250.0 {
                if self.samples_ms.len() >= TELEMETRY_WINDOW {
                    self.samples_ms.pop_front();
                }
                self.samples_ms.push_back(ms);
            }
        }
        self.last_frame = Some(now);
    }

    fn reset_gap(&mut self) {
        self.last_frame = None;
    }

    fn stats(&self, budget_2x_ms: f32) -> FrameStats {
        if self.samples_ms.is_empty() {
            return FrameStats::default();
        }
        let mut sorted: Vec<f32> = self.samples_ms.iter().copied().collect();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = sorted.len();
        let pct = |p: f32| -> f32 {
            let idx = ((p * (n - 1) as f32).round() as usize).min(n - 1);
            sorted[idx]
        };
        let over = sorted.iter().filter(|&&m| m > budget_2x_ms).count();
        FrameStats {
            samples: n,
            p50_ms: pct(0.50),
            p95_ms: pct(0.95),
            p99_ms: pct(0.99),
            max_ms: sorted[n - 1],
            over_budget_2x: over,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TelemetryReport {
    pub refresh_hz: u32,
    pub refresh_interval_ms: f32,
    pub budget_2x_ms: f32,
    pub notch: FrameStats,
    pub dock: FrameStats,
    pub last_hover_to_first_frame_ms: Option<f32>,
    pub max_hover_to_first_frame_ms: Option<f32>,
    pub last_hotkey_to_visible_ms: Option<f32>,
    pub max_hotkey_to_visible_ms: Option<f32>,
}

pub struct MotionTelemetry {
    pub refresh_hz: u32,
    notch_ring: SurfaceRing,
    dock_ring: SurfaceRing,
    #[allow(dead_code)]
    hover_pending_at: Option<Instant>,
    hotkey_pending_at: Option<Instant>,
    pub last_hover_latency_ms: Option<f32>,
    pub max_hover_latency_ms: Option<f32>,
    pub last_hotkey_latency_ms: Option<f32>,
    pub max_hotkey_latency_ms: Option<f32>,
}

impl Default for MotionTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl MotionTelemetry {
    pub fn new() -> Self {
        Self {
            refresh_hz: detect_primary_refresh_hz().max(60),
            notch_ring: SurfaceRing::default(),
            dock_ring: SurfaceRing::default(),
            hover_pending_at: None,
            hotkey_pending_at: None,
            last_hover_latency_ms: None,
            max_hover_latency_ms: None,
            last_hotkey_latency_ms: None,
            max_hotkey_latency_ms: None,
        }
    }

    pub fn refresh_interval_ms(&self) -> f32 {
        1000.0 / (self.refresh_hz.max(30) as f32)
    }

    pub fn budget_2x_ms(&self) -> f32 {
        self.refresh_interval_ms() * 2.0
    }

    pub fn record_notch_frame(&mut self, animating: bool) {
        if animating {
            self.notch_ring.record_frame(Instant::now());
        } else {
            self.notch_ring.reset_gap();
        }
    }

    pub fn record_dock_frame(&mut self, animating: bool) {
        if animating {
            self.dock_ring.record_frame(Instant::now());
        } else {
            self.dock_ring.reset_gap();
        }
    }

    #[allow(dead_code)]
    pub fn mark_hover_expand_requested(&mut self) {
        self.hover_pending_at = Some(Instant::now());
    }

    #[allow(dead_code)]
    pub fn mark_hover_first_frame_rendered(&mut self) {
        if let Some(at) = self.hover_pending_at.take() {
            let ms = at.elapsed().as_secs_f32() * 1000.0;
            self.last_hover_latency_ms = Some(ms);
            self.max_hover_latency_ms = Some(self.max_hover_latency_ms.map(|p| p.max(ms)).unwrap_or(ms));
        }
    }

    pub fn mark_hotkey_summon_requested(&mut self) {
        self.hotkey_pending_at = Some(Instant::now());
    }

    pub fn mark_hotkey_visible_rendered(&mut self) {
        if let Some(at) = self.hotkey_pending_at.take() {
            let ms = at.elapsed().as_secs_f32() * 1000.0;
            self.last_hotkey_latency_ms = Some(ms);
            self.max_hotkey_latency_ms = Some(self.max_hotkey_latency_ms.map(|p| p.max(ms)).unwrap_or(ms));
        }
    }

    #[allow(dead_code)]
    pub fn clear_samples(&mut self) {
        self.notch_ring = SurfaceRing::default();
        self.dock_ring = SurfaceRing::default();
        self.last_hover_latency_ms = None;
        self.max_hover_latency_ms = None;
        self.last_hotkey_latency_ms = None;
        self.max_hotkey_latency_ms = None;
    }

    pub fn report(&self) -> TelemetryReport {
        let b2 = self.budget_2x_ms();
        TelemetryReport {
            refresh_hz: self.refresh_hz,
            refresh_interval_ms: self.refresh_interval_ms(),
            budget_2x_ms: b2,
            notch: self.notch_ring.stats(b2),
            dock: self.dock_ring.stats(b2),
            last_hover_to_first_frame_ms: self.last_hover_latency_ms,
            max_hover_to_first_frame_ms: self.max_hover_latency_ms,
            last_hotkey_to_visible_ms: self.last_hotkey_latency_ms,
            max_hotkey_to_visible_ms: self.max_hotkey_latency_ms,
        }
    }
}

/// Detects the primary display refresh rate via `EnumDisplaySettingsW`.
pub fn detect_primary_refresh_hz() -> u32 {
    #[repr(C)]
    struct DevModeW {
        dm_device_name: [u16; 32],
        dm_spec_version: u16,
        dm_driver_version: u16,
        dm_size: u16,
        dm_driver_extra: u16,
        dm_fields: u32,
        dm_union: [u8; 16],
        dm_color: i16,
        dm_duplex: i16,
        dm_y_resolution: i16,
        dm_tt_option: i16,
        dm_collate: i16,
        dm_form_name: [u16; 32],
        dm_log_pixels: u16,
        dm_bits_per_pel: u32,
        dm_pels_width: u32,
        dm_pels_height: u32,
        dm_display_flags: u32,
        dm_display_frequency: u32,
        dm_icm_method: u32,
        dm_icm_intent: u32,
        dm_media_type: u32,
        dm_dither_type: u32,
        dm_reserved1: u32,
        dm_reserved2: u32,
        dm_panning_width: u32,
        dm_panning_height: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplaySettingsW(device_name: *const u16, mode_num: u32, dev_mode: *mut DevModeW) -> i32;
    }
    const ENUM_CURRENT_SETTINGS: u32 = u32::MAX;
    unsafe {
        let mut dm: DevModeW = std::mem::zeroed();
        dm.dm_size = std::mem::size_of::<DevModeW>() as u16;
        if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) != 0
            && dm.dm_display_frequency >= 30
            && dm.dm_display_frequency <= 500
        {
            dm.dm_display_frequency
        } else {
            60
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morph_spring_overshoots_gently_and_is_framerate_independent() {
        let mut s60 = Spring::new(168.0, SpringPreset::Morph);
        let mut s180 = Spring::new(168.0, SpringPreset::Morph);
        s60.set_target(420.0);
        s180.set_target(420.0);

        let mut max60 = 168.0_f32;
        let mut max180 = 168.0_f32;
        for _ in 0..36 {
            s60.step(1.0 / 60.0, false);
            max60 = max60.max(s60.value);
        }
        for _ in 0..108 {
            s180.step(1.0 / 180.0, false);
            max180 = max180.max(s180.value);
        }
        // Analytical solution produces identical position at t = 0.60s regardless of Hz!
        assert!((s60.value - s180.value).abs() < 0.05, "60Hz={} vs 180Hz={}", s60.value, s180.value);
        assert!(max180 > 420.5 && max180 < 432.0, "expected gentle overshoot, got max={max180}");
        assert!((s180.value - 420.0).abs() < 0.5, "should settle by 600ms, got {}", s180.value);
    }

    #[test]
    fn mid_morph_interrupt_preserves_continuity_without_snap() {
        let mut s = Spring::new(168.0, SpringPreset::Morph);
        s.set_target(420.0);
        for _ in 0..18 {
            s.step(1.0 / 180.0, false); // ~100ms in, mid-expansion
        }
        let before_val = s.value;
        let before_vel = s.velocity;
        assert!(before_val > 200.0 && before_val < 400.0);
        assert!(before_vel > 100.0);

        s.set_target(168.0); // Reverse mid-morph!
        assert_eq!(s.value, before_val);
        assert_eq!(s.velocity, before_vel);
        s.step(1.0 / 180.0, false);
        assert!((s.value - before_val).abs() < 12.0, "reversing must never snap!");
    }

    #[test]
    fn reduced_motion_snaps_instantly_and_content_reveals_at_70_pct() {
        let mut s = Spring::new(168.0, SpringPreset::Morph);
        s.set_target(420.0);
        assert!(!s.step(1.0 / 180.0, true));
        assert_eq!(s.value, 420.0);
        assert_eq!(s.velocity, 0.0);

        assert_eq!(content_reveal_alpha(0.30, false), 0.0);
        assert_eq!(content_reveal_alpha(0.67, false), 0.0);
        let a82 = content_reveal_alpha(0.82, false);
        assert!(a82 > 0.3 && a82 < 0.7, "expected mid cross-fade at 82%, got {a82}");
        assert_eq!(content_reveal_alpha(0.98, false), 1.0);
    }

    #[test]
    fn stagger_total_cascade_stays_within_400ms() {
        // Even with 20 items, total stagger finishes by ~400ms
        assert!(stagger_progress(0.45, 19, 20, 0.04) > 0.98);
        assert!(stagger_progress(0.05, 0, 20, 0.04) > stagger_progress(0.05, 10, 20, 0.04));
    }

    #[test]
    fn telemetry_percentiles_and_over_budget_math() {
        let mut tel = MotionTelemetry::new();
        tel.refresh_hz = 180; // 5.556ms interval, 11.11ms 2x budget
        let t0 = Instant::now();
        tel.notch_ring.last_frame = Some(t0);
        for i in 1..=20 {
            let ms = if i == 20 { 14 } else { 5 };
            let next = t0 + std::time::Duration::from_millis((i - 1) * 5 + ms);
            tel.notch_ring.samples_ms.push_back(ms as f32);
            tel.notch_ring.last_frame = Some(next);
        }
        let rep = tel.report();
        assert_eq!(rep.notch.samples, 20);
        assert_eq!(rep.notch.over_budget_2x, 1);
        assert_eq!(rep.notch.p50_ms, 5.0);
        assert_eq!(rep.notch.max_ms, 14.0);
    }
}
