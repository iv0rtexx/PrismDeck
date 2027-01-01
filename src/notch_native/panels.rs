//! Phase C backend helpers for the native Direct2D Notch:
//! - **Call:** Live voice channel detection (Discord window title + active WASAPI capture meter),
//!   ALL-endpoint real WASAPI Mic Mute/Unmute + Output Deafen/Undeafen, smart Discord focus/launch
//!   (never hijacked by Discord PTB when stable Discord is running!)
//! - **Files:** Drag-and-drop Shelf (`WM_DROPFILES`) + Win32 file picker + Explorer reveal + clipboard peek
//! - **Clips:** Local-only scanner for Screenshots & Captures with real WIC image thumbnails

use crate::notch_native::imaging::decode_image_pbgra;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eRender, EDataFlow, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, SetForegroundWindow,
    ShowWindow, SW_RESTORE, SW_SHOWNORMAL,
};

#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct CallStatus {
    pub active_app: Option<String>,
    pub channel_label: String,
    pub detail: String,
    pub in_voice: bool,
    pub mic_muted: bool,
    pub deafened: bool,
    pub mic_peak: f32,
    pub has_mic: bool,
}

#[derive(Clone, Debug)]
pub struct ShelfEntry {
    pub path: PathBuf,
    pub name: String,
    pub size_label: String,
    pub is_image: bool,
}

impl ShelfEntry {
    pub fn from_path(path: PathBuf) -> Option<Self> {
        let meta = std::fs::metadata(&path).ok()?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let is_image = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif");
        let size_label = if meta.is_dir() {
            "Folder".to_string()
        } else {
            format_file_size(meta.len())
        };
        Some(Self { path, name, size_label, is_image })
    }
}

#[derive(Clone, Debug)]
pub struct ClipCard {
    pub path: PathBuf,
    pub name: String,
    pub meta_label: String,
    pub is_video: bool,
    pub thumb_pbgra: Option<(u32, u32, Vec<u8>)>,
    pub thumb_id: u64,
}

pub fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn format_age(modified: SystemTime) -> String {
    let secs = modified.elapsed().map(|d| d.as_secs()).unwrap_or(0);
    if secs < 60 {
        "Just now".into()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86_400)
    }
}

fn read_flow_mute(flow: EDataFlow) -> Option<bool> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en
            .GetDefaultAudioEndpoint(flow, eConsole)
            .or_else(|_| en.GetDefaultAudioEndpoint(flow, eCommunications))
            .ok()?;
        let vol: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
        vol.GetMute().ok().map(|b| b.as_bool())
    }
}

/// Sets mute across BOTH default roles (`eConsole` + `eCommunications`) AND every active endpoint
/// for `flow`, fixing cases where Discord uses a different default mic than Windows Communications!
fn set_flow_mute_all(flow: EDataFlow, muted: bool) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(en): Result<IMMDeviceEnumerator, _> = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return false;
        };
        let mut touched = false;
        // 1. Default Console + Communications endpoints
        for role in [eConsole, eCommunications] {
            if let Ok(dev) = en.GetDefaultAudioEndpoint(flow, role) {
                if let Ok(vol) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    if vol.SetMute(muted, std::ptr::null()).is_ok() {
                        touched = true;
                    }
                }
            }
        }
        // 2. All active capture devices (ensures USB headset/mic used by Discord ALWAYS toggles!)
        if flow == eCapture {
            if let Ok(col) = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) {
                let count = col.GetCount().unwrap_or(0);
                for i in 0..count {
                    if let Ok(dev) = col.Item(i) {
                        if let Ok(vol) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                            if vol.SetMute(muted, std::ptr::null()).is_ok() {
                                touched = true;
                            }
                        }
                    }
                }
            }
        }
        touched
    }
}

pub fn get_mic_muted() -> Option<bool> {
    read_flow_mute(eCapture)
}

pub fn set_mic_muted(muted: bool) -> bool {
    set_flow_mute_all(eCapture, muted)
}

pub fn get_output_muted() -> Option<bool> {
    read_flow_mute(eRender)
}

pub fn set_output_muted(muted: bool) -> bool {
    set_flow_mute_all(eRender, muted)
}

/// Reads real-time microphone peak level (`0.0..=1.0`) so your speaking ring reacts to your voice!
pub fn read_mic_peak() -> f32 {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(en): Result<IMMDeviceEnumerator, _> = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return 0.0;
        };
        let Ok(dev) = en
            .GetDefaultAudioEndpoint(eCapture, eConsole)
            .or_else(|_| en.GetDefaultAudioEndpoint(eCapture, eCommunications))
        else {
            return 0.0;
        };
        let Ok(meter): Result<IAudioMeterInformation, _> = dev.Activate(CLSCTX_ALL, None) else {
            return 0.0;
        };
        meter.GetPeakValue().unwrap_or(0.0).clamp(0.0, 1.0)
    }
}

