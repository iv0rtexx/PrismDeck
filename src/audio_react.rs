//! Lightweight, zero-overhead Windows system audio peak meter (`IAudioMeterInformation`).
//!
//! - Uses COM endpoint metering only: zero loopback recording, zero buffer allocations,
//!   zero microphone permissions, and zero new crates in `Cargo.lock`.
//! - Gracefully sleeps at ~5.5 Hz when audio is silent (`< 0.012`), waking to ~33 Hz only
//!   while music/audio is actually playing and the dock or ambient edge pill is visible.

use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};

const SILENCE_GATE: f32 = 0.008;
const BEAT_COOLDOWN_MS: u128 = 140;
const DEVICE_RETRY_SECS: u64 = 2;

#[derive(Debug, Clone, Copy, Default)]
pub struct AudioSnapshot {
    /// Smoothed overall reactive energy `[0.0..1.0]`.
    pub level: f32,
    /// Smoothed left-channel energy `[0.0..1.0]`.
    pub left: f32,
    /// Smoothed right-channel energy `[0.0..1.0]`.
    pub right: f32,
    /// Punchy transient beat bloom `[0.0..1.0]`.
    pub beat: f32,
    /// Stereo tilt `[-1.0..1.0]` (`-1` = left heavy, `+1` = right heavy).
    pub balance: f32,
    /// `true` while audio is actively playing or still decaying to rest.
    pub active: bool,
}

#[derive(Debug)]
pub struct AudioEnvelope {
    pub level: f32,
    pub left: f32,
    pub right: f32,
    pub beat: f32,
    pub balance: f32,
    rolling_peak: f32,
    slow_env: f32,
    fast_env: f32,
    flux_avg: f32,
    prev_norm: f32,
    last_beat: Option<Instant>,
    last_loud: Option<Instant>,
}

impl Default for AudioEnvelope {
    fn default() -> Self {
        Self {
            level: 0.0,
            left: 0.0,
            right: 0.0,
            beat: 0.0,
            balance: 0.0,
            rolling_peak: 0.22,
            slow_env: 0.0,
            fast_env: 0.0,
            flux_avg: 0.02,
            prev_norm: 0.0,
            last_beat: None,
            last_loud: None,
        }
    }
}

