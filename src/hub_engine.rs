#![allow(dead_code)]
//! Zero-idle native Windows engine powering PrismDeck's Quick Hub:
//! - Live SMTC media session info (title, artist, album art RGBA, play/pause/prev/next)
//! - Per-app WASAPI volume mixer + master volume/mute
//! - RAM-only Clipboard History (last 24 unique text snippets, auto-wiped on exit)
//! - Drag-and-drop Quick File Shelf (temporary holding tray)
//! - Minimalist Focus Sprint Timer (`25:00` / `15:00` / `5:00`)
//!
//! # Zero-Idle Guarantee
//! Every poll runs strictly while the dock or Quick Hub is open (`is_open && opacity > 0.1`).
//! On `SW_HIDE`, `HubEngine::on_dock_hidden()` stops all active polling immediately.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MAX_CLIPBOARD_ITEMS: usize = 24;
pub const MAX_CLIPBOARD_CHARS: usize = 4000;
pub const MAX_SHELF_ITEMS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HubTab {
    #[default]
    Media,
    Focus,
    Clipboard,
    Shelf,
    Looks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Prev,
    PlayPause,
    Next,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LyricsLine {
    pub time_secs: f32,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct NowPlayingInfo {
    pub active: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub app_name: String,
    pub pos_secs: f32,
    pub dur_secs: f32,
    pub pos_updated_at: Option<Instant>,
    /// Optional decoded RGBA album cover (`width, height, rgba_bytes`).
    pub cover_rgba: Option<(u32, u32, Vec<u8>)>,
    /// Incremented whenever `cover_rgba` changes so the UI updates its GPU texture once.
    pub cover_ver: u64,
    pub session_idx: usize,
    pub session_count: usize,
}

impl NowPlayingInfo {
    /// Returns smoothly interpolated playback position in seconds (zero thread wake needed).
    pub fn current_pos_secs(&self) -> f32 {
        if !self.active {
            return 0.0;
        }
        let extra = if self.playing {
            self.pos_updated_at
                .map(|t| t.elapsed().as_secs_f32().max(0.0))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        let p = (self.pos_secs + extra).max(0.0);
        if self.dur_secs > 0.5 {
            p.min(self.dur_secs)
        } else {
            p
        }
    }
}

/// Parses standard `.lrc` synced lyrics `[mm:ss.xx] line text`.
pub fn parse_lrc(raw: &str) -> Vec<LyricsLine> {
    let mut lines = Vec::new();
    for row in raw.lines() {
        let mut rest = row.trim();
        let mut stamps = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let tag = &rest[1..end];
            if let Some((mm_s, ss_s)) = tag.split_once(':') {
                if let (Ok(mm), Ok(ss)) = (mm_s.trim().parse::<f32>(), ss_s.trim().parse::<f32>()) {
                    if mm >= 0.0 && (0.0..60.0).contains(&ss) {
                        stamps.push(mm * 60.0 + ss);
                    }
                }
            }
            rest = rest[end + 1..].trim_start();
        }
        let text = rest.trim();
        if !text.is_empty() {
            for t in stamps {
                lines.push(LyricsLine {
                    time_secs: t,
                    text: text.to_string(),
                });
            }
        }
    }
    lines.sort_by(|a, b| a.time_secs.partial_cmp(&b.time_secs).unwrap_or(std::cmp::Ordering::Equal));
    lines
}

/// Loads local cached `.lrc` file if present under `%LOCALAPPDATA%\PrismDeck\lyrics\`.
/// Strict offline guarantee: zero network calls; returns `None` if no local `.lrc` exists.
pub fn load_cached_lrc_lyrics(artist: &str, title: &str) -> Option<Vec<LyricsLine>> {
    let path = lyrics_cache_path(artist, title)?;
    let raw = std::fs::read_to_string(path).ok()?;
    let parsed = parse_lrc(&raw);
    if parsed.is_empty() { None } else { Some(parsed) }
}

fn lyrics_cache_path(artist: &str, title: &str) -> Option<PathBuf> {
    if title.trim().is_empty() {
        return None;
    }
    let clean = |s: &str| -> String {
        let mut out = String::new();
        for c in s.chars() {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                out.extend(c.to_lowercase());
            } else if !out.ends_with('_') {
                out.push('_');
            }
        }
        out.trim_matches('_').to_string()
    };
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)?
        .join("PrismDeck")
        .join("lyrics");
    let fname = if artist.trim().is_empty() {
        format!("{}.lrc", clean(title))
    } else {
        format!("{}-{}.lrc", clean(artist), clean(title))
    };
    Some(dir.join(fname))
}

fn clean_media_query(s: &str) -> String {
    let mut out = s.trim().to_string();
    for suffix in [" - YouTube", " - Topic", " (Official Video)", " (Official Audio)", " (Lyrics)", " [Official Video]", " | Lyrics", ".exe"] {
        if out.to_ascii_lowercase().ends_with(&suffix.to_ascii_lowercase()) {
            let new_len = out.len().saturating_sub(suffix.len());
            out.truncate(new_len);
        }
    }
    out.trim().to_string()
}

fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else if *b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[derive(Debug, Clone)]
pub enum LyricsFetchResult {
    Found { lines: Vec<LyricsLine>, source: &'static str },
    NotFound,
}

/// Fetches synced `.lrc` lyrics (falling back to plain lyrics distributed over track duration)
/// from `https://lrclib.net/api/search` using Windows' built-in `System32\curl.exe`
/// (zero new crates, strict HTTPS, `CREATE_NO_WINDOW`, 6s timeout).
/// Caches `.lrc` locally under `%LOCALAPPDATA%\PrismDeck\lyrics\` so each song is fetched once.
pub fn fetch_lrclib_lyrics_cached(artist: &str, title: &str, dur_secs: f32) -> LyricsFetchResult {
    if let Some(local) = load_cached_lrc_lyrics(artist, title) {
        return LyricsFetchResult::Found { lines: local, source: "Local cache" };
    }
    let q_title = clean_media_query(title);
    let q_artist = clean_media_query(artist);
    if q_title.is_empty() {
        return LyricsFetchResult::NotFound;
    }
    let query = if q_artist.is_empty() || q_title.to_ascii_lowercase().contains(&q_artist.to_ascii_lowercase()) {
        q_title.clone()
    } else {
        format!("{q_artist} {q_title}")
    };
    let curl = PathBuf::from(r"C:\Windows\System32\curl.exe");
    if !curl.exists() {
        return LyricsFetchResult::NotFound;
    }
    let url = format!("https://lrclib.net/api/search?q={}", url_encode_query(&query));
    let mut cmd = std::process::Command::new(curl);
    cmd.args(["-s", "--max-time", "6", "-A", "PrismDeck/1.5 (https://github.com/iv0rtexx/PrismDeck)", &url]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let Ok(out) = cmd.output() else {
        return LyricsFetchResult::NotFound;
    };
    if !out.status.success() || out.stdout.is_empty() {
        return LyricsFetchResult::NotFound;
    }
    let Ok(items) = serde_json::from_slice::<Vec<serde_json::Value>>(&out.stdout) else {
        return LyricsFetchResult::NotFound;
    };

    // Prefer first entry with `syncedLyrics`, otherwise fallback to `plainLyrics`.
    let synced_opt = items
        .iter()
        .find_map(|v| v.get("syncedLyrics").and_then(|s| s.as_str()).filter(|s| !s.trim().is_empty()));
    if let Some(raw_lrc) = synced_opt {
        let lines = parse_lrc(raw_lrc);
        if !lines.is_empty() {
            if let Some(cache_p) = lyrics_cache_path(artist, title) {
                if let Some(parent) = cache_p.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(cache_p, raw_lrc);
            }
            return LyricsFetchResult::Found { lines, source: "LRCLIB synced" };
        }
    }

    let plain_opt = items
        .iter()
        .find_map(|v| v.get("plainLyrics").and_then(|s| s.as_str()).filter(|s| !s.trim().is_empty()));
    if let Some(plain) = plain_opt {
        let raw_lines: Vec<&str> = plain.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if !raw_lines.is_empty() {
            let span = if dur_secs > 10.0 { dur_secs } else { (raw_lines.len() as f32) * 3.5 };
            let step = span / (raw_lines.len() as f32);
            let mut lrc_buf = String::new();
            let mut parsed = Vec::with_capacity(raw_lines.len());
            for (i, text) in raw_lines.iter().enumerate() {
                let ts = i as f32 * step;
                let mm = (ts / 60.0).floor() as u32;
                let ss = ts % 60.0;
                lrc_buf.push_str(&format!("[{mm:02}:{ss:05.2}] {text}\n"));
                parsed.push(LyricsLine { time_secs: ts, text: (*text).to_string() });
            }
            if let Some(cache_p) = lyrics_cache_path(artist, title) {
                if let Some(parent) = cache_p.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(cache_p, lrc_buf);
            }
            return LyricsFetchResult::Found { lines: parsed, source: "LRCLIB plain" };
        }
    }

    LyricsFetchResult::NotFound
}

pub fn format_mm_ss(secs: f32) -> String {
    let total = secs.max(0.0).floor() as u32;
    format!("{:02}:{:02}", total / 60, total % 60)
}

#[derive(Debug, Clone)]
pub struct AudioSessionItem {
    pub pid: u32,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    pub peak: f32,
}

#[derive(Debug, Clone)]
pub struct ShelfItem {
    pub path: PathBuf,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct FocusTimer {
    pub duration_secs: u32,
    pub remaining_secs: f32,
    pub running: bool,
    pub sprints_done: u32,
    last_tick: Option<Instant>,
}

impl Default for FocusTimer {
    fn default() -> Self {
        Self {
            duration_secs: 25 * 60,
            remaining_secs: (25 * 60) as f32,
            running: false,
            sprints_done: 0,
            last_tick: None,
        }
    }
}

impl FocusTimer {
    pub fn set_preset_minutes(&mut self, mins: u32) {
        let secs = mins.clamp(1, 180) * 60;
        self.duration_secs = secs;
        self.remaining_secs = secs as f32;
        self.running = false;
        self.last_tick = None;
    }

    pub fn toggle(&mut self) {
        if self.running {
            self.running = false;
            self.last_tick = None;
        } else {
            if self.remaining_secs <= 0.5 {
                self.remaining_secs = self.duration_secs as f32;
            }
            self.running = true;
            self.last_tick = Some(Instant::now());
        }
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.remaining_secs = self.duration_secs as f32;
        self.last_tick = None;
    }

    /// Advances the timer using monotonic `Instant`. Returns `true` when a sprint finishes.
    pub fn tick(&mut self) -> bool {
        if !self.running {
            return false;
        }
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|p| now.saturating_duration_since(p).as_secs_f32().min(2.0))
            .unwrap_or(0.0);
        self.last_tick = Some(now);
        self.remaining_secs = (self.remaining_secs - dt).max(0.0);
        if self.remaining_secs <= 0.01 {
            self.running = false;
            self.last_tick = None;
            self.sprints_done = self.sprints_done.saturating_add(1);
            return true;
        }
        false
    }

    pub fn display_mm_ss(&self) -> String {
        let total = self.remaining_secs.ceil() as u32;
        format!("{:02}:{:02}", total / 60, total % 60)
    }
}

pub struct HubEngine {
    pub open: bool,
    pub tab: HubTab,
    pub anim: f32,
    pub media: NowPlayingInfo,
    pub media_tex: Option<egui::TextureHandle>,
    pub media_tex_ver: u64,
    pub master_vol: f32,
    pub master_muted: bool,
    pub sessions: Vec<AudioSessionItem>,
    pub clipboard: VecDeque<String>,
    pub shelf: Vec<ShelfItem>,
    pub focus: FocusTimer,
    last_clip_seq: u32,
    last_clip_poll: Option<Instant>,
    last_mixer_poll: Option<Instant>,
    smtc_slot: Arc<Mutex<NowPlayingInfo>>,
    smtc_in_flight: Arc<std::sync::atomic::AtomicBool>,
    last_smtc_poll: Option<Instant>,
    cover_ver_counter: Arc<std::sync::atomic::AtomicU64>,
    last_cover_key: Arc<Mutex<String>>,
}

impl Default for HubEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl HubEngine {
    pub fn new() -> Self {
        Self {
            open: false,
            tab: HubTab::Media,
            anim: 0.0,
            media: NowPlayingInfo::default(),
            media_tex: None,
            media_tex_ver: 0,
            master_vol: 1.0,
            master_muted: false,
            sessions: Vec::new(),
            clipboard: VecDeque::new(),
            shelf: Vec::new(),
            focus: FocusTimer::default(),
            last_clip_seq: 0,
            last_clip_poll: None,
            last_mixer_poll: None,
            smtc_slot: Arc::new(Mutex::new(NowPlayingInfo::default())),
            smtc_in_flight: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            last_smtc_poll: None,
            cover_ver_counter: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            last_cover_key: Arc::new(Mutex::new(String::new())),
        }
    }

    pub fn on_dock_hidden(&mut self) {
        self.last_clip_poll = None;
        self.last_mixer_poll = None;
        self.last_smtc_poll = None;
        // Keep focus timer paused-baseline clean on wake (instant tick handles elapsed time accurately)
    }

    /// Lightweight per-frame poll while dock is open.
    /// Clipboard check is a 1-nanosecond sequence integer read; SMTC & WASAPI only run when Hub is open.
    pub fn poll_visible(&mut self, ctx: &egui::Context, dock_open: bool) -> bool {
        let focus_finished = self.focus.tick();
        if !dock_open {
            return focus_finished;
        }

        // Clipboard sequence poll every 600ms while dock is visible (zero overhead if unchanged!)
        let clip_due = self
            .last_clip_poll
            .map(|t| t.elapsed() >= Duration::from_millis(600))
            .unwrap_or(true);
        if clip_due {
            self.last_clip_poll = Some(Instant::now());
            let seq = clipboard_sequence_number();
            if seq != 0 && seq != self.last_clip_seq {
                self.last_clip_seq = seq;
                if let Some(txt) = read_clipboard_text() {
                    let trimmed = txt.trim().to_string();
                    if !trimmed.is_empty() {
                        let capped: String = trimmed.chars().take(MAX_CLIPBOARD_CHARS).collect();
                        self.clipboard.retain(|x| x != &capped);
                        self.clipboard.push_front(capped);
                        while self.clipboard.len() > MAX_CLIPBOARD_ITEMS {
                            self.clipboard.pop_back();
                        }
                    }
                }
            }
        }

        if !self.open {
            return focus_finished;
        }

        // Refresh active media snapshot from background SMTC poll
        if let Ok(g) = self.smtc_slot.lock() {
            self.media = g.clone();
        }
        if self.media.cover_ver != self.media_tex_ver {
            self.media_tex_ver = self.media.cover_ver;
            self.media_tex = self.media.cover_rgba.as_ref().map(|(w, h, rgba)| {
                let img = egui::ColorImage::from_rgba_unmultiplied([*w as usize, *h as usize], rgba);
                ctx.load_texture("prismdeck_smtc_cover", img, egui::TextureOptions::LINEAR)
            });
        }

        if self.tab == HubTab::Media {
            let smtc_due = self
                .last_smtc_poll
                .map(|t| t.elapsed() >= Duration::from_millis(1200))
                .unwrap_or(true);
            if smtc_due && !self.smtc_in_flight.swap(true, std::sync::atomic::Ordering::AcqRel) {
                self.last_smtc_poll = Some(Instant::now());
                let slot = Arc::clone(&self.smtc_slot);
                let busy = Arc::clone(&self.smtc_in_flight);
                let ver_c = Arc::clone(&self.cover_ver_counter);
                let key_slot = Arc::clone(&self.last_cover_key);
                std::thread::Builder::new()
                    .name("prismdeck-smtc".to_string())
                    .spawn(move || {
                        let next = fetch_smtc_now_playing(&ver_c, &key_slot);
                        if let Ok(mut g) = slot.lock() {
                            // Preserve existing cover art if track unchanged
                            let mut merged = next;
                            if merged.cover_rgba.is_none()
                                && merged.title == g.title
                                && merged.artist == g.artist
                                && g.cover_rgba.is_some()
                            {
                                merged.cover_rgba = g.cover_rgba.clone();
                                merged.cover_ver = g.cover_ver;
                            }
                            *g = merged;
                        }
                        busy.store(false, std::sync::atomic::Ordering::Release);
                    })
                    .ok();
            }

            let mix_due = self
                .last_mixer_poll
                .map(|t| t.elapsed() >= Duration::from_millis(260))
                .unwrap_or(true);
            if mix_due {
                self.last_mixer_poll = Some(Instant::now());
                if let Some((vol, muted)) = get_master_volume() {
                    self.master_vol = vol;
                    self.master_muted = muted;
                }
                self.sessions = list_audio_sessions();
            }
        }

        focus_finished
    }

    pub fn add_shelf_path(&mut self, path: PathBuf) {
        if self.shelf.iter().any(|s| s.path == path) {
            return;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        self.shelf.insert(0, ShelfItem { path, name });
        if self.shelf.len() > MAX_SHELF_ITEMS {
            self.shelf.truncate(MAX_SHELF_ITEMS);
        }
    }

    pub fn copy_back(&mut self, text: &str) {
        let _ = write_clipboard_text(text);
        self.last_clip_seq = clipboard_sequence_number();
    }

    pub fn send_media_command(&mut self, cmd: MediaCommand) {
        let slot = Arc::clone(&self.smtc_slot);
        std::thread::Builder::new()
            .name("prismdeck-smtc-cmd".to_string())
            .spawn(move || {
                if !send_smtc_transport(cmd) {
                    send_media_key(cmd);
                }
                if cmd == MediaCommand::PlayPause {
                    if let Ok(mut g) = slot.lock() {
                        g.pos_secs = g.current_pos_secs();
                        g.playing = !g.playing;
                        g.pos_updated_at = Some(Instant::now());
                    }
                }
            })
            .ok();
        self.last_smtc_poll = Some(Instant::now() - Duration::from_millis(950));
    }

    /// Lightweight SMTC-only poll for the top-center Notch Music panel (skips WASAPI session list).
    pub fn poll_smtc_for_notch(&mut self, ctx: &egui::Context, active: bool) {
        if !active {
            return;
        }
        if let Ok(g) = self.smtc_slot.lock() {
            self.media = g.clone();
        }
        if self.media.cover_ver != self.media_tex_ver {
            self.media_tex_ver = self.media.cover_ver;
            self.media_tex = self.media.cover_rgba.as_ref().map(|(w, h, rgba)| {
                let img = egui::ColorImage::from_rgba_unmultiplied([*w as usize, *h as usize], rgba);
                ctx.load_texture("prismdeck_smtc_cover", img, egui::TextureOptions::LINEAR)
            });
        }
        let smtc_due = self
            .last_smtc_poll
            .map(|t| t.elapsed() >= Duration::from_millis(1000))
            .unwrap_or(true);
        if smtc_due && !self.smtc_in_flight.swap(true, std::sync::atomic::Ordering::AcqRel) {
            self.last_smtc_poll = Some(Instant::now());
            let slot = Arc::clone(&self.smtc_slot);
            let busy = Arc::clone(&self.smtc_in_flight);
            let ver_c = Arc::clone(&self.cover_ver_counter);
            let key_slot = Arc::clone(&self.last_cover_key);
            std::thread::Builder::new()
                .name("prismdeck-notch-smtc".to_string())
                .spawn(move || {
                    let next = fetch_smtc_now_playing(&ver_c, &key_slot);
                    if let Ok(mut g) = slot.lock() {
                        let mut merged = next;
                        if merged.cover_rgba.is_none()
                            && merged.title == g.title
                            && merged.artist == g.artist
                            && g.cover_rgba.is_some()
                        {
                            merged.cover_rgba = g.cover_rgba.clone();
                            merged.cover_ver = g.cover_ver;
                        }
                        *g = merged;
                    }
                    busy.store(false, std::sync::atomic::Ordering::Release);
                })
                .ok();
        }
    }
}

// ── Win32 Clipboard (RAM-only read/write, zero disk storage) ─────────────────
fn clipboard_sequence_number() -> u32 {
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

fn read_clipboard_text() -> Option<String> {
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let result = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let mem = windows::Win32::Foundation::HGLOBAL(h.0);
            let ptr = GlobalLock(mem) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < MAX_CLIPBOARD_CHARS && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let s = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(mem);
            Some(s)
        })();
        let _ = CloseClipboard();
        result
    }
}

fn write_clipboard_text(text: &str) -> Result<(), String> {
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_UNICODETEXT: u32 = 13;
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * 2;
    unsafe {
        OpenClipboard(None).map_err(|e| e.to_string())?;
        let res = (|| {
            EmptyClipboard().map_err(|e| e.to_string())?;
            let h = GlobalAlloc(GMEM_MOVEABLE, byte_len).map_err(|e| e.to_string())?;
            let dst = GlobalLock(h) as *mut u16;
            if dst.is_null() {
                return Err("GlobalLock failed".to_string());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = GlobalUnlock(h);
            SetClipboardData(
                CF_UNICODETEXT,
                windows::Win32::Foundation::HANDLE(h.0),
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })();
        let _ = CloseClipboard();
        res
    }
}

// ── Win32 Media Keys (universal across Spotify, Brave, Chrome, VLC, Tidal) ───
pub(crate) fn send_media_key(cmd: MediaCommand) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        keybd_event, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VK_MEDIA_NEXT_TRACK,
        VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
    };
    let vk = match cmd {
        MediaCommand::Prev => VK_MEDIA_PREV_TRACK.0 as u8,
        MediaCommand::PlayPause => VK_MEDIA_PLAY_PAUSE.0 as u8,
        MediaCommand::Next => VK_MEDIA_NEXT_TRACK.0 as u8,
    };
    unsafe {
        keybd_event(vk, 0, KEYEVENTF_EXTENDEDKEY, 0);
        keybd_event(vk, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0);
    }
}

static SELECTED_SESSION_OFFSET: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(0);

/// Cycles which active Windows SMTC audio session the Notch displays & controls (`‹` / `›`).
pub(crate) fn cycle_smtc_session(delta: i32) {
    SELECTED_SESSION_OFFSET.fetch_add(delta, std::sync::atomic::Ordering::AcqRel);
}

fn pick_smtc_session(
    mgr: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,
) -> Option<(
    windows::Media::Control::GlobalSystemMediaTransportControlsSession,
    usize,
    usize,
)> {
    let list = mgr.GetSessions().ok()?;
    let n = list.Size().ok()? as usize;
    if n == 0 {
        return mgr.GetCurrentSession().ok().map(|s| (s, 0, 1));
    }
    let mut sessions = Vec::with_capacity(n);
    for i in 0..n as u32 {
        if let Ok(s) = list.GetAt(i) {
            sessions.push(s);
        }
    }
    if sessions.is_empty() {
        return mgr.GetCurrentSession().ok().map(|s| (s, 0, 1));
    }
    let off = SELECTED_SESSION_OFFSET.load(std::sync::atomic::Ordering::Acquire);
    let len = sessions.len() as i32;
    let idx = off.rem_euclid(len) as usize;
    let total = sessions.len();
    Some((sessions.swap_remove(idx), idx, total))
}

pub(crate) fn send_smtc_transport(cmd: MediaCommand) -> bool {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as SmtcMgr;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let Ok(mgr_op) = SmtcMgr::RequestAsync() else { return false };
    let Ok(mgr) = mgr_op.get() else { return false };
    let Some((session, _, _)) = pick_smtc_session(&mgr) else { return false };
    let op = match cmd {
        MediaCommand::Prev => session.TrySkipPreviousAsync(),
        MediaCommand::PlayPause => session.TryTogglePlayPauseAsync(),
        MediaCommand::Next => session.TrySkipNextAsync(),
    };
    op.ok().and_then(|o| o.get().ok()).unwrap_or(false)
}

/// Seeks the active Windows SMTC media session to `secs` seconds.
pub(crate) fn send_smtc_seek(secs: f32) -> bool {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as SmtcMgr;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let Ok(mgr_op) = SmtcMgr::RequestAsync() else { return false };
    let Ok(mgr) = mgr_op.get() else { return false };
    let Some((session, _, _)) = pick_smtc_session(&mgr) else { return false };
    let ticks = (secs.max(0.0) as f64 * 10_000_000.0).round() as i64;
    session
        .TryChangePlaybackPositionAsync(ticks)
        .ok()
        .and_then(|o| o.get().ok())
        .unwrap_or(false)
}

// ── Native Windows SMTC Now-Playing, Timeline & Album Art ────────────────────
pub(crate) fn fetch_smtc_now_playing(
    ver_counter: &std::sync::atomic::AtomicU64,
    last_cover_key: &Mutex<String>,
) -> NowPlayingInfo {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as SmtcMgr,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlayStatus,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };

    let Ok(mgr_op) = SmtcMgr::RequestAsync() else {
        return NowPlayingInfo::default();
    };
    let Ok(mgr) = mgr_op.get() else {
        return NowPlayingInfo::default();
    };
    let Some((session, session_idx, session_count)) = pick_smtc_session(&mgr) else {
        return NowPlayingInfo::default();
    };

    let app_raw = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let app_name = friendly_app_name(&app_raw);

    let playing = session
        .GetPlaybackInfo()
        .and_then(|p| p.PlaybackStatus())
        .map(|st| st == PlayStatus::Playing)
        .unwrap_or(false);

    let Ok(props_op) = session.TryGetMediaPropertiesAsync() else {
        return NowPlayingInfo {
            active: !app_name.is_empty(),
            playing,
            app_name,
            ..Default::default()
        };
    };
    let Ok(props) = props_op.get() else {
        return NowPlayingInfo::default();
    };
    let title = props
        .Title()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let artist = props
        .Artist()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();

    let key = format!("{app_name}|{title}|{artist}");
    let same_cover = last_cover_key
        .lock()
        .map(|g| *g == key)
        .unwrap_or(false);

    let (cover_rgba, cover_ver) = if !same_cover {
        let decoded = if !title.is_empty() {
            props
                .Thumbnail()
                .ok()
                .and_then(read_smtc_thumbnail_rgba)
                .or_else(|| fetch_itunes_cover_cached(&artist, &title))
        } else {
            None
        };
        if let Ok(mut g) = last_cover_key.lock() {
            *g = key;
        }
        // Always bump `cover_ver` on track/session change — even when `decoded` is None —
        // so the renderer clears the previous song's album art immediately instead of bleeding it!
        let ver = ver_counter.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        (decoded, ver)
    } else {
        (None, ver_counter.load(std::sync::atomic::Ordering::Relaxed))
    };

