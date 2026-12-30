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

const SILENCE_GATE: f32 = 0.012;
const BEAT_COOLDOWN_MS: u128 = 175;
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
    energy_avg: f32,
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
            rolling_peak: 0.35,
            energy_avg: 0.0,
            last_beat: None,
            last_loud: None,
        }
    }
}

impl AudioEnvelope {
    /// Steps the envelope filter from raw stereo peak samples (`[0.0..1.0]`).
    pub fn step(&mut self, raw_l: f32, raw_r: f32, dt: f32, now: Instant) -> AudioSnapshot {
        let pl = raw_l.clamp(0.0, 1.0);
        let pr = raw_r.clamp(0.0, 1.0);
        let raw_max = pl.max(pr);

        let is_audible = raw_max >= SILENCE_GATE;
        if is_audible {
            self.last_loud = Some(now);
            if raw_max > self.rolling_peak {
                self.rolling_peak = raw_max;
            } else {
                // Slow auto-gain decay so quiet and loud tracks both look expressive.
                self.rolling_peak = (self.rolling_peak - dt * 0.045).max(0.28);
            }
        } else {
            self.rolling_peak = (self.rolling_peak - dt * 0.06).max(0.32);
        }

        let gain = 1.0 / self.rolling_peak.max(0.25);
        let norm_l = if is_audible { (pl * gain).clamp(0.0, 1.0) } else { 0.0 };
        let norm_r = if is_audible { (pr * gain).clamp(0.0, 1.0) } else { 0.0 };
        let norm = norm_l.max(norm_r);

        // Fast attack / silky exponential release normalized to ~30 Hz step.
        let scale = (dt * 30.0).clamp(0.25, 2.5);
        let attack = (0.58 * scale).clamp(0.0, 1.0);
        let release = (0.14 * scale).clamp(0.0, 1.0);

        let smooth = |cur: f32, target: f32| -> f32 {
            let k = if target > cur { attack } else { release };
            let next = cur + (target - cur) * k;
            if next < 0.004 { 0.0 } else { next }
        };

        self.left = smooth(self.left, norm_l);
        self.right = smooth(self.right, norm_r);
        self.level = smooth(self.level, norm);

        // Stereo balance gently shifts the light crest left/right.
        let target_bal = if self.left + self.right > 0.05 {
            ((self.right - self.left) / (self.left + self.right).max(0.05)).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let bal_k = (0.28 * scale).clamp(0.0, 1.0);
        self.balance += (target_bal - self.balance) * bal_k;

        // Beat transient detector with cooldown.
        let cooldown_ok = self
            .last_beat
            .map(|t| now.saturating_duration_since(t).as_millis() >= BEAT_COOLDOWN_MS)
            .unwrap_or(true);
        if is_audible && cooldown_ok && norm > 0.28 && norm > self.energy_avg * 1.32 + 0.08 {
            self.beat = (norm * 1.15).clamp(0.35, 1.0);
            self.last_beat = Some(now);
        } else {
            self.beat *= (1.0 - (0.16 * scale).clamp(0.0, 0.9)).max(0.0);
            if self.beat < 0.006 {
                self.beat = 0.0;
            }
        }
        let avg_k = (0.09 * scale).clamp(0.0, 1.0);
        self.energy_avg += (norm - self.energy_avg) * avg_k;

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

    /// Resets envelope to exact silence (used when disabled or fully hidden).
    pub fn reset(&mut self) {
        self.level = 0.0;
        self.left = 0.0;
        self.right = 0.0;
        self.beat = 0.0;
        self.balance = 0.0;
        self.energy_avg = 0.0;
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
    /// a lazy wake-up (~33 Hz when music plays, ~5.5 Hz when silent -> ~0% CPU/GPU).
    pub fn poll_if_due(&mut self, enabled: bool) -> Option<Duration> {
        if !enabled {
            self.on_disabled_or_hidden();
            return None;
        }
        let now = Instant::now();
        let interval = if self.snapshot.active {
            Duration::from_millis(30)
        } else {
            Duration::from_millis(180)
        };
        if let Some(prev) = self.last_poll {
            let elapsed = now.saturating_duration_since(prev);
            if elapsed < interval {
                return Some(interval - elapsed);
            }
        }
        let dt = self
            .last_poll
            .map(|p| now.saturating_duration_since(p).as_secs_f32().clamp(0.01, 0.25))
            .unwrap_or(0.033);
        self.last_poll = Some(now);

        let (pl, pr) = self.read_stereo_peaks(now).unwrap_or((0.0, 0.0));
        self.snapshot = self.envelope.step(pl, pr, dt, now);

        Some(if self.snapshot.active {
            Duration::from_millis(30)
        } else {
            Duration::from_millis(180)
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
}