impl AudioEnvelope {
    /// Steps the envelope & dual-window onset/flux beat detector from raw stereo peaks (`[0.0..1.0]`).
    /// `sensitivity` (`0.3..=3.0`, default `1.25`) scales both auto-gain responsiveness and beat threshold
    /// so quiet listening and brickwall-compressed Spotify/YouTube tracks both produce crisp beats.
    pub fn step_with_sensitivity(
        &mut self,
        raw_l: f32,
        raw_r: f32,
        dt: f32,
        sensitivity: f32,
        now: Instant,
    ) -> AudioSnapshot {
        let sens = sensitivity.clamp(0.3, 3.0);
        let pl = raw_l.clamp(0.0, 1.0);
        let pr = raw_r.clamp(0.0, 1.0);
        let raw_max = pl.max(pr);

        let is_audible = raw_max >= SILENCE_GATE / sens.max(0.8);
        if is_audible {
            self.last_loud = Some(now);
            if raw_max > self.rolling_peak {
                // Fast peak capture so sudden loud drops don't clip flat.
                self.rolling_peak += (raw_max - self.rolling_peak) * 0.65;
            } else {
                // Adapt smoothly downward for quiet tracks (floor 0.10 so 20% volume still shines).
                let peak_decay = (0.055 + 0.03 * sens) * dt;
                self.rolling_peak = (self.rolling_peak - peak_decay).max(0.10);
            }
        } else {
            self.rolling_peak = (self.rolling_peak - dt * 0.06).max(0.16);
        }

        let gain = (1.0 / self.rolling_peak.max(0.08)) * (0.78 + 0.22 * sens.min(2.0));
        let norm_l = if is_audible {
            (pl * gain).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let norm_r = if is_audible {
            (pr * gain).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let norm = norm_l.max(norm_r);

        // Normalize smoothing coefficients to ~60 Hz so beats feel identical across refresh rates.
        let scale = (dt * 60.0).clamp(0.25, 3.5);
        let attack = (0.48 * scale).clamp(0.0, 1.0);
        let release = (0.10 * scale).clamp(0.0, 1.0);

        let smooth = |cur: f32, target: f32| -> f32 {
            let k = if target > cur { attack } else { release };
            let next = cur + (target - cur) * k;
            if next < 0.004 { 0.0 } else { next }
        };

        self.left = smooth(self.left, norm_l);
        self.right = smooth(self.right, norm_r);
        self.level = smooth(self.level, norm);

        // Gentle stereo balance tracking (avoids twitchy horizontal jumping).
        let target_bal = if self.left + self.right > 0.06 {
            ((self.right - self.left) / (self.left + self.right).max(0.06)).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let bal_k = (0.14 * scale).clamp(0.0, 1.0);
        self.balance += (target_bal - self.balance) * bal_k;

        // Dual-window onset + positive flux beat detector:
        // Works cleanly on BOTH dynamic tracks AND loudness-normalized streaming tracks!
        let flux = (norm - self.prev_norm).max(0.0);
        self.prev_norm = norm;

        let fast_k = (0.36 * scale).clamp(0.0, 1.0);
        let slow_k = (0.042 * scale).clamp(0.0, 1.0);
        let flux_k = (0.08 * scale).clamp(0.0, 1.0);

        let prev_slow = self.slow_env;
        let prev_flux_avg = self.flux_avg;
        self.fast_env += (norm - self.fast_env) * fast_k;
        self.slow_env += (norm - self.slow_env) * slow_k;
        self.flux_avg += (flux - self.flux_avg) * flux_k;

        // Higher sensitivity lowers the required rise & flux jump cleanly.
        let thresh_scale = (1.15 / sens.powf(0.72)).clamp(0.28, 2.2);
        let delta = self.fast_env - prev_slow;
        let delta_hit = delta > (0.075 * thresh_scale) && norm > 0.14;
        let flux_hit = flux > (prev_flux_avg * 1.45 + 0.045 * thresh_scale) && norm > 0.16;

        let cooldown_ok = self
            .last_beat
            .map(|t| now.saturating_duration_since(t).as_millis() >= BEAT_COOLDOWN_MS)
            .unwrap_or(true);

        if is_audible && cooldown_ok && (delta_hit || flux_hit) {
            let punch_d = (delta / (0.22 * thresh_scale).max(0.05)).clamp(0.0, 1.0);
            let punch_f = (flux / (0.26 * thresh_scale).max(0.05)).clamp(0.0, 1.0);
            let strength = (0.48 + 0.52 * punch_d.max(punch_f)).clamp(0.48, 1.0);
            self.beat = self.beat.max(strength);
            self.last_beat = Some(now);
        } else {
            // Smooth musical exponential release (~160 ms half-life) instead of abrupt chop.
            self.beat *= (1.0 - (0.115 * scale).clamp(0.0, 0.85)).max(0.0);
            if self.beat < 0.008 {
                self.beat = 0.0;
            }
        }

        let recently_loud = self
            .last_loud
            .map(|t| now.saturating_duration_since(t) <= Duration::from_millis(1200))
            .unwrap_or(false);
        let active = recently_loud || self.level > 0.008 || self.beat > 0.01;

        AudioSnapshot {
            level: self.level,
            left: self.left,
            right: self.right,
            beat: self.beat,
            balance: self.balance,
            active,
        }
    }

    #[cfg(test)]
    pub fn step(&mut self, raw_l: f32, raw_r: f32, dt: f32, now: Instant) -> AudioSnapshot {
        self.step_with_sensitivity(raw_l, raw_r, dt, 1.25, now)
    }

    /// Resets envelope to exact silence (used when disabled or fully hidden).
    pub fn reset(&mut self) {
        self.level = 0.0;
        self.left = 0.0;
        self.right = 0.0;
        self.beat = 0.0;
        self.balance = 0.0;
        self.slow_env = 0.0;
        self.fast_env = 0.0;
        self.flux_avg = 0.02;
        self.prev_norm = 0.0;
        self.last_loud = None;
    }
}

pub struct AudioReactMonitor {
    com_ready: bool,
    meter: Option<IAudioMeterInformation>,
    last_device_try: Option<Instant>,
    last_poll: Option<Instant>,
    envelope: AudioEnvelope,
    pub snapshot: AudioSnapshot,
}

impl Default for AudioReactMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioReactMonitor {
    pub fn new() -> Self {
        Self {
            com_ready: false,
            meter: None,
            last_device_try: None,
            last_poll: None,
            envelope: AudioEnvelope::default(),
            snapshot: AudioSnapshot::default(),
        }
    }

    pub fn on_disabled_or_hidden(&mut self) {
        self.envelope.reset();
        self.snapshot = AudioSnapshot::default();
        self.last_poll = None;
    }

    /// Releases cached endpoint handle on shutdown (COM interface drops cleanly).
    #[allow(dead_code)]
    pub fn reset_device(&mut self) {
        self.meter = None;
        self.last_device_try = None;
    }

    fn ensure_meter(&mut self, now: Instant) -> bool {
        if self.meter.is_some() {
            return true;
        }
        if let Some(prev) = self.last_device_try {
            if now.saturating_duration_since(prev) < Duration::from_secs(DEVICE_RETRY_SECS) {
                return false;
            }
        }
        self.last_device_try = Some(now);
        unsafe {
            if !self.com_ready {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                self.com_ready = true;
            }
            let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return false;
            };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
                return false;
            };
            let Ok(meter): windows::core::Result<IAudioMeterInformation> =
                device.Activate(CLSCTX_ALL, None)
            else {
                return false;
            };
            self.meter = Some(meter);
            true
        }
    }

    fn read_stereo_peaks(&mut self, now: Instant) -> Option<(f32, f32)> {
        if !self.ensure_meter(now) {
            return None;
        }
        let meter = self.meter.as_ref()?;
        unsafe {
            let mut ch = [0.0_f32; 2];
            if meter.GetChannelsPeakValues(&mut ch).is_ok() {
                return Some((ch[0], ch[1]));
            }
            match meter.GetPeakValue() {
                Ok(v) => Some((v, v)),
                Err(_) => {
                    // Default audio endpoint likely changed (headphones plugged/unplugged).
                    self.meter = None;
                    self.last_device_try = Some(now);
                    None
                }
            }
        }
    }

    /// Polls the system audio peak meter when due.
    /// Returns `Some(next_wait)` while active or monitoring so the caller can schedule
    /// a lazy wake-up (~60 Hz when music plays, ~5.5 Hz when silent -> ~0% CPU/GPU).
    pub fn poll_if_due(&mut self, enabled: bool, sensitivity: f32) -> Option<Duration> {
        self.poll_if_due_rate(enabled, sensitivity, 16, 180)
    }

    /// Polls with custom active/silent intervals (e.g. `33 ms` / `400 ms` for low-GPU EdgePill mode).
    pub fn poll_if_due_rate(
        &mut self,
        enabled: bool,
        sensitivity: f32,
        active_ms: u64,
        silent_ms: u64,
    ) -> Option<Duration> {
        if !enabled {
            self.on_disabled_or_hidden();
            return None;
        }
        let now = Instant::now();
        let interval = if self.snapshot.active {
            Duration::from_millis(active_ms.max(12))
        } else {
            Duration::from_millis(silent_ms.max(100))
        };
        if let Some(prev) = self.last_poll {
            let elapsed = now.saturating_duration_since(prev);
            if elapsed < interval {
                return Some(interval - elapsed);
            }
        }
        let dt = self
            .last_poll
            .map(|p| now.saturating_duration_since(p).as_secs_f32().clamp(0.008, 0.5))
            .unwrap_or(active_ms as f32 / 1000.0);
        self.last_poll = Some(now);

        let (pl, pr) = self.read_stereo_peaks(now).unwrap_or((0.0, 0.0));
        self.snapshot = self
            .envelope
            .step_with_sensitivity(pl, pr, dt, sensitivity, now);

        Some(if self.snapshot.active {
            Duration::from_millis(active_ms.max(12))
        } else {
            Duration::from_millis(silent_ms.max(100))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_envelope_gates_silence_tracks_beats_and_decays_cleanly() {
        let mut env = AudioEnvelope::default();
        let t0 = Instant::now();

        // Silence stays exact zero and inactive
        let s0 = env.step(0.002, 0.001, 0.033, t0);
        assert_eq!(s0.level, 0.0);
        assert_eq!(s0.beat, 0.0);
        assert!(!s0.active);

        // Loud right-skewed kick triggers active + beat + positive stereo balance
        let s1 = env.step(0.25, 0.72, 0.033, t0 + Duration::from_millis(250));
        assert!(s1.active);
        assert!(s1.level > 0.35);
        assert!(s1.beat > 0.3);
        assert!(s1.balance > 0.0);

        // Silence decays back cleanly to inactive zero
        let mut cur = s1;
        for i in 1..60 {
            cur = env.step(
                0.0,
                0.0,
                0.033,
                t0 + Duration::from_millis(250 + i * 40),
            );
        }
        assert_eq!(cur.level, 0.0);
        assert_eq!(cur.beat, 0.0);
        assert!(!cur.active);
    }

    #[test]
    fn compressed_music_subtle_kick_still_triggers_beat_with_sensitivity() {
        let mut env = AudioEnvelope::default();
        let t0 = Instant::now();
        // Warm up steady loudness-normalized bed (~0.24 peak)
        for i in 0..35 {
            env.step_with_sensitivity(0.24, 0.24, 0.016, 1.5, t0 + Duration::from_millis(i * 16));
        }
        // Subtle kick bump (0.24 -> 0.31, only +29% raw)
        let kick = env.step_with_sensitivity(0.31, 0.31, 0.016, 1.5, t0 + Duration::from_millis(600));
        assert!(kick.beat > 0.35, "expected beat on compressed kick, got {}", kick.beat);
    }
}