    let (pos_secs, dur_secs) = session
        .GetTimelineProperties()
        .ok()
        .map(|tl| {
            let p = tl.Position().map(|d| (d.Duration.max(0) as f64) / 10_000_000.0).unwrap_or(0.0);
            let s = tl.StartTime().map(|d| (d.Duration.max(0) as f64) / 10_000_000.0).unwrap_or(0.0);
            let e = tl.EndTime().map(|d| (d.Duration.max(0) as f64) / 10_000_000.0).unwrap_or(0.0);
            let dur = (e - s).max(0.0) as f32;
            let mut pos = (p - s).max(0.0);
            if playing {
                // Compensate for stale SMTC LastUpdatedTime so lyrics never snap backward or drift.
                if let Ok(lut) = tl.LastUpdatedTime() {
                    if let Ok(unix_now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
                        const UNIX_EPOCH_OFFSET_100NS: i64 = 116_444_736_000_000_000;
                        let now_100ns = UNIX_EPOCH_OFFSET_100NS
                            + unix_now.as_secs() as i64 * 10_000_000
                            + (unix_now.subsec_nanos() / 100) as i64;
                        let age_s = (now_100ns - lut.UniversalTime) as f64 / 10_000_000.0;
                        if (0.0..=600.0).contains(&age_s) {
                            pos += age_s;
                        }
                    }
                }
            }
            let pos_f = if dur > 0.5 { (pos as f32).min(dur) } else { pos as f32 };
            (pos_f, dur)
        })
        .unwrap_or((0.0, 0.0));