/// Detects whether Discord (or another voice app) is actively capturing the microphone right now.
fn detect_active_capture_voice_app() -> Option<String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en
            .GetDefaultAudioEndpoint(eCapture, eConsole)
            .or_else(|_| en.GetDefaultAudioEndpoint(eCapture, eCommunications))
            .ok()?;
        let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None).ok()?;
        let list = mgr.GetSessionEnumerator().ok()?;
        let count = list.GetCount().unwrap_or(0);
        for i in 0..count {
            let Ok(ctrl) = list.GetSession(i) else { continue };
            let state = ctrl.GetState().map(|s| s.0).unwrap_or(0);
            if state != 1 {
                // 1 == AudioSessionStateActive
                continue;
            }
            let Ok(c2): Result<IAudioSessionControl2, _> = ctrl.cast() else { continue };
            let pid = c2.GetProcessId().unwrap_or(0);
            if pid == 0 {
                continue;
            }
            let exe = crate::win_utils::process_exe_name_by_pid(pid).unwrap_or_default();
            if exe.contains("discord") {
                return Some("Discord".into());
            } else if exe.contains("teams") {
                return Some("Teams".into());
            } else if exe.contains("zoom") {
                return Some("Zoom".into());
            } else if exe.contains("slack") {
                return Some("Slack".into());
            }
        }
        None
    }
}

struct DiscordSearch {
    stable: Option<HWND>,
    other: Option<HWND>,
    stable_title: String,
    other_title: String,
}

unsafe extern "system" fn enum_discord_win(hwnd: HWND, lp: LPARAM) -> BOOL {
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return BOOL(1);
    }
    let exe = crate::win_utils::process_exe_name_by_pid(pid).unwrap_or_default();
    if !exe.contains("discord") {
        return BOOL(1);
    }
    let mut buf = [0u16; 256];
    let len = GetWindowTextW(hwnd, &mut buf);
    let title = String::from_utf16_lossy(&buf[..len as usize]).trim().to_string();
    if title.is_empty() {
        return BOOL(1);
    }
    let st = &mut *(lp.0 as *mut DiscordSearch);
    if exe == "discord.exe" {
        if st.stable.is_none() || title.contains("Discord") {
            st.stable = Some(hwnd);
            st.stable_title = title;
        }
    } else if st.other.is_none() {
        st.other = Some(hwnd);
        st.other_title = title;
    }
    BOOL(1)
}

fn find_running_discord_window() -> Option<(HWND, String, bool)> {
    let mut st = DiscordSearch {
        stable: None,
        other: None,
        stable_title: String::new(),
        other_title: String::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_discord_win), LPARAM(&mut st as *mut _ as isize));
    }
    if let Some(hw) = st.stable {
        Some((hw, st.stable_title, true))
    } else {
        st.other.map(|hw| (hw, st.other_title, false))
    }
}

/// Focuses the user's ACTUAL running Discord window (prefers stable `Discord.exe` over PTB!).
/// Only launches stable Discord `Update.exe --processStart Discord.exe` if not already running.
pub fn focus_or_launch_discord() {
    if let Some((hwnd, _title, _stable)) = find_running_discord_window() {
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SW_SHOW};
            let cmd = if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW };
            let _ = ShowWindow(hwnd, cmd);
            let _ = SetForegroundWindow(hwnd);
        }
        return;
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let update = local.join("Discord").join("Update.exe");
        if update.exists() {
            let mut cmd = std::process::Command::new(&update);
            cmd.args(["--processStart", "Discord.exe"]);
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            if cmd.spawn().is_ok() {
                return;
            }
        }
    }
    launch_uri("discord://");
}

pub fn parse_discord_channel_label(title: &str) -> String {
    let clean = title
        .trim_end_matches(" - Discord")
        .trim_end_matches(" - Discord PTB")
        .trim_end_matches(" - Discord Canary")
        .trim();
    if clean.is_empty() || clean.eq_ignore_ascii_case("discord") {
        String::new()
    } else {
        clean.to_string()
    }
}

pub fn poll_call_status() -> CallStatus {
    let (mic_muted, has_mic) = match get_mic_muted() {
        Some(m) => (m, true),
        None => (false, false),
    };
    let deafened = get_output_muted().unwrap_or(false);
    let mic_peak = if !mic_muted && has_mic { read_mic_peak() } else { 0.0 };

    let voice_capture = detect_active_capture_voice_app();
    let dc_win = find_running_discord_window();
    let in_voice = voice_capture.is_some();

    let (active_app, channel_label, detail) = if let Some(ref app) = voice_capture {
        let ch = dc_win
            .as_ref()
            .map(|(_, t, _)| parse_discord_channel_label(t))
            .unwrap_or_default();
        let d = if mic_muted {
            "Mic muted · in call".to_string()
        } else if deafened {
            "Deafened · in call".to_string()
        } else {
            "Connected · live mic active".to_string()
        };
        (Some(app.clone()), ch, d)
    } else if let Some((_, title, is_stable)) = dc_win {
        let ch = parse_discord_channel_label(&title);
        let app_lbl = if is_stable { "Discord" } else { "Discord PTB" };
        (Some(app_lbl.into()), ch, "Open · not in a voice call".to_string())
    } else {
        (None, String::new(), "No voice app active".to_string())
    };

    CallStatus {
        active_app,
        channel_label,
        detail,
        in_voice,
        mic_muted,
        deafened,
        mic_peak,
        has_mic,
    }
}

