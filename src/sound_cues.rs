//! Pure-Rust procedural sound cues for PrismDeck (zero external `.wav` files, zero extra crates).
//!
//! Off by default. When enabled, synthesizes tiny in-memory 16-bit mono PCM WAV buffers
//! (`22050 Hz`, `24–95 ms`) with smooth Hanning/exponential envelopes and plays them
//! asynchronously via `winmm.dll!PlaySoundW` loaded strictly from System32.

use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SoundPack {
    #[default]
    Glass,
    Soft,
    Arcade,
}

#[allow(dead_code)]
impl SoundPack {
    pub const ALL: [SoundPack; 3] = [SoundPack::Glass, SoundPack::Soft, SoundPack::Arcade];

    pub fn label(self, lang: crate::i18n::Language) -> String {
        use crate::i18n::tr;
        match self {
            SoundPack::Glass => tr(lang, "Crystal Glass", "زجاج كريستالي"),
            SoundPack::Soft => tr(lang, "Soft Tap", "نقرة ناعمة"),
            SoundPack::Arcade => tr(lang, "Prism Arcade", "أركيد"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundCue {
    Hover,
    Launch,
    Open,
    Close,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundCueConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_sound_volume")]
    pub volume: f32,
    #[serde(default)]
    pub pack: SoundPack,
}

fn default_sound_volume() -> f32 {
    0.35
}

impl Default for SoundCueConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            volume: default_sound_volume(),
            pack: SoundPack::Glass,
        }
    }
}

impl SoundCueConfig {
    pub fn clamp_safe(&mut self) {
        if !self.volume.is_finite() {
            self.volume = default_sound_volume();
        }
        self.volume = self.volume.clamp(0.0, 1.0);
    }
}

/// Synthesizes a valid 16-bit mono PCM RIFF/WAVE byte buffer for `(pack, cue, volume)`.
pub fn synthesize_cue_wav(pack: SoundPack, cue: SoundCue, volume: f32) -> Vec<u8> {
    let vol = if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        0.0
    };
    const SR: u32 = 22_050;
    let (dur_ms, f0, f1, harm): (u32, f32, f32, f32) = match (pack, cue) {
        (SoundPack::Glass, SoundCue::Hover) => (26, 980.0, 1180.0, 0.28),
        (SoundPack::Glass, SoundCue::Launch) => (88, 660.0, 1320.0, 0.35),
        (SoundPack::Glass, SoundCue::Open) => (64, 520.0, 880.0, 0.25),
        (SoundPack::Glass, SoundCue::Close) => (54, 720.0, 420.0, 0.20),
        (SoundPack::Soft, SoundCue::Hover) => (22, 420.0, 460.0, 0.08),
        (SoundPack::Soft, SoundCue::Launch) => (68, 360.0, 540.0, 0.14),
        (SoundPack::Soft, SoundCue::Open) => (52, 300.0, 440.0, 0.10),
        (SoundPack::Soft, SoundCue::Close) => (48, 420.0, 260.0, 0.08),
        (SoundPack::Arcade, SoundCue::Hover) => (24, 740.0, 920.0, 0.45),
        (SoundPack::Arcade, SoundCue::Launch) => (92, 523.25, 1046.5, 0.50),
        (SoundPack::Arcade, SoundCue::Open) => (60, 440.0, 659.25, 0.40),
        (SoundPack::Arcade, SoundCue::Close) => (58, 659.25, 392.0, 0.35),
    };

    let num_samples = ((SR * dur_ms) / 1000).max(64) as usize;
    let data_bytes = (num_samples * 2) as u32;
    let riff_size = 36 + data_bytes;

    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&riff_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    buf.extend_from_slice(&1u16.to_le_bytes()); // mono
    buf.extend_from_slice(&SR.to_le_bytes());
    buf.extend_from_slice(&(SR * 2).to_le_bytes()); // byte rate
    buf.extend_from_slice(&2u16.to_le_bytes()); // block align
    buf.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());

    let mut phase = 0.0_f32;
    let max_amp = 0.24 * vol;
    for i in 0..num_samples {
        let u = i as f32 / num_samples as f32;
        let freq = f0 + (f1 - f0) * u;
        phase += std::f32::consts::TAU * freq / SR as f32;
        let attack = (u * 14.0).clamp(0.0, 1.0);
        let decay = (-u * 4.8).exp() * (1.0 - u).clamp(0.0, 1.0).sqrt();
        let env = attack * decay;
        let wave = phase.sin() + harm * (phase * 2.0).sin();
        let s = (wave * env * max_amp * 32767.0).clamp(-32767.0, 32767.0) as i16;
        buf.extend_from_slice(&s.to_le_bytes());
    }
    buf
}

static ACTIVE_WAV_BUF: OnceLock<Mutex<Vec<u8>>> = OnceLock::new();

/// Plays a subtle sound cue asynchronously if enabled and volume > 0.
pub fn play_cue_if_enabled(cfg: &SoundCueConfig, cue: SoundCue) {
    if !cfg.enabled || cfg.volume <= 0.01 {
        return;
    }
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::GetProcAddress;

    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;

    type FarProc = unsafe extern "system" fn() -> isize;
    type PlaySoundFn = unsafe extern "system" fn(*const u8, isize, u32) -> i32;

    let Some(lib) = crate::win_utils::load_system_library(w!("winmm.dll")) else {
        return;
    };
    let Some(proc) = (unsafe { GetProcAddress(lib, s!("PlaySoundW")) }) else {
        return;
    };
    let play_sound: PlaySoundFn = unsafe { std::mem::transmute::<FarProc, PlaySoundFn>(proc) };

    let wav = synthesize_cue_wav(cfg.pack, cue, cfg.volume);
    let slot = ACTIVE_WAV_BUF.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = slot.lock() {
        // Stop any in-flight buffer before replacing the backing Vec so PlaySoundW never reads freed memory.
        unsafe {
            let _ = play_sound(std::ptr::null(), 0, 0);
        }
        *guard = wav;
        unsafe {
            let _ = play_sound(guard.as_ptr(), 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_defaults_are_off_and_clamped() {
        let mut cfg = SoundCueConfig::default();
        assert!(!cfg.enabled);
        assert!((cfg.volume - 0.35).abs() < 0.01);
        cfg.volume = f32::NAN;
        cfg.clamp_safe();
        assert!((cfg.volume - 0.35).abs() < 0.01);
        cfg.volume = 9.0;
        cfg.clamp_safe();
        assert_eq!(cfg.volume, 1.0);
    }

    #[test]
    fn synthesized_wav_headers_and_volume_scaling_are_valid() {
        let wav = synthesize_cue_wav(SoundPack::Glass, SoundCue::Launch, 0.5);
        assert!(wav.len() > 100);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");

        let silent = synthesize_cue_wav(SoundPack::Soft, SoundCue::Hover, 0.0);
        assert!(silent[44..].iter().all(|&b| b == 0));
    }
}