    NowPlayingInfo {
        active: !title.is_empty() || !artist.is_empty(),
        playing,
        title,
        artist,
        app_name,
        pos_secs,
        dur_secs,
        pos_updated_at: Some(Instant::now()),
        cover_rgba,
        cover_ver,
        session_idx,
        session_count,
    }
}

fn read_smtc_thumbnail_rgba(
    thumb: windows::Storage::Streams::IRandomAccessStreamReference,
) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Storage::Streams::DataReader;
    let stream = thumb.OpenReadAsync().ok()?.get().ok()?;
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let mut bytes = Vec::new();
    let reported_size = stream.Size().unwrap_or(0);
    if reported_size > 0 && reported_size <= 8 * 1024 * 1024 {
        let loaded = reader.LoadAsync(reported_size as u32).ok()?.get().ok()?;
        bytes.resize(loaded as usize, 0);
        if loaded > 0 {
            reader.ReadBytes(&mut bytes).ok()?;
        }
    } else {
        // Fallback chunked read when a player reports Size() == 0
        const CHUNK: u32 = 65_536;
        while bytes.len() < 4 * 1024 * 1024 {
            let Ok(op) = reader.LoadAsync(CHUNK) else { break };
            let Ok(loaded) = op.get() else { break };
            if loaded == 0 {
                break;
            }
            let mut tmp = vec![0u8; loaded as usize];
            if reader.ReadBytes(&mut tmp).is_err() {
                break;
            }
            bytes.extend_from_slice(&tmp);
            if loaded < CHUNK {
                break;
            }
        }
    }
    if bytes.is_empty() {
        return None;
    }
    let img = image::load_from_memory(&bytes).ok()?;
    let resized = img.thumbnail_exact(120, 120).to_rgba8();
    Some((resized.width(), resized.height(), resized.into_raw()))
}