pub fn open_path(path: &Path) {
    let wide: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

pub fn reveal_in_explorer(path: &Path) {
    let arg: Vec<u16> = format!("/select,\"{}\"", path.to_string_lossy())
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            w!("open"),
            w!("explorer.exe"),
            PCWSTR(arg.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
    }
}

pub fn launch_uri(uri: &str) {
    let wide: Vec<u16> = uri.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

pub fn open_captures_folder() {
    if let Some(dir) = captures_dirs().into_iter().find(|p| p.exists()) {
        open_path(&dir);
    }
}

fn captures_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        dirs.push(home.join("Videos").join("Captures"));
        dirs.push(home.join("Pictures").join("Screenshots"));
        dirs.push(home.join("Videos"));
    }
    dirs
}

/// Scans local Windows Captures & Screenshots folders (100% offline, zero cloud upload).
pub fn scan_local_clips(limit: usize, next_thumb_id: &mut u64) -> Vec<ClipCard> {
    let mut found: Vec<(SystemTime, PathBuf, u64, bool)> = Vec::new();
    for dir in captures_dirs() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for ent in rd.flatten() {
            let p = ent.path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let is_video = matches!(ext.as_str(), "mp4" | "mkv" | "mov" | "webm");
            let is_img = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp");
            if !is_video && !is_img {
                continue;
            }
            let Ok(meta) = ent.metadata() else { continue };
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            found.push((mtime, p, meta.len(), is_video));
        }
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    found.truncate(limit);

    let mut cards = Vec::with_capacity(found.len());
    for (mtime, path, len, is_video) in found {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "Capture".into());
        let meta_label = format!("{} · {}", format_age(mtime), format_file_size(len));
        let thumb_pbgra = if !is_video {
            std::fs::read(&path)
                .ok()
                .and_then(|bytes| decode_image_pbgra(&bytes, 144))
        } else {
            None
        };
        *next_thumb_id = next_thumb_id.wrapping_add(1).max(1);
        cards.push(ClipCard {
            path,
            name,
            meta_label,
            is_video,
            thumb_pbgra,
            thumb_id: *next_thumb_id,
        });
    }
    cards
}

/// Reads plain Unicode text from the Windows clipboard once (RAM-only peek).
pub fn read_clipboard_preview() -> Option<String> {
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        let mut out = None;
        if let Ok(h) = GetClipboardData(CF_UNICODETEXT) {
            let hmem = windows::Win32::Foundation::HGLOBAL(h.0);
            let ptr = GlobalLock(hmem) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while len < 512 && *ptr.add(len) != 0 {
                    len += 1;
                }
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                let trimmed = s.lines().next().unwrap_or("").trim().to_string();
                if !trimmed.is_empty() {
                    out = Some(trimmed);
                }
                let _ = GlobalUnlock(hmem);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

/// Opens a native Win32 multi-file picker dialog for the Notch Shelf.
pub fn pick_files_dialog() -> Vec<PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OPENFILENAMEW,
    };
    let mut buf = vec![0u16; 8192];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_ALLOWMULTISELECT,
        ..Default::default()
    };
    let ok = unsafe { GetOpenFileNameW(&mut ofn).as_bool() };
    if !ok {
        return Vec::new();
    }
    let parts: Vec<String> = buf
        .split(|&c| c == 0)
        .take_while(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    if parts.len() == 1 {
        vec![PathBuf::from(&parts[0])]
    } else if parts.len() > 1 {
        let dir = PathBuf::from(&parts[0]);
        parts[1..].iter().map(|f| dir.join(f)).collect()
    } else {
        Vec::new()
    }
}

/// Helper to read dropped file paths from a Win32 `WM_DROPFILES` `HDROP`.
pub unsafe fn extract_dropped_files(hdrop_raw: usize) -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
    let hdrop = HDROP(hdrop_raw as *mut core::ffi::c_void);
    let count = DragQueryFileW(hdrop, u32::MAX, None);
    let mut out = Vec::with_capacity(count as usize);
    let mut buf = vec![0u16; 1024];
    for i in 0..count {
        let len = DragQueryFileW(hdrop, i, Some(&mut buf));
        if len > 0 {
            let s = String::from_utf16_lossy(&buf[..len as usize]);
            out.push(PathBuf::from(s));
        }
    }
    DragFinish(hdrop);
    out
}

