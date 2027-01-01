//! Live Windows Toast Notification tracker (ALL apps — Discord, WhatsApp, Steam, Chrome, etc.).
//! Runs automatically in the background with ZERO option buttons or toggles.
//!
//! Security & Privacy:
//! - Strictly RAM-only: never writes notification text to disk or logs.
//! - Clicking a notification banner focuses/launches that exact app directly.
//! - Honest platform limit: Windows may deny `UserNotificationListener` for unpackaged `.exe`
//!   builds without MSIX package identity; denied/unavailable states degrade cleanly with zero crash.

use crate::notch_native::imaging::{decode_image_pbgra, rgba_to_pbgra};
use crate::notch_native::panels::focus_or_launch_discord;
use crate::notch_native::render::NotchToast;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{w, PWSTR};
use windows::Foundation::Size;
use windows::Storage::Streams::DataReader;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM};
use windows::Win32::Graphics::Gdi::{
    DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, SelectObject, BITMAP,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CreateCompatibleDC, DIB_RGB_COLORS,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{SHGetFileInfoW, ShellExecuteW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumWindows, GetIconInfo, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, SetForegroundWindow, ShowWindow, ICONINFO, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
};

#[derive(Clone, Debug)]
pub struct IncomingNotification {
    pub toast: NotchToast,
    pub aumid: String,
    pub app_hint: String,
    pub icon_pbgra: Option<(u32, u32, Vec<u8>)>,
}

pub fn notif_icon_key(aumid: &str, app_name: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in aumid.trim().to_ascii_lowercase().bytes().chain([b'|']).chain(app_name.trim().to_ascii_lowercase().bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    if h == 0 { 1 } else { h }
}

pub struct NotificationWatcher {
    queue: Arc<Mutex<VecDeque<IncomingNotification>>>,
    _thread: Option<std::thread::JoinHandle<()>>,
}

impl NotificationWatcher {
    pub fn start() -> Self {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let q_bg = Arc::clone(&queue);
        let thread = std::thread::Builder::new()
            .name("prismdeck-notifs".into())
            .spawn(move || watcher_loop(q_bg))
            .ok();
        Self { queue, _thread: thread }
    }

    pub fn pop(&self) -> Option<IncomingNotification> {
        self.queue.lock().ok().and_then(|mut g| g.pop_front())
    }
}

pub fn brand_accent_for_app(app: &str) -> [u8; 3] {
    let l = app.to_ascii_lowercase();
    if l.contains("discord") {
        [88, 101, 242]
    } else if l.contains("whatsapp") {
        [37, 211, 102]
    } else if l.contains("telegram") {
        [34, 158, 217]
    } else if l.contains("spotify") {
        [29, 185, 84]
    } else if l.contains("steam") {
        [102, 192, 244]
    } else if l.contains("youtube") {
        [255, 68, 68]
    } else if l.contains("brave") {
        [251, 84, 43]
    } else if l.contains("chrome") || l.contains("edge") {
        [66, 133, 244]
    } else if l.contains("mail") || l.contains("outlook") {
        [14, 165, 233]
    } else {
        [56, 189, 248]
    }
}

fn watcher_loop(queue: Arc<Mutex<VecDeque<IncomingNotification>>>) {
    let Ok(listener) = UserNotificationListener::Current() else {
        return;
    };
    let Ok(access_op) = listener.RequestAccessAsync() else {
        return;
    };
    let Ok(access) = access_op.get() else {
        return;
    };
    if access != UserNotificationListenerAccessStatus::Allowed {
        // Windows denied unpackaged listener access — degrade cleanly without crashing or nagging!
        return;
    }

    let mut seen: HashSet<u32> = HashSet::new();
    let mut icon_cache: HashMap<u64, Option<(u32, u32, Vec<u8>)>> = HashMap::new();
    let mut primed = false;

    loop {
        if let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) {
            if let Ok(list) = op.get() {
                let count = list.Size().unwrap_or(0);
                let mut current_ids = HashSet::with_capacity(count as usize);
                for i in 0..count {
                    let Ok(n) = list.GetAt(i) else { continue };
                    let Ok(id) = n.Id() else { continue };
                    current_ids.insert(id);
                    if !primed {
                        seen.insert(id);
                        continue;
                    }
                    if !seen.insert(id) {
                        continue;
                    }
                    let Ok(app_info) = n.AppInfo() else { continue };
                    let aumid = app_info
                        .AppUserModelId()
                        .map(|s| s.to_string_lossy())
                        .unwrap_or_default();
                    let app_name = app_info
                        .DisplayInfo()
                        .and_then(|d| d.DisplayName())
                        .map(|s| s.to_string_lossy())
                        .unwrap_or_else(|_| "App".into());

                    let Ok(notif) = n.Notification() else { continue };
                    let Ok(visual) = notif.Visual() else { continue };
                    let Ok(binding) = visual.GetBinding(&KnownNotificationBindings::ToastGeneric().unwrap_or_default()) else {
                        continue;
                    };
                    let Ok(texts) = binding.GetTextElements() else { continue };
                    let tlen = texts.Size().unwrap_or(0);
                    if tlen == 0 {
                        continue;
                    }
                    let title = texts
                        .GetAt(0)
                        .and_then(|e| e.Text())
                        .map(|s| s.to_string_lossy())
                        .unwrap_or_default();
                    let mut body_parts = Vec::new();
                    for j in 1..tlen.min(4) {
                        if let Ok(txt) = texts.GetAt(j).and_then(|e| e.Text()) {
                            let s = txt.to_string_lossy();
                            if !s.trim().is_empty() {
                                body_parts.push(s.trim().to_string());
                            }
                        }
                    }
                    let body = body_parts.join(" · ");
                    let badge = app_name
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_else(|| "!".into());
                    let ikey = notif_icon_key(&aumid, &app_name);
                    let icon_pbgra = icon_cache
                        .entry(ikey)
                        .or_insert_with(|| extract_app_icon_pbgra(&app_info, &aumid, &app_name))
                        .clone();
                    let toast = NotchToast {
                        app: app_name.clone(),
                        title: if title.is_empty() { app_name.clone() } else { title },
                        body: if body.is_empty() { "New notification".into() } else { body },
                        badge,
                        accent: brand_accent_for_app(&app_name),
                        icon_key: if icon_pbgra.is_some() { ikey } else { 0 },
                    };
                    if let Ok(mut g) = queue.lock() {
                        g.push_back(IncomingNotification {
                            toast,
                            aumid,
                            app_hint: app_name,
                            icon_pbgra,
                        });
                        if g.len() > 16 {
                            g.pop_front();
                        }
                    }
                }
                seen.retain(|id| current_ids.contains(id));
                primed = true;
            }
        }
        std::thread::sleep(Duration::from_millis(1200));
    }
}

struct WindowMatch {
    needle: String,
    found: Option<HWND>,
}

unsafe extern "system" fn enum_find_app_win(hwnd: HWND, lp: LPARAM) -> BOOL {
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let st = &mut *(lp.0 as *mut WindowMatch);
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != 0 {
        if let Some(exe) = crate::win_utils::process_exe_name_by_pid(pid) {
            if exe.contains(&st.needle) {
                st.found = Some(hwnd);
                return BOOL(0);
            }
        }
    }
    let mut buf = [0u16; 160];
    let len = GetWindowTextW(hwnd, &mut buf);
    if len > 0 {
        let title = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
        if title.contains(&st.needle) {
            st.found = Some(hwnd);
            return BOOL(0);
        }
    }
    BOOL(1)
}

fn read_appinfo_logo_bytes(app_info: &windows::ApplicationModel::AppInfo) -> Option<Vec<u8>> {
    let display = app_info.DisplayInfo().ok()?;
    let logo_ref = display.GetLogo(Size { Width: 64.0, Height: 64.0 }).ok()?;
    let stream = logo_ref.OpenReadAsync().ok()?.get().ok()?;
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let mut bytes = Vec::new();
    let reported = stream.Size().unwrap_or(0);
    if reported > 0 && reported <= 4 * 1024 * 1024 {
        let loaded = reader.LoadAsync(reported as u32).ok()?.get().ok()?;
        if loaded == 0 {
            return None;
        }
        bytes.resize(loaded as usize, 0);
        reader.ReadBytes(&mut bytes).ok()?;
    } else {
        const CHUNK: u32 = 32_768;
        while bytes.len() < 1024 * 1024 {
            let loaded = reader.LoadAsync(CHUNK).ok()?.get().ok()?;
            if loaded == 0 {
                break;
            }
            let mut tmp = vec![0u8; loaded as usize];
            reader.ReadBytes(&mut tmp).ok()?;
            bytes.extend_from_slice(&tmp);
            if loaded < CHUNK {
                break;
            }
        }
    }
    if bytes.is_empty() { None } else { Some(bytes) }
}

fn exe_path_for_pid(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if ok && len > 0 {
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        } else {
            None
        }
    }
}