fn cover_cache_path(artist: &str, title: &str) -> Option<PathBuf> {
    if title.trim().is_empty() {
        return None;
    }
    let clean = |s: &str| -> String {
        let mut out = String::new();
        for c in s.chars() {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                out.extend(c.to_lowercase());
            } else if !out.ends_with('_') {
                out.push('_');
            }
        }
        out.trim_matches('_').to_string()
    };
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)?
        .join("PrismDeck")
        .join("covers");
    let fname = if artist.trim().is_empty() {
        format!("{}.jpg", clean(title))
    } else {
        format!("{}-{}.jpg", clean(artist), clean(title))
    };
    Some(dir.join(fname))
}

/// Fetches real HD `256×256` album art from Apple's public iTunes Search API when a player
/// (e.g. `sonora` or web tabs) omits an SMTC thumbnail. Zero new crates, `System32\curl.exe`
/// with `CREATE_NO_WINDOW`, 6s timeout, cached on disk forever per track.
pub fn fetch_itunes_cover_cached(artist: &str, title: &str) -> Option<(u32, u32, Vec<u8>)> {
    if let Some(p) = cover_cache_path(artist, title) {
        if let Ok(bytes) = std::fs::read(&p) {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let r = img.thumbnail_exact(120, 120).to_rgba8();
                return Some((r.width(), r.height(), r.into_raw()));
            }
        }
    }
    let q_title = clean_media_query(title);
    let q_artist = clean_media_query(artist);
    if q_title.is_empty() {
        return None;
    }
    let term = if q_artist.is_empty() {
        q_title
    } else {
        format!("{q_title} {q_artist}")
    };
    let curl = PathBuf::from(r"C:\Windows\System32\curl.exe");
    if !curl.exists() {
        return None;
    }
    let search_url = format!(
        "https://itunes.apple.com/search?term={}&entity=song&limit=1",
        url_encode_query(&term)
    );
    let mut cmd = std::process::Command::new(&curl);
    cmd.args(["-s", "--max-time", "6", "-A", "PrismDeck/1.5", &search_url]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() || out.stdout.is_empty() {
        return None;
    }
    let val = serde_json::from_slice::<serde_json::Value>(&out.stdout).ok()?;
    let art_100 = val
        .get("results")?
        .as_array()?
        .first()?
        .get("artworkUrl100")?
        .as_str()?;
    let art_url = art_100.replace("100x100bb", "256x256bb");
    let mut dl = std::process::Command::new(&curl);
    dl.args(["-sL", "--max-time", "6", "-A", "PrismDeck/1.5", &art_url]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        dl.creation_flags(0x0800_0000);
    }
    let img_out = dl.output().ok()?;
    if !img_out.status.success() || img_out.stdout.len() < 256 {
        return None;
    }
    let img = image::load_from_memory(&img_out.stdout).ok()?;
    if let Some(p) = cover_cache_path(artist, title) {
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(p, &img_out.stdout);
    }
    let r = img.thumbnail_exact(120, 120).to_rgba8();
    Some((r.width(), r.height(), r.into_raw()))
}

fn friendly_app_name(raw: &str) -> String {
    let low = raw.to_ascii_lowercase();
    if low.contains("spotify") {
        "Spotify".into()
    } else if low.contains("youtube") || low.contains("ytmusic") {
        "YouTube Music".into()
    } else if low.contains("brave") {
        "Brave".into()
    } else if low.contains("chrome") {
        "Chrome".into()
    } else if low.contains("msedge") || low.contains("edge") {
        "Edge".into()
    } else if low.contains("firefox") {
        "Firefox".into()
    } else if low.contains("opera") {
        "Opera".into()
    } else if low.contains("vivaldi") {
        "Vivaldi".into()
    } else if low.contains("discord") {
        "Discord".into()
    } else if low.contains("vlc") {
        "VLC".into()
    } else if low.contains("tidal") {
        "TIDAL".into()
    } else if low.contains("deezer") {
        "Deezer".into()
    } else if low.contains("soundcloud") {
        "SoundCloud".into()
    } else if low.contains("apple") || low.contains("itunes") {
        "Apple Music".into()
    } else if low.contains("zunemusic") || low.contains("mediaplayer") {
        "Media Player".into()
    } else if low.contains("foobar") {
        "foobar2000".into()
    } else if low.contains("aimp") {
        "AIMP".into()
    } else if low.contains("mpv") {
        "mpv".into()
    } else {
        let base = raw
            .split('!')
            .next()
            .unwrap_or(raw)
            .split(['\\', '/'])
            .next_back()
            .unwrap_or("")
            .trim();
        let no_exe = if base.to_ascii_lowercase().ends_with(".exe") {
            &base[..base.len() - 4]
        } else {
            base
        };
        let cleaned = no_exe.split('.').next().unwrap_or(no_exe).trim();
        if cleaned.is_empty() || cleaned.eq_ignore_ascii_case("exe") {
            String::new()
        } else {
            cleaned.to_string()
        }
    }
}

// ── Native WASAPI Master + Per-App Volume Mixer ──────────────────────────────
pub fn get_master_volume() -> Option<(f32, bool)> {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        let vol: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
        let lvl = vol.GetMasterVolumeLevelScalar().ok()?.clamp(0.0, 1.0);
        let muted = vol.GetMute().ok()?.as_bool();
        Some((lvl, muted))
    }
}