fn extract_hicon_pbgra(exe_path: &str) -> Option<(u32, u32, Vec<u8>)> {
    let wide: Vec<u16> = exe_path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sfi = SHFILEINFOW::default();
    let res = unsafe {
        SHGetFileInfoW(
            windows::core::PCWSTR(wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if res == 0 || sfi.hIcon.0.is_null() {
        return None;
    }
    let hicon = sfi.hIcon;
    let out = unsafe {
        let mut ii = ICONINFO::default();
        let res = if GetIconInfo(hicon, &mut ii).is_ok() {
            let mut bm = BITMAP::default();
            let sz = GetObjectW(
                ii.hbmColor,
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bm as *mut _ as *mut _),
            );
            let pix = if sz > 0 && bm.bmWidth > 0 && bm.bmHeight > 0 && bm.bmWidth <= 256 && bm.bmHeight <= 256 {
                let w = bm.bmWidth as u32;
                let h = bm.bmHeight as u32;
                let screen_dc = GetDC(None);
                let mem_dc = CreateCompatibleDC(screen_dc);
                let old = SelectObject(mem_dc, ii.hbmColor);
                let mut bi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w as i32,
                        biHeight: -(h as i32), // top-down
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bgra = vec![0u8; (w * h * 4) as usize];
                let lines = GetDIBits(
                    mem_dc,
                    ii.hbmColor,
                    0,
                    h,
                    Some(bgra.as_mut_ptr().cast()),
                    &mut bi,
                    DIB_RGB_COLORS,
                );
                SelectObject(mem_dc, old);
                let _ = DeleteDC(mem_dc);
                ReleaseDC(None, screen_dc);
                if lines > 0 {
                    // Convert BGRA -> straight RGBA (respecting all-zero legacy alpha icons) -> PBGRA
                    let any_alpha = bgra.chunks_exact(4).any(|p| p[3] != 0);
                    let mut rgba = Vec::with_capacity(bgra.len());
                    for p in bgra.chunks_exact(4) {
                        rgba.push(p[2]);
                        rgba.push(p[1]);
                        rgba.push(p[0]);
                        rgba.push(if any_alpha { p[3] } else { 255 });
                    }
                    Some((w, h, rgba_to_pbgra(&rgba)))
                } else {
                    None
                }
            } else {
                None
            };
            if !ii.hbmColor.0.is_null() {
                let _ = DeleteObject(ii.hbmColor);
            }
            if !ii.hbmMask.0.is_null() {
                let _ = DeleteObject(ii.hbmMask);
            }
            pix
        } else {
            None
        };
        let _ = DestroyIcon(hicon);
        res
    };
    out
}

/// Resolves a desktop app's real icon by finding its running process window and extracting its EXE icon.
pub fn lookup_app_icon_pbgra(app_hint: &str) -> Option<(u32, u32, Vec<u8>)> {
    let needle = app_hint
        .to_ascii_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .find(|t| t.len() >= 3)?
        .to_string();
    let mut st = WindowMatch { needle, found: None };
    unsafe {
        let _ = EnumWindows(Some(enum_find_app_win), LPARAM(&mut st as *mut _ as isize));
    }
    let hwnd = st.found?;
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    let exe_path = exe_path_for_pid(pid)?;
    extract_hicon_pbgra(&exe_path)
}

fn extract_app_icon_pbgra(
    app_info: &windows::ApplicationModel::AppInfo,
    aumid: &str,
    app_name: &str,
) -> Option<(u32, u32, Vec<u8>)> {
    // 1. Official WinRT AppInfo DisplayInfo logo (best quality for UWP/MSIX apps)
    if let Some(bytes) = read_appinfo_logo_bytes(app_info) {
        if let Some(decoded) = decode_image_pbgra(&bytes, 64) {
            return Some(decoded);
        }
    }
    // 2. Fallback: find matching running desktop Win32 window & extract its EXE icon
    if let Some(pix) = lookup_app_icon_pbgra(app_name) {
        return Some(pix);
    }
    if !aumid.trim().is_empty() {
        let token = aumid
            .split(|c: char| c == '!' || c == '_' || c == '\\' || c == '.')
            .find(|t| t.len() >= 4 && !t.eq_ignore_ascii_case("microsoft") && !t.eq_ignore_ascii_case("windows"))
            .unwrap_or("");
        if !token.is_empty() {
            return lookup_app_icon_pbgra(token);
        }
    }
    None
}

/// Clicking a Notch notification banner focuses or launches that exact source app!
pub fn open_notification_app(aumid: &str, app_hint: &str) {
    let low_a = aumid.to_ascii_lowercase();
    let low_h = app_hint.to_ascii_lowercase();
    if low_a.contains("discord") || low_h.contains("discord") {
        focus_or_launch_discord();
        return;
    }

    // 1. Try focusing an already-open window matching the app name first
    let needle = low_h.split_whitespace().next().unwrap_or("").to_string();
    if needle.len() >= 3 {
        let mut st = WindowMatch { needle, found: None };
        unsafe {
            let _ = EnumWindows(Some(enum_find_app_win), LPARAM(&mut st as *mut _ as isize));
            if let Some(hwnd) = st.found {
                let cmd = if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW };
                let _ = ShowWindow(hwnd, cmd);
                let _ = SetForegroundWindow(hwnd);
                return;
            }
        }
    }

    // 2. Otherwise launch via official Windows `shell:AppsFolder\<AUMID>`
    if !aumid.trim().is_empty() {
        let arg: Vec<u16> = format!("shell:AppsFolder\\{}", aumid.trim())
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = ShellExecuteW(
                HWND::default(),
                w!("open"),
                w!("explorer.exe"),
                windows::core::PCWSTR(arg.as_ptr()),
                None,
                SW_SHOWNORMAL,
            );
        }
    }
}