pub fn set_master_volume(scalar: f32) {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return; };
        let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eMultimedia) else { return; };
        let Ok(vol) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else { return; };
        let _ = vol.SetMasterVolumeLevelScalar(scalar.clamp(0.0, 1.0), std::ptr::null());
    }
}

pub fn set_master_mute(muted: bool) {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return; };
        let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eMultimedia) else { return; };
        let Ok(vol) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else { return; };
        let _ = vol.SetMute(muted, std::ptr::null());
    }
}

fn process_name_for_pid(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        let stem = std::path::Path::new(&full)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App")
            .to_string();
        Some(stem)
    }
}

pub fn list_audio_sessions() -> Vec<AudioSessionItem> {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{
        eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    let mut out = Vec::new();
    let mut seen_pids = std::collections::HashSet::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return out; };
        let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eMultimedia) else { return out; };
        let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return out; };
        let Ok(list) = mgr.GetSessionEnumerator() else { return out; };
        let Ok(count) = list.GetCount() else { return out; };
        for i in 0..count {
            let Ok(ctrl) = list.GetSession(i) else { continue; };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else { continue; };
            let Ok(pid) = ctrl2.GetProcessId() else { continue; };
            if pid == 0 || !seen_pids.insert(pid) {
                continue;
            }
            let Ok(sv) = ctrl.cast::<ISimpleAudioVolume>() else { continue; };
            let volume = sv.GetMasterVolume().unwrap_or(1.0).clamp(0.0, 1.0);
            let muted = sv.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let peak = ctrl
                .cast::<IAudioMeterInformation>()
                .ok()
                .and_then(|m| m.GetPeakValue().ok())
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
            let name = process_name_for_pid(pid).unwrap_or_else(|| format!("App {pid}"));
            out.push(AudioSessionItem {
                pid,
                name,
                volume,
                muted,
                peak,
            });
            if out.len() >= 12 {
                break;
            }
        }
    }
    out.sort_by(|a, b| b.peak.total_cmp(&a.peak).then_with(|| a.name.cmp(&b.name)));
    out
}

pub fn set_session_volume(target_pid: u32, scalar: f32, mute_override: Option<bool>) {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::{
        eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return; };
        let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eMultimedia) else { return; };
        let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return; };
        let Ok(list) = mgr.GetSessionEnumerator() else { return; };
        let Ok(count) = list.GetCount() else { return; };
        for i in 0..count {
            let Ok(ctrl) = list.GetSession(i) else { continue; };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else { continue; };
            if ctrl2.GetProcessId().ok() != Some(target_pid) {
                continue;
            }
            if let Ok(sv) = ctrl.cast::<ISimpleAudioVolume>() {
                if let Some(m) = mute_override {
                    let _ = sv.SetMute(m, std::ptr::null());
                } else {
                    let _ = sv.SetMasterVolume(scalar.clamp(0.0, 1.0), std::ptr::null());
                }
            }
        }
    }
}

/// Opens a built-in Windows Settings URI (`ms-settings:sound`, `ms-settings:nightlight`, etc.).
pub fn open_windows_uri(uri: &str) {
    let _ = std::process::Command::new("explorer.exe").arg(uri).spawn();
}

pub fn lock_workstation() {
    #[link(name = "user32")]
    extern "system" {
        fn LockWorkStation() -> i32;
    }
    unsafe {
        let _ = LockWorkStation();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_timer_presets_and_formatting_work() {
        let mut t = FocusTimer::default();
        assert_eq!(t.display_mm_ss(), "25:00");
        t.set_preset_minutes(5);
        assert_eq!(t.display_mm_ss(), "05:00");
        t.toggle();
        assert!(t.running);
        t.reset();
        assert!(!t.running);
        assert_eq!(t.display_mm_ss(), "05:00");
    }

    #[test]
    fn friendly_app_names_are_human() {
        assert_eq!(friendly_app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(friendly_app_name("Brave.Browser"), "Brave");
        assert_eq!(friendly_app_name("Discord"), "Discord");
        assert_eq!(friendly_app_name("YouTubeMusic.exe"), "YouTube Music");
        assert_eq!(friendly_app_name("SomePlayer.exe"), "SomePlayer");
        assert_eq!(friendly_app_name("app.exe"), "app");
        assert_eq!(friendly_app_name(".exe"), "");
    }

    #[test]
    fn parses_synced_lrc_lyrics_and_formats_mm_ss() {
        let sample = "[00:12.50] First line\n[01:02.00][00:05.00] Chorus\n";
        let lines = parse_lrc(sample);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "Chorus");
        assert!((lines[0].time_secs - 5.0).abs() < 0.01);
        assert_eq!(lines[1].text, "First line");
        assert_eq!(lines[2].text, "Chorus");
        assert_eq!(format_mm_ss(62.4), "01:02");
    }

    #[test]
    fn jpeg_decoder_enabled_for_album_art() {
        assert!(
            image::ImageFormat::Jpeg.can_read(),
            "image crate must have the 'jpeg' feature enabled so SMTC/iTunes album art decodes"
        );
    }
}
