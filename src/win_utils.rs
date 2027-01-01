use crate::storage::{
    clean_title, detect_category, exe_dir, generate_id, EntryCategory, GameEntry, HotkeyConfig,
};
use std::collections::HashSet;
use std::fs;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, DeleteObject, GetDC, GetDeviceCaps, GetMonitorInfoW, MonitorFromPoint, ReleaseDC,
    LOGPIXELSX, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
    QueryInformationJobObject, TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE,
    REG_BINARY, REG_EXPAND_SZ, REG_MULTI_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, QueryFullProcessImageNameW, SetPriorityClass, TerminateProcess,
    HIGH_PRIORITY_CLASS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, SetFocus, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT,
};
use windows::Win32::UI::Shell::{
    IShellLinkW, SHBrowseForFolderW, SHGetPathFromIDListW, ShellExecuteW, ShellLink,
    Shell_NotifyIconW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, NIF_ICON, NIF_MESSAGE,
    NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetMessageW, GetShellWindow, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, TrackPopupMenu,
    GWL_EXSTYLE, GW_HWNDNEXT, HICON, HWND_TOPMOST, ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, MSG, SM_CXSCREEN, SM_CXSMICON, SM_CYSCREEN, SPI_GETWORKAREA, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW,
    SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RIGHTBUTTON, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_APP, WM_COMMAND, WM_DESTROY, WM_HOTKEY,
    WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT,
};

const HOTKEY_ID: i32 = 0x5044;
const WM_TRAY_ICON: u32 = WM_APP + 42;
const WM_WAKE_EXISTING: u32 = WM_APP + 43;
const WM_REBIND_HOTKEY: u32 = WM_APP + 44;
const WM_SHUTDOWN_TRAY: u32 = WM_APP + 45;
const TRAY_ICON_ID: u32 = 1;

const CMD_TOGGLE: usize = 1001;
const CMD_ADD_GAME: usize = 1002;
const CMD_CENTER: usize = 1003;
const CMD_AUTOSTART: usize = 1004;
const CMD_OPEN_DATA: usize = 1005;
const CMD_UPDATES: usize = 1006;
const CMD_QUIT: usize = 1007;

const RELEASES_URL: &str = "https://github.com/iv0rtexx/PrismDeck/releases/latest";

const RUN_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_RUN_NAME: &str = "PrismDeck";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellAction {
    Toggle,
    EdgeReveal,
    AddGame,
    Center,
    ToggleAutostart,
    Quit,
}

static ACTION_CB: OnceLock<Arc<dyn Fn(ShellAction) + Send + Sync + 'static>> = OnceLock::new();
static HOTKEY_CB: OnceLock<Arc<dyn Fn(bool) + Send + Sync + 'static>> = OnceLock::new();
static INSTANCE_MUTEX: OnceLock<isize> = OnceLock::new();
static TRAY_HWND: OnceLock<isize> = OnceLock::new();
static CURRENT_HOTKEY: OnceLock<Mutex<HotkeyConfig>> = OnceLock::new();
static APP_SHUTDOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Signals all PrismDeck background worker threads to exit, posts `WM_SHUTDOWN_TRAY`
/// so the tray message loop deletes the tray icon and unregisters the global hotkey,
/// and releases the single-instance mutex cleanly.
pub fn request_app_shutdown() {
    APP_SHUTDOWN.store(true, std::sync::atomic::Ordering::SeqCst);
    if let Some(&hwnd_raw) = TRAY_HWND.get() {
        if hwnd_raw != 0 {
            unsafe {
                let _ = PostMessageW(hwnd_from_isize(hwnd_raw), WM_SHUTDOWN_TRAY, WPARAM(0), LPARAM(0));
            }
        }
    }
    if let Some(&mutex_raw) = INSTANCE_MUTEX.get() {
        if mutex_raw != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(mutex_raw as *mut core::ffi::c_void));
            }
        }
    }
}

pub fn is_app_shutting_down() -> bool {
    APP_SHUTDOWN.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KillOutcome {
    Killed(u32),
    AccessDenied,
    NotFound,
}

const BRAND_LOGO_PNG: &[u8] = include_bytes!("../assets/prismdeck-logo.png");

/// Acquires a single-instance mutex. If another PrismDeck is already running,
/// wakes/toggles that existing instance cleanly and returns `false`.
pub fn acquire_single_instance_or_wake() -> bool {
    unsafe {
        let Ok(mutex) = CreateMutexW(None, false, w!("Local\\PrismDeckSingleInstance")) else {
            return true;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex);
            if let Ok(existing) = FindWindowW(w!("PrismDeckTrayWnd"), PCWSTR::null()) {
                if !existing.0.is_null() {
                    let _ = PostMessageW(existing, WM_WAKE_EXISTING, WPARAM(0), LPARAM(0));
                }
            }
            return false;
        }
        let _ = INSTANCE_MUTEX.set(mutex.0 as isize);
        true
    }
}

/// Decodes the embedded PrismDeck brand logo PNG as RGBA pixels.
pub fn load_brand_icon_rgba(size: u32) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(BRAND_LOGO_PNG).ok()?;
    let resized = img
        .resize_exact(size, size, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    Some((resized.width(), resized.height(), resized.into_raw()))
}

/// Opens a native Windows folder browser dialog (`SHBrowseForFolderW`).
pub fn browse_folder(owner_hwnd: isize, title: &str) -> Option<PathBuf> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = init.is_ok();

        let result = (|| -> Option<PathBuf> {
            let title_w = HSTRING::from(title);
            let bi = BROWSEINFOW {
                hwndOwner: hwnd_from_isize(owner_hwnd),
                lpszTitle: PCWSTR(title_w.as_ptr()),
                ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
                ..Default::default()
            };
            let pidl = SHBrowseForFolderW(&bi);
            if pidl.is_null() {
                return None;
            }
            let mut buf = [0u16; 260];
            let ok = SHGetPathFromIDListW(pidl, &mut buf).as_bool();
            CoTaskMemFree(Some(pidl.cast()));
            if !ok {
                return None;
            }
            let path = utf16_z_to_string(&buf);
            if path.is_empty() {
                None
            } else {
                Some(PathBuf::from(path))
            }
        })();

        if should_uninit {
            CoUninitialize();
        }
        result
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ScreenPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy)]
pub struct WorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Safe wrapper around a Win32 Job Object used purely for child-process lifetime
/// accounting (no KILL_ON_JOB_CLOSE so closing PrismDeck never kills a game).
pub struct JobTracker {
    handle: isize,
}

unsafe impl Send for JobTracker {}
unsafe impl Sync for JobTracker {}

impl JobTracker {
    pub fn active_process_count(&self) -> u32 {
        if self.handle == 0 {
            return 0;
        }
        unsafe {
            let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
            let ok = QueryInformationJobObject(
                HANDLE(self.handle as *mut core::ffi::c_void),
                JobObjectBasicAccountingInformation,
                (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                None,
            );
            if ok.is_ok() {
                info.ActiveProcesses
            } else {
                0
            }
        }
    }

    /// Terminates all processes belonging to this tracked Win32 Job Object by exact
    /// OS process-tree identity rather than bare executable name.
    pub fn terminate(&self) -> bool {
        if self.handle == 0 {
            return false;
        }
        unsafe { TerminateJobObject(HANDLE(self.handle as *mut core::ffi::c_void), 1).is_ok() }
    }
}

/// Attaches stdout/stderr to the parent terminal console (for `--help` / `--version`
/// in a `windows_subsystem = "windows"` binary) ONLY when stdout is not already redirected
/// to a pipe/file, so both interactive terminals and automated stdout capture work.
pub fn attach_parent_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(nStdHandle: u32) -> isize;
        fn AttachConsole(dwProcessId: u32) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if h != 0 && h != -1 {
            return;
        }
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

impl Drop for JobTracker {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(self.handle as *mut core::ffi::c_void));
            }
            self.handle = 0;
        }
    }
}

pub struct LaunchResult {
    pub job: Option<JobTracker>,
    pub tracked_exe: Option<String>,
}

pub fn hwnd_from_isize(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

pub fn system_dpi_scale() -> f32 {
    unsafe {
        let hdc = GetDC(None);
        if hdc.0.is_null() {
            return 1.0;
        }
        let dpi = GetDeviceCaps(hdc, LOGPIXELSX);
        ReleaseDC(None, hdc);
        if dpi <= 0 {
            1.0
        } else {
            (dpi as f32 / 96.0).clamp(1.0, 4.0)
        }
    }
}

/// Loads a Windows system DLL strictly from `System32` (`LOAD_LIBRARY_SEARCH_SYSTEM32`)
/// so a planted DLL beside portable `PrismDeck.exe` can never hijack it.
pub(crate) fn load_system_library(
    name: windows::core::PCWSTR,
) -> Option<windows::Win32::Foundation::HMODULE> {
    use windows::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok() }
}

/// Queries the effective DPI scale for the monitor containing `(x, y)` via
/// `shcore.dll!GetDpiForMonitor` (Windows 8.1+ / 10 / 11), falling back to
/// [`system_dpi_scale`] if unavailable.
pub fn monitor_dpi_scale_for_point(x: i32, y: i32) -> f32 {
    use windows::core::s;
    use windows::Win32::Graphics::Gdi::HMONITOR;
    use windows::Win32::System::LibraryLoader::GetProcAddress;

    const MDT_EFFECTIVE_DPI: u32 = 0;
    type FarProc = unsafe extern "system" fn() -> isize;
    type GetDpiForMonitorFn = unsafe extern "system" fn(HMONITOR, u32, *mut u32, *mut u32) -> i32;

    unsafe {
        let pt = POINT { x, y };
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if mon.0.is_null() {
            return system_dpi_scale();
        }
        if let Some(shcore) = load_system_library(w!("shcore.dll")) {
            if let Some(proc) = GetProcAddress(shcore, s!("GetDpiForMonitor")) {
                let func: GetDpiForMonitorFn =
                    std::mem::transmute::<FarProc, GetDpiForMonitorFn>(proc);
                let mut dpi_x: u32 = 0;
                let mut dpi_y: u32 = 0;
                if func(mon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) == 0 && dpi_x > 0 {
                    return (dpi_x as f32 / 96.0).clamp(1.0, 4.0);
                }
            }
        }
    }
    system_dpi_scale()
}

pub fn is_window_visible(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe { IsWindowVisible(hwnd_from_isize(hwnd_raw)).as_bool() }
}

/// Detects whether a fullscreen Direct3D/Vulkan game or fullscreen busy app is currently
/// active via `shell32.dll!SHQueryUserNotificationState` (loaded strictly from System32).
/// Zero admin rights, zero global hooks, < 5 microseconds per call.
pub fn is_screenshot_overlay_foreground() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Some(exe) = process_exe_name_by_pid(pid) else {
            return false;
        };
        matches!(
            exe.as_str(),
            "screenclippinghost.exe"
                | "snippingtool.exe"
                | "snipandsketch.exe"
                | "sharex.exe"
                | "flameshot.exe"
                | "lightshot.exe"
                | "greenshot.exe"
                | "shellexperiencehost.exe"
                | "searchhost.exe"
                | "startmenuexperiencehost.exe"
                | "textinputhost.exe"
                | "lockapp.exe"
        )
    }
}

pub fn is_fullscreen_app_active() -> bool {
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::GetProcAddress;

    const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3;
    type FarProc = unsafe extern "system" fn() -> isize;
    type QueryNotifFn = unsafe extern "system" fn(*mut i32) -> i32;

    let Some(lib) = load_system_library(w!("shell32.dll")) else {
        return false;
    };
    let Some(proc) = (unsafe { GetProcAddress(lib, s!("SHQueryUserNotificationState")) }) else {
        return false;
    };
    let query: QueryNotifFn = unsafe { std::mem::transmute::<FarProc, QueryNotifFn>(proc) };
    let mut state: i32 = 0;
    let hr = unsafe { query(&mut state) };
    // Only treat genuine D3D exclusive fullscreen (3) as fullscreen — QUNS_BUSY (2) fires
    // falsely on ordinary desktop apps, video players, and Windows Focus Assist!
    hr >= 0 && state == QUNS_RUNNING_D3D_FULL_SCREEN
}

#[cfg(not(test))]
fn is_borderless_game_window_impl(
    exe_lower: &str,
    has_caption: bool,
    win_w: i32,
    win_h: i32,
    mon_w: i32,
    mon_h: i32,
) -> bool {
    if has_caption || mon_w <= 0 || mon_h <= 0 {
        return false;
    }
    if matches!(
        exe_lower,
        "explorer.exe"
            | "dwm.exe"
            | "searchhost.exe"
            | "startmenuexperiencehost.exe"
            | "shellexperiencehost.exe"
            | "lockapp.exe"
            | "prismdeck.exe"
            | "chrome.exe"
            | "brave.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "opera.exe"
            | "vivaldi.exe"
            | "discord.exe"
            | "code.exe"
            | "antigravity.exe"
            | "windowsterminal.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "cmd.exe"
            | "notepad.exe"
            | "spotify.exe"
            | "sonora.exe"
            | "vlc.exe"
            | "telegram.exe"
            | "whatsapp.exe"
            | "steam.exe"
            | "steamwebhelper.exe"
            | "epicgameslauncher.exe"
    ) {
        return false;
    }
    win_w >= mon_w - 2 && win_h >= mon_h - 2
}

#[cfg(test)]
pub(crate) fn is_borderless_game_window(
    exe_lower: &str,
    has_caption: bool,
    win_w: i32,
    win_h: i32,
    mon_w: i32,
    mon_h: i32,
    tracked_game_exes: &[String],
) -> bool {
    if !exe_lower.is_empty() && tracked_game_exes.iter().any(|g| g == exe_lower) {
        return true;
    }
    if has_caption || mon_w <= 0 || mon_h <= 0 {
        return false;
    }
    if matches!(
        exe_lower,
        "explorer.exe"
            | "dwm.exe"
            | "searchhost.exe"
            | "startmenuexperiencehost.exe"
            | "shellexperiencehost.exe"
            | "lockapp.exe"
            | "prismdeck.exe"
            | "chrome.exe"
            | "brave.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "opera.exe"
            | "vivaldi.exe"
            | "discord.exe"
            | "code.exe"
            | "antigravity.exe"
            | "windowsterminal.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "cmd.exe"
            | "notepad.exe"
            | "spotify.exe"
            | "sonora.exe"
            | "vlc.exe"
            | "telegram.exe"
            | "whatsapp.exe"
            | "steam.exe"
            | "steamwebhelper.exe"
            | "epicgameslauncher.exe"
    ) {
        return false;
    }
    win_w >= mon_w - 2 && win_h >= mon_h - 2
}

/// Returns `true` when the user is actively playing a game in the foreground:
/// 1. Exclusive / D3D fullscreen reported by Windows (`SHQueryUserNotificationState`),
/// 2. Foreground window's executable matches any tracked `Game` entry (windowed OR borderless!), or
/// 3. Foreground window is a borderless fullscreen popup covering its monitor.
pub fn is_game_active_foreground(own_hwnd: isize, tracked_game_exes: &[String]) -> bool {
    if is_fullscreen_app_active() {
        return true;
    }
    use windows::Win32::Graphics::Gdi::MonitorFromWindow;
    use windows::Win32::UI::WindowsAndMessaging::GWL_STYLE;
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg.0 as isize == own_hwnd {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let exe_lower = process_exe_name_by_pid(pid).unwrap_or_default();
        if !exe_lower.is_empty() && tracked_game_exes.iter().any(|g| g == &exe_lower) {
            return true;
        }
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        let has_caption = (style & 0x00C0_0000) == 0x00C0_0000; // WS_CAPTION
        let mut rc = RECT::default();
        if GetWindowRect(fg, &mut rc).is_err() {
            return false;
        }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return false;
        }
        let win_w = rc.right - rc.left;
        let win_h = rc.bottom - rc.top;
        let mon_w = mi.rcMonitor.right - mi.rcMonitor.left;
        let mon_h = mi.rcMonitor.bottom - mi.rcMonitor.top;
        // Check client area for UE5 borderless games (e.g. Marvel Rivals) — skip normal maximized desktop windows!
        const WS_MAXIMIZE_BIT: u32 = 0x0100_0000;
        let is_maximized = (style & WS_MAXIMIZE_BIT) == WS_MAXIMIZE_BIT;
        let mut client_rc = RECT::default();
        let client_covers = !is_maximized
            && windows::Win32::UI::WindowsAndMessaging::GetClientRect(fg, &mut client_rc).is_ok()
            && (client_rc.right - client_rc.left) >= mon_w - 4
            && (client_rc.bottom - client_rc.top) >= mon_h - 4;
        let eff_has_caption = has_caption && !client_covers;
        let eff_w = if client_covers { mon_w } else { win_w };
        let eff_h = if client_covers { mon_h } else { win_h };
        #[cfg(not(test))]
        {
            is_borderless_game_window_impl(&exe_lower, eff_has_caption, eff_w, eff_h, mon_w, mon_h)
        }
        #[cfg(test)]
        {
            is_borderless_game_window(
                &exe_lower,
                eff_has_caption,
                eff_w,
                eff_h,
                mon_w,
                mon_h,
                tracked_game_exes,
            )
        }
    }
}

pub(crate) fn process_exe_name_by_pid(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full)
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
    }
}

/// Ensures `WS_EX_TOOLWINDOW` is set and `WS_EX_APPWINDOW` is cleared so the overlay
/// stays hidden from Alt+Tab and the Taskbar even after winit updates styles.
pub fn ensure_tool_window_exstyle(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_raw);
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let desired = (ex_style | (WS_EX_TOOLWINDOW.0 as isize)) & !(WS_EX_APPWINDOW.0 as isize);
        if desired != ex_style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
        }
    }
}

/// Toggles click-through (`WS_EX_TRANSPARENT | WS_EX_LAYERED`) directly without letting winit
/// rebuild `GWL_EXSTYLE` with `WS_EX_APPWINDOW` (`window_state.rs:274`).
/// `WS_EX_LAYERED` + `SWP_FRAMECHANGED` are required on Windows for mouse/scroll passthrough.
pub fn set_mouse_passthrough(hwnd_raw: isize, passthrough: bool) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_raw);
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let mut desired =
            (ex_style | (WS_EX_TOOLWINDOW.0 as isize)) & !(WS_EX_APPWINDOW.0 as isize);
        let pass_bits = (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0) as isize;
        if passthrough {
            desired |= pass_bits;
        } else {
            desired &= !pass_bits;
        }
        if desired != ex_style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                0,
                0,
                0,
                0,
                SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

pub fn apply_tool_window_style(hwnd_raw: isize, show_in_streams: bool) {
    if hwnd_raw == 0 {
        return;
    }
    ensure_tool_window_exstyle(hwnd_raw);
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_raw);
        apply_stream_visibility(hwnd_raw, show_in_streams);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

/// Clears Windows 11 OS-level DWM system backdrop (`DWMSBT_NONE`) on our fixed-viewport
/// transparent OpenGL overlay HWND.
///
/// Windows DWM Acrylic (`DWMSBT_TRANSIENTWINDOW`) applies to the entire rectangular HWND
/// (`1160x632`) and conflicts with `WS_EX_LAYERED | WS_EX_TRANSPARENT` pass-through toggling,
/// producing rectangular/left-edge artifacts outside the animated rounded SDF pill.
/// Acrylic Frosted Glass mode is instead rendered cleanly inside the GLSL 330 SDF shader
/// (`u_acrylic`), clipped to the exact rounded pill geometry at every DPI and anchor.
pub fn apply_native_dwm_backdrop(hwnd_raw: isize, _enabled: bool) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE};
    if hwnd_raw == 0 {
        return;
    }
    const DWMSBT_NONE: u32 = 1;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd_from_isize(hwnd_raw),
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&DWMSBT_NONE as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

pub fn foreground_hwnd_raw() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

pub fn apply_stream_visibility(hwnd_raw: isize, show_in_streams: bool) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let affinity = if show_in_streams {
            WDA_NONE
        } else {
            WDA_EXCLUDEFROMCAPTURE
        };
        let _ = SetWindowDisplayAffinity(hwnd_from_isize(hwnd_raw), affinity);
    }
}

pub fn raise_topmost(hwnd_raw: isize, activate: bool) {
    if hwnd_raw == 0 {
        return;
    }
    ensure_tool_window_exstyle(hwnd_raw);
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_raw);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
        if !activate {
            flags |= SWP_NOACTIVATE;
        }
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
        if activate {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
        }
    }
}

pub fn focus_window(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_raw);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
    }
}

pub fn set_window_pos_physical(hwnd_raw: isize, x: i32, y: i32) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_raw);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

pub fn set_window_bounds_physical(hwnd_raw: isize, x: i32, y: i32, w: i32, h: i32) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_raw);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

pub fn hide_window_for_capture(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let _ = ShowWindow(hwnd_from_isize(hwnd_raw), SW_HIDE);
    }
}

pub fn show_window_after_capture(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let _ = ShowWindow(hwnd_from_isize(hwnd_raw), SW_SHOW);
    }
}

/// Finds the topmost visible application window directly beneath `our_hwnd` that overlaps
/// `target_rc` `(left, top, right, bottom)`. Also returns a cheap title/foreground signature
/// so the backdrop worker immediately re-captures when the user switches browser tabs!
pub fn find_window_under_rect(
    our_hwnd_raw: isize,
    target_rc: (i32, i32, i32, i32),
) -> Option<(isize, u64)> {
    if our_hwnd_raw == 0 {
        return None;
    }
    unsafe {
        let our_hwnd = hwnd_from_isize(our_hwnd_raw);
        let shell_hwnd = GetShellWindow();
        let mut our_pid: u32 = 0;
        GetWindowThreadProcessId(our_hwnd, Some(&mut our_pid));

        let fg_hwnd = GetForegroundWindow();
        let mut cur = GetWindow(our_hwnd, GW_HWNDNEXT).unwrap_or_default();
        let mut steps = 0usize;

        while !cur.0.is_null() && steps < 96 {
            steps += 1;
            let next = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
            if cur == shell_hwnd || !IsWindowVisible(cur).as_bool() || IsIconic(cur).as_bool() {
                cur = next;
                continue;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(cur, Some(&mut pid));
            if pid == 0 || pid == our_pid {
                cur = next;
                continue;
            }
            let ex_style = GetWindowLongPtrW(cur, GWL_EXSTYLE) as u32;
            // Skip tool overlays and layered click-through/ghost frames
            if (ex_style & (WS_EX_TOOLWINDOW.0 | 0x0000_0020)) != 0 {
                cur = next;
                continue;
            }
            let mut class_buf = [0u16; 64];
            let clen = GetClassNameW(cur, &mut class_buf) as usize;
            let class_name = String::from_utf16_lossy(&class_buf[..clen]);
            if class_name == "Progman"
                || class_name == "WorkerW"
                || class_name == "Shell_TrayWnd"
                || class_name == "Shell_SecondaryTrayWnd"
                || class_name == "Windows.UI.Core.CoreWindow"
            {
                cur = next;
                continue;
            }

            let mut rc = RECT::default();
            if GetWindowRect(cur, &mut rc).is_ok() {
                let w = rc.right - rc.left;
                let h = rc.bottom - rc.top;
                let overlaps = rc.right > target_rc.0
                    && rc.left < target_rc.2
                    && rc.bottom > target_rc.1
                    && rc.top < target_rc.3;
                if overlaps && w >= 120 && h >= 120 {
                    let mut title_buf = [0u16; 256];
                    let tlen = GetWindowTextW(cur, &mut title_buf) as usize;
                    if tlen > 0 {
                        let mut hash: u64 = 0xcbf29ce484222325;
                        for &u in &title_buf[..tlen] {
                            hash ^= u as u64;
                            hash = hash.wrapping_mul(0x100000001b3);
                        }
                        hash ^= (rc.left as u64).rotate_left(17);
                        hash ^= (rc.top as u64).rotate_left(31);
                        hash ^= (fg_hwnd.0 as usize as u64).rotate_left(7);
                        return Some((cur.0 as isize, hash));
                    }
                }
            }
            cur = next;
        }
        None
    }
}

pub fn work_area_for_point(x: i32, y: i32) -> WorkArea {
    unsafe {
        let pt = POINT { x, y };
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !mon.0.is_null() {
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut info).as_bool() {
                return WorkArea {
                    left: info.rcWork.left,
                    top: info.rcWork.top,
                    right: info.rcWork.right,
                    bottom: info.rcWork.bottom,
                };
            }
        }
        primary_work_area()
    }
}

pub fn monitor_bounds_for_point(x: i32, y: i32) -> (i32, i32, i32, i32) {
    unsafe {
        let pt = POINT { x, y };
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !mon.0.is_null() {
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut info).as_bool() {
                let r = info.rcMonitor;
                return (r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1));
            }
        }
        let wa = primary_work_area();
        (wa.left, wa.top, (wa.right - wa.left).max(1), (wa.bottom - wa.top).max(1))
    }
}

pub fn primary_work_area() -> WorkArea {
    unsafe {
        let mut rc = RECT::default();
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut rc as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
            && rc.right > rc.left
            && rc.bottom > rc.top
        {
            return WorkArea {
                left: rc.left,
                top: rc.top,
                right: rc.right,
                bottom: rc.bottom,
            };
        }
        let w = GetSystemMetrics(SM_CXSCREEN).max(800);
        let h = GetSystemMetrics(SM_CYSCREEN).max(600);
        WorkArea {
            left: 0,
            top: 0,
            right: w,
            bottom: h - 48,
        }
    }
}

pub fn clamp_bottom_anchor(
    center_x: i32,
    bottom_y: i32,
    win_w_phys: i32,
    win_h_phys: i32,
) -> (i32, i32) {
    unsafe {
        let pt = POINT {
            x: center_x,
            y: bottom_y - 20,
        };
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let work = if !mon.0.is_null() {
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut info).as_bool() {
                WorkArea {
                    left: info.rcWork.left,
                    top: info.rcWork.top,
                    right: info.rcWork.right,
                    bottom: info.rcWork.bottom,
                }
            } else {
                primary_work_area()
            }
        } else {
            primary_work_area()
        };

        let half_pad = (win_w_phys / 4).max(160);
        let cx = center_x.clamp(
            work.left + half_pad,
            (work.right - half_pad).max(work.left + half_pad),
        );
        let min_by = work.top + (win_h_phys / 3).max(90);
        let max_by = work.bottom - 4;
        let by = bottom_y.clamp(min_by, max_by.max(min_by));
        (cx, by)
    }
}

pub fn cursor_pos() -> Option<ScreenPoint> {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            Some(ScreenPoint { x: pt.x, y: pt.y })
        } else {
            None
        }
    }
}

pub fn window_rect_physical(hwnd_raw: isize) -> Option<(i32, i32, i32, i32)> {
    if hwnd_raw == 0 {
        return None;
    }
    unsafe {
        let mut rc = RECT::default();
        if GetWindowRect(hwnd_from_isize(hwnd_raw), &mut rc).is_ok() {
            Some((rc.left, rc.top, rc.right, rc.bottom))
        } else {
            None
        }
    }
}

pub fn foreground_exe_name() -> Option<String> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full)
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
    }
}

pub fn snapshot_running_exes() -> HashSet<String> {
    let mut set = HashSet::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return set;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let name = utf16_z_to_string(&entry.szExeFile).to_ascii_lowercase();
                if !name.is_empty() {
                    set.insert(name);
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    set
}

/// Opens a native Windows file dialog to pick `.exe`, `.lnk`, or `.url` directly.
pub fn browse_game_file(owner_hwnd: isize) -> Option<PathBuf> {
    unsafe {
        let mut file_buf = vec![0u16; 1024];
        // Double-null-terminated UTF-16 filter pairs
        let filter: Vec<u16> = "Apps, Games & Files (*.*)\0*.*\0Executables & Shortcuts (*.exe;*.lnk;*.url)\0*.exe;*.lnk;*.url\0Executables (*.exe)\0*.exe\0Shortcuts (*.lnk;*.url)\0*.lnk;*.url\0\0"
            .encode_utf16()
            .collect();
        let title = HSTRING::from("Add App, Game or File - PrismDeck");

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd_from_isize(owner_hwnd),
            lpstrFilter: PCWSTR(filter.as_ptr()),
            nFilterIndex: 1,
            lpstrFile: PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetOpenFileNameW(&mut ofn).as_bool() {
            let path_str = utf16_z_to_string(&file_buf);
            if !path_str.is_empty() {
                return Some(PathBuf::from(path_str));
            }
        }
        None
    }
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let subkey = HSTRING::from(RUN_KEY_PATH);
        let value_name = HSTRING::from(APP_RUN_NAME);
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut key).is_err() {
            return false;
        }
        let mut size: u32 = 0;
        let exists = RegQueryValueExW(
            key,
            PCWSTR(value_name.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        )
        .is_ok()
            && size > 0;
        let _ = RegCloseKey(key);
        exists
    }
}

pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    unsafe {
        let subkey = HSTRING::from(RUN_KEY_PATH);
        let value_name = HSTRING::from(APP_RUN_NAME);
        let mut key = HKEY::default();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_WRITE,
            &mut key,
        );
        if status.is_err() {
            return Err("Could not open HKCU Run registry key".to_string());
        }

        let res = if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .to_string();
            let quoted = format!("\"{exe}\"");
            let wide: Vec<u16> = quoted.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
            RegSetValueExW(key, PCWSTR(value_name.as_ptr()), 0, REG_SZ, Some(bytes))
        } else {
            RegDeleteValueW(key, PCWSTR(value_name.as_ptr()))
        };

        let _ = RegCloseKey(key);
        if enabled && res.is_err() {
            return Err("Failed to write startup entry".to_string());
        }
        Ok(())
    }
}

/// If the user already opted into "Start with Windows", refresh the Run registry entry
/// so Windows always launches the current `PrismDeck.exe` instead of an older folder.
pub fn sync_autostart_path_if_enabled() {
    if is_autostart_enabled() {
        let _ = set_autostart_enabled(true);
    }
}

/// Opens a native Windows file dialog to pick a custom icon (`.png`, `.ico`, `.bmp`, or `.exe`).
pub fn browse_icon_file(owner_hwnd: isize) -> Option<PathBuf> {
    unsafe {
        let mut file_buf = vec![0u16; 1024];
        let filter: Vec<u16> = "Icons & Images (*.png;*.ico;*.bmp;*.exe)\0*.png;*.ico;*.bmp;*.exe\0Images (*.png;*.ico;*.bmp)\0*.png;*.ico;*.bmp\0Executables (*.exe)\0*.exe\0\0"
            .encode_utf16()
            .collect();
        let title = HSTRING::from("Choose Custom Icon - PrismDeck");

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd_from_isize(owner_hwnd),
            lpstrFilter: PCWSTR(filter.as_ptr()),
            nFilterIndex: 1,
            lpstrFile: PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetOpenFileNameW(&mut ofn).as_bool() {
            let path_str = utf16_z_to_string(&file_buf);
            if !path_str.is_empty() {
                return Some(PathBuf::from(path_str));
            }
        }
        None
    }
}

pub fn browse_theme_json_file(owner_hwnd: isize) -> Option<PathBuf> {
    unsafe {
        let mut file_buf = vec![0u16; 1024];
        let filter: Vec<u16> =
            "PrismDeck Themes (*.prismtheme.json;*.json)\0*.prismtheme.json;*.json\0All Files (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = HSTRING::from("Import PrismDeck Theme (.json)");
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd_from_isize(owner_hwnd),
            lpstrFilter: PCWSTR(filter.as_ptr()),
            nFilterIndex: 1,
            lpstrFile: PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut ofn).as_bool() {
            let path_str = utf16_z_to_string(&file_buf);
            if !path_str.is_empty() {
                return Some(PathBuf::from(path_str));
            }
        }
        None
    }
}

pub fn save_theme_json_file(owner_hwnd: isize, default_file_name: &str) -> Option<PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::{GetSaveFileNameW, OFN_OVERWRITEPROMPT};
    unsafe {
        let mut file_buf = vec![0u16; 1024];
        let def_u16: Vec<u16> = default_file_name.encode_utf16().collect();
        let copy_n = def_u16.len().min(file_buf.len() - 1);
        file_buf[..copy_n].copy_from_slice(&def_u16[..copy_n]);
        let filter: Vec<u16> =
            "PrismDeck Theme (*.prismtheme.json)\0*.prismtheme.json\0JSON Files (*.json)\0*.json\0\0"
                .encode_utf16()
                .collect();
        let title = HSTRING::from("Export PrismDeck Theme (.json)");
        let def_ext = HSTRING::from("json");
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd_from_isize(owner_hwnd),
            lpstrFilter: PCWSTR(filter.as_ptr()),
            nFilterIndex: 1,
            lpstrFile: PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            lpstrDefExt: PCWSTR(def_ext.as_ptr()),
            Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if GetSaveFileNameW(&mut ofn).as_bool() {
            let path_str = utf16_z_to_string(&file_buf);
            if !path_str.is_empty() {
                return Some(PathBuf::from(path_str));
            }
        }
        None
    }
}

/// Opens an `https://` URL in the user's default browser (strict HTTPS allow-check).
pub fn open_https_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    unsafe {
        let u = HSTRING::from(url);
        let _ = ShellExecuteW(
            HWND::default(),
            w!("open"),
            PCWSTR(u.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Opens the official GitHub Releases page manually in the default browser.
pub fn open_releases_page() {
    open_https_url(RELEASES_URL);
}

/// Lists immediate subkey names under `HKLM\<subkey_path>` (used for GOG & Ubisoft game scanners).
pub fn read_hkcu_string(subkey_path: &str, value_name: &str) -> Option<String> {
    unsafe {
        let sk = HSTRING::from(subkey_path);
        let vn = HSTRING::from(value_name);
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), 0, KEY_READ, &mut key).is_err() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut byte_len = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            key,
            PCWSTR(vn.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut byte_len),
        )
        .is_ok();
        let _ = RegCloseKey(key);
        if !ok || byte_len < 2 {
            return None;
        }
        let s = utf16_z_to_string(&buf[..(byte_len as usize / 2).min(buf.len())]);
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

pub fn hkcu_key_exists(subkey_path: &str) -> bool {
    unsafe {
        let sk = HSTRING::from(subkey_path);
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), 0, KEY_READ, &mut key).is_ok() {
            let _ = RegCloseKey(key);
            true
        } else {
            false
        }
    }
}

pub fn list_hkcu_subkeys(subkey_path: &str) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let sk = HSTRING::from(subkey_path);
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), 0, KEY_READ, &mut key).is_err() {
            return out;
        }
        let mut idx: u32 = 0;
        let mut name_buf = [0u16; 256];
        loop {
            let mut name_len = name_buf.len() as u32;
            let res = RegEnumKeyExW(
                key,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if res.is_err() {
                break;
            }
            let s = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            if !s.is_empty() {
                out.push(s);
            }
            idx += 1;
        }
        let _ = RegCloseKey(key);
    }
    out
}

/// Strictly read-only enumeration of `REG_SZ` / `REG_EXPAND_SZ` values under an `HKCU` subkey.
#[derive(Debug, Clone)]
pub enum RawRegValue {
    Text(String),
    MultiText(Vec<String>),
    Binary(Vec<u8>),
}

/// Reads all `REG_SZ`, `REG_EXPAND_SZ`, `REG_MULTI_SZ`, and `REG_BINARY` values from an HKCU key
/// strictly with `KEY_READ`. Properly handles `ERROR_MORE_DATA` so large Winstep blobs never abort
/// enumeration of sibling values.
pub fn read_hkcu_values_typed(subkey_path: &str, max_value_bytes: usize) -> Vec<(String, RawRegValue)> {
    const ERROR_MORE_DATA: i32 = 234;
    let mut out = Vec::new();
    unsafe {
        let sk = HSTRING::from(subkey_path);
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), 0, KEY_READ, &mut key).is_err() {
            return out;
        }
        let mut idx: u32 = 0;
        let mut name_buf = [0u16; 512];
        let mut data_buf = vec![0u8; 4096];
        loop {
            let mut name_len = name_buf.len() as u32;
            let mut data_len = data_buf.len() as u32;
            let mut reg_type: u32 = 0;
            let mut res = RegEnumValueW(
                key,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                Some(&mut reg_type),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            );
            if res.0 as i32 == ERROR_MORE_DATA {
                let needed = data_len as usize;
                if needed > max_value_bytes {
                    // Skip oversized blob without terminating enumeration of remaining values!
                    idx += 1;
                    continue;
                }
                data_buf.resize(needed.max(data_buf.len() * 2), 0);
                name_len = name_buf.len() as u32;
                data_len = data_buf.len() as u32;
                res = RegEnumValueW(
                    key,
                    idx,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    Some(&mut reg_type),
                    Some(data_buf.as_mut_ptr()),
                    Some(&mut data_len),
                );
            }
            if res.is_err() {
                break;
            }
            let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let rtype = REG_VALUE_TYPE(reg_type);
            let slice = &data_buf[..(data_len as usize).min(data_buf.len())];
            if !name.is_empty() {
                if (rtype == REG_SZ || rtype == REG_EXPAND_SZ) && slice.len() >= 2 {
                    let wlen = slice.len() / 2;
                    let mut wide = Vec::with_capacity(wlen);
                    for chunk in slice[..wlen * 2].as_chunks::<2>().0 {
                        wide.push(u16::from_le_bytes([chunk[0], chunk[1]]));
                    }
                    let val = utf16_z_to_string(&wide);
                    if !val.is_empty() {
                        out.push((name, RawRegValue::Text(val)));
                    }
                } else if rtype == REG_MULTI_SZ && slice.len() >= 2 {
                    let wlen = slice.len() / 2;
                    let mut wide = Vec::with_capacity(wlen);
                    for chunk in slice[..wlen * 2].as_chunks::<2>().0 {
                        wide.push(u16::from_le_bytes([chunk[0], chunk[1]]));
                    }
                    let mut parts = Vec::new();
                    for seg in wide.split(|&c| c == 0) {
                        if !seg.is_empty() {
                            let s = String::from_utf16_lossy(seg);
                            if !s.trim().is_empty() {
                                parts.push(s);
                            }
                        }
                    }
                    if !parts.is_empty() {
                        out.push((name, RawRegValue::MultiText(parts)));
                    }
                } else if rtype == REG_BINARY && !slice.is_empty() {
                    out.push((name, RawRegValue::Binary(slice.to_vec())));
                }
            }
            idx += 1;
        }
        let _ = RegCloseKey(key);
    }
    out
}

#[allow(dead_code)]
pub fn read_hkcu_string_values(subkey_path: &str) -> Vec<(String, String)> {
    read_hkcu_values_typed(subkey_path, 131_072)
        .into_iter()
        .filter_map(|(k, v)| match v {
            RawRegValue::Text(s) => Some((k, s)),
            _ => None,
        })
        .collect()
}

pub fn list_hklm_subkeys(subkey_path: &str) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let sk = HSTRING::from(subkey_path);
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(sk.as_ptr()), 0, KEY_READ, &mut key).is_err() {
            return out;
        }
        let mut idx: u32 = 0;
        let mut name_buf = [0u16; 256];
        loop {
            let mut name_len = name_buf.len() as u32;
            let res = RegEnumKeyExW(
                key,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if res.is_err() {
                break;
            }
            let s = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            if !s.is_empty() {
                out.push(s);
            }
            idx += 1;
        }
        let _ = RegCloseKey(key);
    }
    out
}

/// Reads a REG_SZ string value from `HKLM\<subkey_path>\<value_name>`.
pub fn read_hklm_string(subkey_path: &str, value_name: &str) -> Option<String> {
    unsafe {
        let sk = HSTRING::from(subkey_path);
        let vn = HSTRING::from(value_name);
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(sk.as_ptr()), 0, KEY_READ, &mut key).is_err() {
            return None;
        }
        let mut size: u32 = 0;
        if RegQueryValueExW(key, PCWSTR(vn.as_ptr()), None, None, None, Some(&mut size)).is_err()
            || size == 0
        {
            let _ = RegCloseKey(key);
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let ok = RegQueryValueExW(
            key,
            PCWSTR(vn.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(key);
        if !ok {
            return None;
        }
        let u16s: Vec<u16> = buf
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let s = utf16_z_to_string(&u16s);
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

/// Finds all active PIDs whose executable name matches `exe_name` (case-insensitive).
fn pids_for_exe_name(exe_name: &str) -> HashSet<u32> {
    let needle = exe_name.trim().to_ascii_lowercase();
    let mut pids = HashSet::new();
    if needle.is_empty() {
        return pids;
    }
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let name = utf16_z_to_string(&entry.szExeFile).to_ascii_lowercase();
                if name == needle && entry.th32ProcessID != 0 {
                    pids.insert(entry.th32ProcessID);
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    pids
}

/// Toggles per-game audio mute via Win32 `IAudioSessionManager2` strictly for the
/// running game's PID(s). Returns `Some(new_muted_state)` or `None` if no session found.
pub fn toggle_mute_by_exe_name(exe_name: &str) -> Option<bool> {
    let pids = pids_for_exe_name(exe_name);
    if pids.is_empty() {
        return None;
    }
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = init.is_ok();
        let res = (|| -> Option<bool> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()?;
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_INPROC_SERVER, None).ok()?;
            let sessions = manager.GetSessionEnumerator().ok()?;
            let count = sessions.GetCount().ok()?;

            let mut target_vols: Vec<ISimpleAudioVolume> = Vec::new();
            let mut any_unmuted = false;

            for i in 0..count {
                let Ok(ctrl) = sessions.GetSession(i) else {
                    continue;
                };
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let Ok(pid) = ctrl2.GetProcessId() else {
                    continue;
                };
                if !pids.contains(&pid) {
                    continue;
                }
                if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                    if let Ok(muted) = vol.GetMute() {
                        if !muted.as_bool() {
                            any_unmuted = true;
                        }
                    }
                    target_vols.push(vol);
                }
            }
            if target_vols.is_empty() {
                return None;
            }
            let new_mute = any_unmuted;
            for vol in target_vols {
                let _ = vol.SetMute(new_mute, std::ptr::null());
            }
            Some(new_mute)
        })();
        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

/// Checks whether a running game's audio session(s) are currently muted.
pub fn is_exe_muted(exe_name: &str) -> Option<bool> {
    let pids = pids_for_exe_name(exe_name);
    if pids.is_empty() {
        return None;
    }
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = init.is_ok();
        let res = (|| -> Option<bool> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()?;
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_INPROC_SERVER, None).ok()?;
            let sessions = manager.GetSessionEnumerator().ok()?;
            let count = sessions.GetCount().ok()?;
            let mut found = false;
            let mut all_muted = true;
            for i in 0..count {
                let Ok(ctrl) = sessions.GetSession(i) else {
                    continue;
                };
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let Ok(pid) = ctrl2.GetProcessId() else {
                    continue;
                };
                if !pids.contains(&pid) {
                    continue;
                }
                if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                    found = true;
                    if let Ok(muted) = vol.GetMute() {
                        if !muted.as_bool() {
                            all_muted = false;
                        }
                    }
                }
            }
            if found {
                Some(all_muted)
            } else {
                None
            }
        })();
        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

/// Requests a live global hotkey re-registration on the dedicated shell thread.
pub fn rebind_global_hotkey(hk: HotkeyConfig) {
    if let Some(m) = CURRENT_HOTKEY.get() {
        if let Ok(mut g) = m.lock() {
            *g = hk;
        }
    }
    if let Some(&raw) = TRAY_HWND.get() {
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(hwnd_from_isize(raw), WM_REBIND_HOTKEY, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn hk_modifiers(hk: HotkeyConfig) -> HOT_KEY_MODIFIERS {
    let mut m = MOD_NOREPEAT;
    if hk.ctrl {
        m |= MOD_CONTROL;
    }
    if hk.alt {
        m |= MOD_ALT;
    }
    if hk.shift {
        m |= MOD_SHIFT;
    }
    m
}

pub fn open_data_folder() {
    let dir = exe_dir();
    let _ = open_folder_path(&dir.to_string_lossy());
}

/// Runs a dedicated Win32 message thread owning BOTH the customizable global hotkey
/// and the PrismDeck system tray icon + popup menu.
pub fn start_shell_thread(
    initial_hotkey: HotkeyConfig,
    on_action: Arc<dyn Fn(ShellAction) + Send + Sync + 'static>,
    on_hotkey_status: Arc<dyn Fn(bool) + Send + Sync + 'static>,
) {
    let _ = ACTION_CB.set(on_action);
    let _ = HOTKEY_CB.set(Arc::clone(&on_hotkey_status));
    let _ = CURRENT_HOTKEY.set(Mutex::new(initial_hotkey));

    std::thread::Builder::new()
        .name("prismdeck-shell".to_string())
        .spawn(move || unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class_name = w!("PrismDeckTrayWnd");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                Default::default(),
                class_name,
                w!("PrismDeckTray"),
                Default::default(),
                0,
                0,
                0,
                0,
                HWND::default(),
                None,
                hinst,
                None,
            )
            .unwrap_or_default();

            if hwnd.0.is_null() {
                on_hotkey_status(false);
                return;
            }
            let _ = TRAY_HWND.set(hwnd.0 as isize);

            let hk_ok = RegisterHotKey(
                hwnd,
                HOTKEY_ID,
                hk_modifiers(initial_hotkey),
                initial_hotkey.vk,
            )
            .is_ok();
            on_hotkey_status(hk_ok);

            let tray_icon = create_prism_tray_icon();
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: TRAY_ICON_ID,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_TRAY_ICON,
                hIcon: tray_icon,
                ..Default::default()
            };
            set_tray_tip(&mut nid, &format!("PrismDeck - {} to toggle", initial_hotkey.display()));
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                if msg.message == WM_HOTKEY && msg.wParam.0 == HOTKEY_ID as usize {
                    if let Some(cb) = ACTION_CB.get() {
                        cb(ShellAction::Toggle);
                    }
                } else if msg.message == WM_REBIND_HOTKEY {
                    let hk = CURRENT_HOTKEY
                        .get()
                        .and_then(|m| m.lock().ok().map(|g| *g))
                        .unwrap_or_default();
                    let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
                    let ok = RegisterHotKey(hwnd, HOTKEY_ID, hk_modifiers(hk), hk.vk).is_ok();
                    set_tray_tip(&mut nid, &format!("PrismDeck - {} to toggle", hk.display()));
                    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
                    if let Some(cb) = HOTKEY_CB.get() {
                        cb(ok);
                    }
                }
                let _ = windows::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
                windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
            }

            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if !tray_icon.0.is_null() {
                let _ = DestroyIcon(tray_icon);
            }
            let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
        })
        .ok();
}

fn set_tray_tip(nid: &mut NOTIFYICONDATAW, text: &str) {
    nid.szTip.fill(0);
    let tip_u16: Vec<u16> = text.encode_utf16().collect();
    let copy_len = tip_u16.len().min(nid.szTip.len() - 1);
    nid.szTip[..copy_len].copy_from_slice(&tip_u16[..copy_len]);
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_WAKE_EXISTING => {
            if let Some(cb) = ACTION_CB.get() {
                cb(ShellAction::Toggle);
            }
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP {
                if let Some(cb) = ACTION_CB.get() {
                    cb(ShellAction::Toggle);
                }
            } else if ev == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            match cmd {
                CMD_TOGGLE => {
                    if let Some(cb) = ACTION_CB.get() {
                        cb(ShellAction::Toggle);
                    }
                }
                CMD_ADD_GAME => {
                    if let Some(cb) = ACTION_CB.get() {
                        cb(ShellAction::AddGame);
                    }
                }
                CMD_CENTER => {
                    if let Some(cb) = ACTION_CB.get() {
                        cb(ShellAction::Center);
                    }
                }
                CMD_AUTOSTART => {
                    if let Some(cb) = ACTION_CB.get() {
                        cb(ShellAction::ToggleAutostart);
                    }
                }
                CMD_OPEN_DATA => open_data_folder(),
                CMD_UPDATES => open_releases_page(),
                CMD_QUIT => {
                    if let Some(cb) = ACTION_CB.get() {
                        cb(ShellAction::Quit);
                    }
                    PostQuitMessage(0);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_SHUTDOWN_TRAY | WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let autostart_flag = if is_autostart_enabled() {
        MF_CHECKED
    } else {
        MF_UNCHECKED
    };

    let hk_label = CURRENT_HOTKEY
        .get()
        .and_then(|m| m.lock().ok().map(|g| g.display()))
        .unwrap_or_else(|| "Alt+G".to_string());
    let toggle_label = HSTRING::from(format!("Show / Hide ({hk_label})"));
    let _ = AppendMenuW(menu, MF_STRING, CMD_TOGGLE, PCWSTR(toggle_label.as_ptr()));
    let _ = AppendMenuW(menu, MF_STRING, CMD_ADD_GAME, w!("Add Game / Launcher..."));
    let _ = AppendMenuW(menu, MF_STRING, CMD_CENTER, w!("Center Dock"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING | autostart_flag, CMD_AUTOSTART, w!("Start with Windows"));
    let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN_DATA, w!("Open Data Folder"));
    let _ = AppendMenuW(menu, MF_STRING, CMD_UPDATES, w!("Check for Updates..."));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, w!("Quit PrismDeck"));

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(
        menu,
        TPM_BOTTOMALIGN | TPM_LEFTALIGN | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        hwnd,
        None,
    );
    let _ = DestroyMenu(menu);
}

/// Builds a razor-sharp DPI-matched system tray icon from the embedded PrismDeck logo PNG,
/// matching the exact Windows taskbar small-icon metric (`SM_CXSMICON`: 16, 20, 24, 32, ...)
/// with subtle sharpening so the prism facets stay crisp instead of fuzzy-downscaled.
unsafe fn create_prism_tray_icon() -> HICON {
    let sys_sz = GetSystemMetrics(SM_CXSMICON);
    let size: i32 = sys_sz.clamp(16, 64);
    let mut bgra = vec![0u8; (size * size * 4) as usize];

    if let Some((_, _, mut rgba)) = load_brand_icon_rgba(size as u32) {
        if size <= 40 {
            let w = size as usize;
            let orig = rgba.clone();
            let amt: f32 = if size <= 24 { 0.50 } else { 0.28 };
            for y in 1..(w - 1) {
                for x in 1..(w - 1) {
                    let i = (y * w + x) * 4;
                    if orig[i + 3] < 24 {
                        continue;
                    }
                    for c in 0..3 {
                        let avg = (orig[((y - 1) * w + x) * 4 + c] as f32
                            + orig[((y + 1) * w + x) * 4 + c] as f32
                            + orig[(y * w + x - 1) * 4 + c] as f32
                            + orig[(y * w + x + 1) * 4 + c] as f32)
                            * 0.25;
                        let cur = orig[i + c] as f32;
                        rgba[i + c] = (cur + (cur - avg) * amt).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        for (i, chunk) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let idx = i * 4;
            bgra[idx] = chunk[2];
            bgra[idx + 1] = chunk[1];
            bgra[idx + 2] = chunk[0];
            bgra[idx + 3] = chunk[3];
        }
    }

    let mask_stride = ((size + 31) / 32) * 4;
    let mask = vec![0u8; (mask_stride * size) as usize];
    let hbm_color = CreateBitmap(size, size, 1, 32, Some(bgra.as_ptr().cast()));
    let hbm_mask = CreateBitmap(size, size, 1, 1, Some(mask.as_ptr().cast()));

    let ii = ICONINFO {
        fIcon: true.into(),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: hbm_mask,
        hbmColor: hbm_color,
    };
    let hicon = CreateIconIndirect(&ii).unwrap_or_default();
    let _ = DeleteObject(hbm_color);
    let _ = DeleteObject(hbm_mask);
    hicon
}

pub fn resolve_dropped_path(path: &Path) -> Option<GameEntry> {
    if path.is_dir() {
        let target = path.to_string_lossy().to_string();
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| target.clone());
        return Some(GameEntry {
            id: generate_id(&format!("folder:{target}")),
            title,
            target: target.clone(),
            args: String::new(),
            working_dir: Some(target.clone()),
            icon_path: Some(target),
            icon_index: 0,
            category: EntryCategory::Folder,
            accent_rgb: [245, 185, 66],
            is_uri: false,
            exe_name: None,
            tracked_process: None,
            tag: None,
            tags: Vec::new(),
            manual_tags: false,
            pinned: false,
            notes: String::new(),
            run_as_admin: false,
            high_priority: false,
            allow_multi_instance: false,
            save_dir: None,
            auto_close_launcher: None,
            total_play_secs: 0,
            last_played_unix: None,
            launch_count: 0,
            stack_items: Vec::new(),
        });
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let stem = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Item");

    match ext.as_str() {
        "exe" => {
            let target = path.to_string_lossy().to_string();
            let working_dir = path.parent().map(|p| p.to_string_lossy().to_string());
            let exe_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase());
            let title = clean_title(stem);
            let category = detect_category(&title, &target);
            Some(GameEntry {
                id: generate_id(&target),
                title,
                target: target.clone(),
                args: String::new(),
                working_dir,
                icon_path: Some(target),
                icon_index: 0,
                category,
                accent_rgb: [56, 189, 248],
                is_uri: false,
                exe_name,
                tracked_process: None,
                tag: None,
                tags: Vec::new(),
                manual_tags: false,
                pinned: false,
                notes: String::new(),
                run_as_admin: false,
                high_priority: false,
            allow_multi_instance: false,
                save_dir: None,
                auto_close_launcher: None,
                total_play_secs: 0,
                last_played_unix: None,
                launch_count: 0,
            stack_items: Vec::new(),
            })
        }
        "lnk" => resolve_lnk(path, stem),
        "url" => resolve_url(path, stem),
        _ if path.is_file() => {
            let target = path.to_string_lossy().to_string();
            let working_dir = path.parent().map(|p| p.to_string_lossy().to_string());
            let title = clean_title(stem);
            Some(GameEntry {
                id: generate_id(&format!("file:{target}")),
                title,
                target: target.clone(),
                args: String::new(),
                working_dir,
                icon_path: Some(target),
                icon_index: 0,
                category: EntryCategory::File,
                accent_rgb: [148, 178, 224],
                is_uri: false,
                exe_name: None,
                tracked_process: None,
                tag: None,
                tags: Vec::new(),
                manual_tags: false,
                pinned: false,
                notes: String::new(),
                run_as_admin: false,
                high_priority: false,
            allow_multi_instance: false,
                save_dir: None,
                auto_close_launcher: None,
                total_play_secs: 0,
                last_played_unix: None,
                launch_count: 0,
            stack_items: Vec::new(),
            })
        }
        _ => None,
    }
}

/// Resolves a user-pasted path or URL (supports `https://`, `http://`, store URIs,
/// local folders, executables, shortcuts, and arbitrary files; strips surrounding quotes).
pub fn resolve_pasted_input(raw: &str) -> Option<GameEntry> {
    let trimmed = raw
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let host = trimmed
            .split("://")
            .nth(1)
            .unwrap_or(trimmed)
            .split('/')
            .next()
            .unwrap_or(trimmed)
            .trim_start_matches("www.");
        let title = if host.is_empty() {
            "Web Link".to_string()
        } else {
            host.to_string()
        };
        return Some(GameEntry {
            id: generate_id(&format!("url:{trimmed}")),
            title,
            target: trimmed.to_string(),
            args: String::new(),
            working_dir: None,
            icon_path: None,
            icon_index: 0,
            category: EntryCategory::Url,
            accent_rgb: [56, 189, 248],
            is_uri: true,
            exe_name: None,
            tracked_process: None,
            tag: None,
            tags: Vec::new(),
            manual_tags: false,
            pinned: false,
            notes: String::new(),
            run_as_admin: false,
            high_priority: false,
            allow_multi_instance: false,
            save_dir: None,
            auto_close_launcher: None,
            total_play_secs: 0,
            last_played_unix: None,
            launch_count: 0,
            stack_items: Vec::new(),
        });
    }
    if is_uri_target(trimmed) {
        let title = trimmed
            .split("://")
            .next()
            .unwrap_or("Shortcut")
            .to_string();
        return Some(GameEntry {
            id: generate_id(trimmed),
            title,
            target: trimmed.to_string(),
            args: String::new(),
            working_dir: None,
            icon_path: None,
            icon_index: 0,
            category: EntryCategory::Game,
            accent_rgb: [56, 189, 248],
            is_uri: true,
            exe_name: None,
            tracked_process: None,
            tag: None,
            tags: Vec::new(),
            manual_tags: false,
            pinned: false,
            notes: String::new(),
            run_as_admin: false,
            high_priority: false,
            allow_multi_instance: false,
            save_dir: None,
            auto_close_launcher: None,
            total_play_secs: 0,
            last_played_unix: None,
            launch_count: 0,
            stack_items: Vec::new(),
        });
    }
    resolve_dropped_path(Path::new(trimmed))
}

fn resolve_lnk(path: &Path, file_name: &str) -> Option<GameEntry> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = init.is_ok();

        let parsed = (|| -> Option<GameEntry> {
            let shell_link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = shell_link.cast().ok()?;
            let wide_path = HSTRING::from(path.to_string_lossy().as_ref());
            persist.Load(PCWSTR(wide_path.as_ptr()), STGM_READ).ok()?;

            let mut target_buf = [0u16; 1024];
            let _ = shell_link.GetPath(&mut target_buf, std::ptr::null_mut(), 0);
            let target = utf16_z_to_string(&target_buf);
            if target.is_empty() {
                return None;
            }

            let mut args_buf = [0u16; 1024];
            let _ = shell_link.GetArguments(&mut args_buf);
            let args = utf16_z_to_string(&args_buf);

            let mut dir_buf = [0u16; 1024];
            let _ = shell_link.GetWorkingDirectory(&mut dir_buf);
            let wd = utf16_z_to_string(&dir_buf);
            let working_dir = if wd.is_empty() {
                Path::new(&target)
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
            } else {
                Some(wd)
            };

            let mut icon_buf = [0u16; 1024];
            let mut icon_idx: i32 = 0;
            let _ = shell_link.GetIconLocation(&mut icon_buf, &mut icon_idx);
            let icon_loc = utf16_z_to_string(&icon_buf);
            let icon_path = if icon_loc.is_empty() {
                Some(target.clone())
            } else {
                Some(icon_loc)
            };

            let is_uri = is_uri_target(&target);
            let exe_name = if !is_uri {
                Path::new(&target)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
            } else {
                None
            };
            let title = clean_title(file_name);
            let category = detect_category(&title, &target);

            Some(GameEntry {
                id: generate_id(&target),
                title,
                target,
                args,
                working_dir,
                icon_path,
                icon_index: icon_idx,
                category,
                accent_rgb: [56, 189, 248],
                is_uri,
                exe_name,
                tracked_process: None,
                tag: None,
                tags: Vec::new(),
                manual_tags: false,
                pinned: false,
                notes: String::new(),
                run_as_admin: false,
                high_priority: false,
            allow_multi_instance: false,
                save_dir: None,
                auto_close_launcher: None,
                total_play_secs: 0,
                last_played_unix: None,
                launch_count: 0,
            stack_items: Vec::new(),
            })
        })();

        if should_uninit {
            CoUninitialize();
        }
        parsed
    }
}

fn resolve_url(path: &Path, file_name: &str) -> Option<GameEntry> {
    let bytes = fs::read(path).ok()?;
    let content = decode_text_lossy(&bytes);

    let mut url: Option<String> = None;
    let mut icon_file: Option<String> = None;
    let mut icon_index: i32 = 0;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "url" && !val.is_empty() {
                url = Some(val.to_string());
            } else if key == "iconfile" && !val.is_empty() {
                icon_file = Some(val.to_string());
            } else if key == "iconindex" {
                icon_index = val.parse::<i32>().unwrap_or(0);
            }
        }
    }

    let target = url?;
    let is_uri = is_uri_target(&target);
    let working_dir = if !is_uri {
        Path::new(&target)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
    } else {
        None
    };
    let title = clean_title(file_name);
    let category = detect_category(&title, &target);

    Some(GameEntry {
        id: generate_id(&target),
        title,
        target,
        args: String::new(),
        working_dir,
        icon_path: icon_file,
        icon_index,
        category,
        accent_rgb: [56, 189, 248],
        is_uri,
        exe_name: None,
        tracked_process: None,
        tag: None,
        tags: Vec::new(),
        manual_tags: false,
        pinned: false,
        notes: String::new(),
        run_as_admin: false,
        high_priority: false,
            allow_multi_instance: false,
        save_dir: None,
        auto_close_launcher: None,
        total_play_secs: 0,
        last_played_unix: None,
        launch_count: 0,
            stack_items: Vec::new(),
    })
}

pub fn launch_entry(entry: &GameEntry) -> Result<LaunchResult, String> {
    if entry.category.is_separator() {
        return Ok(LaunchResult {
            job: None,
            tracked_exe: None,
        });
    }

    // Folders, generic files, and web URLs always open via Windows Shell ("open" verb only,
    // never `runas`) and do not start game session/playtime tracking.
    if matches!(
        entry.category,
        EntryCategory::Folder | EntryCategory::File | EntryCategory::Url
    ) {
        unsafe {
            let target = HSTRING::from(&entry.target);
            let res = ShellExecuteW(
                HWND::default(),
                w!("open"),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if (res.0 as isize) <= 32 {
                return Err(format!("ShellExecuteW failed ({})", res.0 as isize));
            }
        }
        return Ok(LaunchResult {
            job: None,
            tracked_exe: None,
        });
    }

    let override_exe = entry
        .tracked_process
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());

    if entry.is_uri || is_uri_target(&entry.target) {
        let verb = if entry.run_as_admin && entry.category.is_executable() {
            w!("runas")
        } else {
            w!("open")
        };
        unsafe {
            let target = HSTRING::from(&entry.target);
            let params = HSTRING::from(&entry.args);
            let dir = HSTRING::from(entry.working_dir.as_deref().unwrap_or(""));
            let res = ShellExecuteW(
                HWND::default(),
                verb,
                PCWSTR(target.as_ptr()),
                if entry.args.is_empty() {
                    PCWSTR::null()
                } else {
                    PCWSTR(params.as_ptr())
                },
                if entry.working_dir.is_none() {
                    PCWSTR::null()
                } else {
                    PCWSTR(dir.as_ptr())
                },
                SW_SHOWNORMAL,
            );
            if (res.0 as isize) <= 32 {
                return Err(format!("ShellExecuteW failed ({})", res.0 as isize));
            }
        }
        return Ok(LaunchResult {
            job: None,
            tracked_exe: override_exe.or_else(|| entry.exe_name.clone()),
        });
    }

    let target_path = Path::new(&entry.target);
    let working_dir = entry
        .working_dir
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| target_path.parent().map(|p| p.to_string_lossy().to_string()));

    let tracked_exe = override_exe
        .or_else(|| entry.exe_name.clone())
        .or_else(|| {
            target_path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
        });

    if entry.run_as_admin {
        unsafe {
            let target = HSTRING::from(&entry.target);
            let params = HSTRING::from(&entry.args);
            let dir = HSTRING::from(working_dir.as_deref().unwrap_or(""));
            let res = ShellExecuteW(
                HWND::default(),
                w!("runas"),
                PCWSTR(target.as_ptr()),
                if entry.args.trim().is_empty() {
                    PCWSTR::null()
                } else {
                    PCWSTR(params.as_ptr())
                },
                if working_dir.is_none() {
                    PCWSTR::null()
                } else {
                    PCWSTR(dir.as_ptr())
                },
                SW_SHOWNORMAL,
            );
            if (res.0 as isize) <= 32 {
                return Err(format!("Admin launch cancelled or failed ({})", res.0 as isize));
            }
        }
        return Ok(LaunchResult {
            job: None,
            tracked_exe,
        });
    }

    let mut cmd = Command::new(target_path);
    if !entry.args.trim().is_empty() {
        cmd.args(split_args(&entry.args));
    }
    if let Some(ref dir) = working_dir {
        cmd.current_dir(dir);
    }

    let child = cmd.spawn().map_err(|e| e.to_string())?;
    if entry.high_priority {
        unsafe {
            let handle = HANDLE(child.as_raw_handle());
            let _ = SetPriorityClass(handle, HIGH_PRIORITY_CLASS);
        }
    }
    let job = assign_to_new_job(&child);

    Ok(LaunchResult { job, tracked_exe })
}

/// Terminates all processes matching a tracked executable name (used by the
/// Now Playing HUD Force Kill button for frozen games).
/// Verifies that `image_path` has a file name matching `expected_exe` (case-insensitive).
pub fn image_path_matches_exe(image_path: &str, expected_exe: &str) -> bool {
    let expected = expected_exe.trim();
    if expected.is_empty() {
        return false;
    }
    Path::new(image_path)
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case(expected))
        .unwrap_or(false)
}

/// Terminates matching processes using least-privilege Win32 flags
/// (`PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION`), verifying the full image
/// name via `QueryFullProcessImageNameW` and reporting `AccessDenied` on elevated targets.
pub fn force_kill_by_exe_name_checked(exe_name: &str) -> KillOutcome {
    let needle = exe_name.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return KillOutcome::NotFound;
    }
    let self_pid = std::process::id();
    let mut killed = 0u32;
    let mut found_any = false;
    let mut saw_denied = false;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return KillOutcome::NotFound;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let name = utf16_z_to_string(&entry.szExeFile).to_ascii_lowercase();
                if name == needle && entry.th32ProcessID != 0 && entry.th32ProcessID != self_pid {
                    found_any = true;
                    match OpenProcess(
                        PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                        false,
                        entry.th32ProcessID,
                    ) {
                        Ok(proc_h) => {
                            let mut path_buf = [0u16; 1024];
                            let mut path_len = path_buf.len() as u32;
                            let verified = if QueryFullProcessImageNameW(
                                proc_h,
                                PROCESS_NAME_WIN32,
                                PWSTR(path_buf.as_mut_ptr()),
                                &mut path_len,
                            )
                            .is_ok()
                            {
                                let full = String::from_utf16_lossy(&path_buf[..path_len as usize]);
                                image_path_matches_exe(&full, &needle)
                            } else {
                                true
                            };
                            if verified {
                                if TerminateProcess(proc_h, 1).is_ok() {
                                    killed += 1;
                                } else {
                                    saw_denied = true;
                                }
                            }
                            let _ = CloseHandle(proc_h);
                        }
                        Err(_) => {
                            saw_denied = true;
                        }
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    if killed > 0 {
        KillOutcome::Killed(killed)
    } else if found_any && saw_denied {
        KillOutcome::AccessDenied
    } else {
        KillOutcome::NotFound
    }
}

pub fn force_kill_by_exe_name(exe_name: &str) -> u32 {
    match force_kill_by_exe_name_checked(exe_name) {
        KillOutcome::Killed(n) => n,
        _ => 0,
    }
}

/// Returns `true` only when `dir` is a specific, dedicated game/app subfolder
/// (never a drive root, Windows/Program Files, Users, Store root, or PrismDeck's own folder)
/// so End-Task directory matching can catch detached child binaries (e.g. `*-Win64-Shipping.exe`)
/// without ever touching unrelated apps.
pub fn is_safe_game_install_dir(dir: &Path) -> bool {
    let raw = dir.to_string_lossy().trim().trim_end_matches(['\\', '/']).to_string();
    if raw.len() < 6 {
        return false;
    }
    let norm = raw.replace('/', "\\").to_ascii_lowercase();
    // Must have at least 2 path components after the drive root (e.g. `f:\games\foo` or `f:\mygame\bin`)
    // OR 1 non-generic folder directly on a non-C drive (e.g. `d:\forever ago`).
    let parts: Vec<&str> = norm.split('\\').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 {
        return false;
    }
    let is_c_drive = parts[0] == "c:";
    if is_c_drive && parts.len() < 3 {
        return false;
    }
    // Never match PrismDeck's own directory
    let self_dir = crate::storage::exe_dir()
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    if !self_dir.is_empty() && (norm == self_dir || self_dir.starts_with(&format!("{norm}\\"))) {
        return false;
    }
    // Never match system, user-profile, store-root, or generic container directories
    let last = *parts.last().unwrap_or(&"");
    const BLOCKED_LEAF_OR_PREFIX: &[&str] = &[
        "windows",
        "system32",
        "syswow64",
        "program files",
        "program files (x86)",
        "programdata",
        "users",
        "desktop",
        "downloads",
        "documents",
        "appdata",
        "local",
        "roaming",
        "temp",
        "tmp",
        "steam",
        "steamapps",
        "common",
        "epic games",
        "launcher",
        "riot games",
        "ubisoft",
        "ea games",
        "origin games",
        "xboxgames",
        "games",
        "my games",
        "pc games",
        "installed games",
        "bitlab",
    ];
    if BLOCKED_LEAF_OR_PREFIX.contains(&last) {
        return false;
    }
    if norm.starts_with("c:\\windows") || norm.starts_with("c:\\programdata") {
        return false;
    }
    true
}

/// Task-Manager-style End Task for a tracked entry: enumerates running processes once
/// with least-privilege flags (`PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION`)
/// and terminates any process matching either one of `exe_names` OR residing inside a
/// verified game-specific `install_dir` (catching Unreal/Unity/bootstrapper child binaries
/// that escape Job Objects). Never terminates PrismDeck itself or OS system processes.
pub fn force_kill_entry_processes(exe_names: &[String], install_dir: Option<&str>) -> KillOutcome {
    let needles: Vec<String> = exe_names
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let dir_prefix: Option<String> = install_dir
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
        .and_then(|d| {
            let p = Path::new(d);
            if is_safe_game_install_dir(p) {
                let mut norm = d.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase();
                norm.push('\\');
                Some(norm)
            } else {
                None
            }
        });

    if needles.is_empty() && dir_prefix.is_none() {
        return KillOutcome::NotFound;
    }

    const PROTECTED_OS_EXES: &[&str] = &[
        "system",
        "smss.exe",
        "csrss.exe",
        "wininit.exe",
        "services.exe",
        "lsass.exe",
        "winlogon.exe",
        "dwm.exe",
        "explorer.exe",
        "svchost.exe",
        "conhost.exe",
        "taskmgr.exe",
        "prismdeck.exe",
    ];

    let self_pid = std::process::id();
    let mut killed = 0u32;
    let mut found_any = false;
    let mut saw_denied = false;

    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return KillOutcome::NotFound;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                let name = utf16_z_to_string(&entry.szExeFile).to_ascii_lowercase();
                if pid != 0 && pid != self_pid && !PROTECTED_OS_EXES.contains(&name.as_str()) {
                    let name_matched = needles.iter().any(|n| n == &name);
                    if name_matched || dir_prefix.is_some() {
                        match OpenProcess(
                            PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                            false,
                            pid,
                        ) {
                            Ok(proc_h) => {
                                let mut path_buf = [0u16; 1024];
                                let mut path_len = path_buf.len() as u32;
                                let full_path = if QueryFullProcessImageNameW(
                                    proc_h,
                                    PROCESS_NAME_WIN32,
                                    PWSTR(path_buf.as_mut_ptr()),
                                    &mut path_len,
                                )
                                .is_ok()
                                {
                                    Some(
                                        String::from_utf16_lossy(&path_buf[..path_len as usize])
                                            .replace('/', "\\")
                                            .to_ascii_lowercase(),
                                    )
                                } else {
                                    None
                                };

                                let should_kill = if name_matched {
                                    full_path
                                        .as_deref()
                                        .map(|fp| needles.iter().any(|n| image_path_matches_exe(fp, n)))
                                        .unwrap_or(true)
                                } else if let (Some(ref prefix), Some(ref fp)) = (&dir_prefix, &full_path) {
                                    fp.starts_with(prefix)
                                } else {
                                    false
                                };

                                if should_kill {
                                    found_any = true;
                                    if TerminateProcess(proc_h, 1).is_ok() {
                                        killed += 1;
                                    } else {
                                        saw_denied = true;
                                    }
                                }
                                let _ = CloseHandle(proc_h);
                            }
                            Err(_) if name_matched => {
                                found_any = true;
                                saw_denied = true;
                            }
                            Err(_) => {}
                        }
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }

    if killed > 0 {
        KillOutcome::Killed(killed)
    } else if found_any && saw_denied {
        KillOutcome::AccessDenied
    } else {
        KillOutcome::NotFound
    }
}

pub fn open_folder_path(folder: &str) -> bool {
    let trimmed = folder.trim().trim_matches('"');
    if trimmed.is_empty() {
        return false;
    }
    let p = Path::new(trimmed);
    if !p.exists() {
        return false;
    }
    unsafe {
        let path_w = HSTRING::from(trimmed);
        let res = ShellExecuteW(
            HWND::default(),
            w!("explore"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

fn open_and_select_file(file_path: &str) -> bool {
    let clean = file_path.trim().trim_matches('"');
    let p = Path::new(clean);
    if !p.exists() {
        return false;
    }
    if p.is_dir() {
        return open_folder_path(clean);
    }
    // Use `raw_arg` so `/select,` stays UNQUOTED while only the path itself is quoted.
    // (Rust's `.arg("/select,C:\\My Folder\\game.exe")` wraps the entire token in quotes,
    // which breaks explorer.exe and causes it to open Home / Documents instead!)
    let normalized = clean.replace('/', "\\");
    Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{normalized}\""))
        .spawn()
        .is_ok()
        || p.parent()
            .map(|parent| open_folder_path(&parent.to_string_lossy()))
            .unwrap_or(false)
}

fn assign_to_new_job(child: &std::process::Child) -> Option<JobTracker> {
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        let proc_handle = HANDLE(child.as_raw_handle());
        if AssignProcessToJobObject(job, proc_handle).is_err() {
            let _ = CloseHandle(job);
            return None;
        }
        Some(JobTracker {
            handle: job.0 as isize,
        })
    }
}

pub fn open_install_folder(entry: &GameEntry) -> bool {
    // 1. Direct executable / local path target
    if !entry.is_uri && !is_uri_target(&entry.target) {
        let target = entry.target.trim().trim_matches('"');
        let p = Path::new(target);
        if p.is_file() {
            return open_and_select_file(target);
        }
        if p.is_dir() {
            return open_folder_path(target);
        }
        if let Some(parent) = p.parent() {
            if parent.is_dir() {
                return open_folder_path(&parent.to_string_lossy());
            }
        }
    }

    // 2. Explicit working directory (if present on disk)
    if let Some(wd) = entry.working_dir.as_deref() {
        let wd = wd.trim().trim_matches('"');
        if !wd.is_empty() && Path::new(wd).is_dir() {
            return open_folder_path(wd);
        }
    }

    // 3. Fallback to icon_path (fixes URI games like Rocket League® / Epic / Steam!)
    if let Some(icon) = entry.icon_path.as_deref() {
        let icon = icon.trim().trim_matches('"');
        let p = Path::new(icon);
        if p.is_file() {
            return open_and_select_file(icon);
        }
        if p.is_dir() {
            return open_folder_path(icon);
        }
        if let Some(parent) = p.parent() {
            if parent.is_dir() {
                return open_folder_path(&parent.to_string_lossy());
            }
        }
    }

    false
}

pub fn split_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in raw.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn is_uri_target(target: &str) -> bool {
    if target.len() >= 3 && target.as_bytes()[1] == b':' {
        return false;
    }
    target.contains("://")
}

fn utf16_z_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

fn decode_text_lossy(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

#[repr(C)]
struct DataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

type CryptProtectDataFn = unsafe extern "system" fn(
    *const DataBlob,
    PCWSTR,
    *const DataBlob,
    *mut std::ffi::c_void,
    *mut std::ffi::c_void,
    u32,
    *mut DataBlob,
) -> i32;

type CryptUnprotectDataFn = unsafe extern "system" fn(
    *const DataBlob,
    *mut PWSTR,
    *const DataBlob,
    *mut std::ffi::c_void,
    *mut std::ffi::c_void,
    u32,
    *mut DataBlob,
) -> i32;

type LocalFreeFn = unsafe extern "system" fn(*mut std::ffi::c_void) -> *mut std::ffi::c_void;

/// Encrypts bytes bound to the current Windows user account using DPAPI (`crypt32.dll`).
/// Loaded dynamically so no extra crate dependencies or link flags are needed.
pub fn dpapi_protect(plaintext: &[u8]) -> Option<Vec<u8>> {
    use windows::core::s;
    use windows::Win32::System::LibraryLoader::GetProcAddress;

    unsafe {
        let crypt = load_system_library(w!("crypt32.dll"))?;
        let kern = load_system_library(w!("kernel32.dll"))?;
        let protect: CryptProtectDataFn =
            std::mem::transmute(GetProcAddress(crypt, s!("CryptProtectData"))?);
        let local_free: LocalFreeFn = std::mem::transmute(GetProcAddress(kern, s!("LocalFree"))?);

        let input = DataBlob {
            cb_data: u32::try_from(plaintext.len()).ok()?,
            pb_data: plaintext.as_ptr() as *mut u8,
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let ok = protect(
            &input,
            PCWSTR::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        );
        if ok == 0 || output.pb_data.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(output.pb_data, output.cb_data as usize);
        let result = slice.to_vec();
        let _ = local_free(output.pb_data.cast());
        Some(result)
    }
}


/// Decrypts DPAPI ciphertext created by [`dpapi_protect`] for the current Windows user.
pub fn dpapi_unprotect(ciphertext: &[u8]) -> Option<Vec<u8>> {
    use windows::core::s;
    use windows::Win32::System::LibraryLoader::GetProcAddress;

    if ciphertext.is_empty() {
        return None;
    }
    unsafe {
        let crypt = load_system_library(w!("crypt32.dll"))?;
        let kern = load_system_library(w!("kernel32.dll"))?;
        let unprotect: CryptUnprotectDataFn =
            std::mem::transmute(GetProcAddress(crypt, s!("CryptUnprotectData"))?);
        let local_free: LocalFreeFn = std::mem::transmute(GetProcAddress(kern, s!("LocalFree"))?);

        let input = DataBlob {
            cb_data: u32::try_from(ciphertext.len()).ok()?,
            pb_data: ciphertext.as_ptr() as *mut u8,
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let ok = unprotect(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        );
        if ok == 0 || output.pb_data.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(output.pb_data, output.cb_data as usize);
        let result = slice.to_vec();
        let _ = local_free(output.pb_data.cast());
        Some(result)
    }
}

/// Zero-dependency dynamic Windows HID gamepad backend (`hid.dll` + `setupapi.dll` + `kernel32.dll`).
///
/// Supports Sony DualShock 4 (`0x054C`), DualSense / DualSense Edge (`0x054C`),
/// Nintendo Switch Pro Controller (`0x057E:0x2009`), and generic USB/BT DirectInput HID gamepads
/// via overlapped `ReadFile` without adding any crates. All `unsafe` FFI stays inside `win_utils.rs`.
pub(crate) mod hid_gamepad {
    use core::ffi::c_void;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::core::{s, w, GUID};
    use windows::Win32::System::LibraryLoader::GetProcAddress;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum HidKind {
        DualShock4,
        DualSense,
        SwitchPro,
        Generic,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SpDeviceInterfaceData {
        cb_size: u32,
        interface_class_guid: GUID,
        flags: u32,
        reserved: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct HiddAttributes {
        size: u32,
        vendor_id: u16,
        product_id: u16,
        version_number: u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct HidpCaps {
        usage: u16,
        usage_page: u16,
        input_report_byte_length: u16,
        output_report_byte_length: u16,
        feature_report_byte_length: u16,
        reserved: [u16; 17],
        number_link_collection_nodes: u16,
        number_input_button_caps: u16,
        number_input_value_caps: u16,
        number_input_data_indices: u16,
        number_output_button_caps: u16,
        number_output_value_caps: u16,
        number_output_data_indices: u16,
        number_feature_button_caps: u16,
        number_feature_value_caps: u16,
        number_feature_data_indices: u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        h_event: *mut c_void,
    }

    type FarProc = unsafe extern "system" fn() -> isize;
    type HidDGetHidGuidFn = unsafe extern "system" fn(*mut GUID);
    type HidDGetAttributesFn = unsafe extern "system" fn(*mut c_void, *mut HiddAttributes) -> u8;
    type HidDGetPreparsedDataFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> u8;
    type HidDFreePreparsedDataFn = unsafe extern "system" fn(*mut c_void) -> u8;
    type HidPGetCapsFn = unsafe extern "system" fn(*mut c_void, *mut HidpCaps) -> i32;
    type HidPGetUsagesFn = unsafe extern "system" fn(
        i32,
        u16,
        u16,
        *mut u16,
        *mut u32,
        *mut c_void,
        *const u8,
        u32,
    ) -> i32;
    type HidPGetUsageValueFn = unsafe extern "system" fn(
        i32,
        u16,
        u16,
        u16,
        *mut u32,
        *mut c_void,
        *const u8,
        u32,
    ) -> i32;

    type SetupDiGetClassDevsWFn =
        unsafe extern "system" fn(*const GUID, *const u16, *mut c_void, u32) -> *mut c_void;
    type SetupDiEnumDeviceInterfacesFn = unsafe extern "system" fn(
        *mut c_void,
        *const c_void,
        *const GUID,
        u32,
        *mut SpDeviceInterfaceData,
    ) -> i32;
    type SetupDiGetDeviceInterfaceDetailWFn = unsafe extern "system" fn(
        *mut c_void,
        *const SpDeviceInterfaceData,
        *mut c_void,
        u32,
        *mut u32,
        *mut c_void,
    ) -> i32;
    type SetupDiDestroyDeviceInfoListFn = unsafe extern "system" fn(*mut c_void) -> i32;

    type CreateFileWFn = unsafe extern "system" fn(
        *const u16,
        u32,
        u32,
        *const c_void,
        u32,
        u32,
        *mut c_void,
    ) -> *mut c_void;
    type ReadFileFn = unsafe extern "system" fn(
        *mut c_void,
        *mut u8,
        u32,
        *mut u32,
        *mut Overlapped,
    ) -> i32;
    type CloseHandleFn = unsafe extern "system" fn(*mut c_void) -> i32;
    type CreateEventWFn = unsafe extern "system" fn(*const c_void, i32, i32, *const u16) -> *mut c_void;
    type ResetEventFn = unsafe extern "system" fn(*mut c_void) -> i32;
    type WaitForSingleObjectFn = unsafe extern "system" fn(*mut c_void, u32) -> u32;
    type GetOverlappedResultFn =
        unsafe extern "system" fn(*mut c_void, *const Overlapped, *mut u32, i32) -> i32;
    type CancelIoFn = unsafe extern "system" fn(*mut c_void) -> i32;
    type GetLastErrorFn = unsafe extern "system" fn() -> u32;

    const DIGCF_PRESENT: u32 = 0x02;
    const DIGCF_DEVICEINTERFACE: u32 = 0x10;
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ: u32 = 0x01;
    const FILE_SHARE_WRITE: u32 = 0x02;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
    const ERROR_IO_PENDING: u32 = 997;
    const WAIT_OBJECT_0: u32 = 0;
    const INVALID_HANDLE: isize = -1;
    const HIDP_INPUT: i32 = 0;
    const HIDP_STATUS_SUCCESS: i32 = 0x0011_0000;

    pub(crate) struct HidApi {
        get_hid_guid: HidDGetHidGuidFn,
        get_attrs: HidDGetAttributesFn,
        get_preparsed: HidDGetPreparsedDataFn,
        free_preparsed: HidDFreePreparsedDataFn,
        get_caps: HidPGetCapsFn,
        get_usages: HidPGetUsagesFn,
        get_usage_value: HidPGetUsageValueFn,
        di_get_devs: SetupDiGetClassDevsWFn,
        di_enum: SetupDiEnumDeviceInterfacesFn,
        di_detail: SetupDiGetDeviceInterfaceDetailWFn,
        di_destroy: SetupDiDestroyDeviceInfoListFn,
        create_file: CreateFileWFn,
        read_file: ReadFileFn,
        close_handle: CloseHandleFn,
        create_event: CreateEventWFn,
        reset_event: ResetEventFn,
        wait_single: WaitForSingleObjectFn,
        get_overlapped: GetOverlappedResultFn,
        cancel_io: CancelIoFn,
        get_last_error: GetLastErrorFn,
    }

    // Function pointers resolved from system DLLs are thread-safe to retain.
    unsafe impl Send for HidApi {}

    impl HidApi {
        pub(crate) fn load() -> Option<Self> {
            unsafe {
                let hid = super::load_system_library(w!("hid.dll"))?;
                let setup = super::load_system_library(w!("setupapi.dll"))?;
                let kern = super::load_system_library(w!("kernel32.dll"))?;
                Some(Self {
                    get_hid_guid: std::mem::transmute::<FarProc, HidDGetHidGuidFn>(GetProcAddress(
                        hid,
                        s!("HidD_GetHidGuid"),
                    )?),
                    get_attrs: std::mem::transmute::<FarProc, HidDGetAttributesFn>(GetProcAddress(
                        hid,
                        s!("HidD_GetAttributes"),
                    )?),
                    get_preparsed: std::mem::transmute::<FarProc, HidDGetPreparsedDataFn>(
                        GetProcAddress(hid, s!("HidD_GetPreparsedData"))?,
                    ),
                    free_preparsed: std::mem::transmute::<FarProc, HidDFreePreparsedDataFn>(
                        GetProcAddress(hid, s!("HidD_FreePreparsedData"))?,
                    ),
                    get_caps: std::mem::transmute::<FarProc, HidPGetCapsFn>(GetProcAddress(
                        hid,
                        s!("HidP_GetCaps"),
                    )?),
                    get_usages: std::mem::transmute::<FarProc, HidPGetUsagesFn>(GetProcAddress(
                        hid,
                        s!("HidP_GetUsages"),
                    )?),
                    get_usage_value: std::mem::transmute::<FarProc, HidPGetUsageValueFn>(
                        GetProcAddress(hid, s!("HidP_GetUsageValue"))?,
                    ),
                    di_get_devs: std::mem::transmute::<FarProc, SetupDiGetClassDevsWFn>(
                        GetProcAddress(setup, s!("SetupDiGetClassDevsW"))?,
                    ),
                    di_enum: std::mem::transmute::<FarProc, SetupDiEnumDeviceInterfacesFn>(
                        GetProcAddress(setup, s!("SetupDiEnumDeviceInterfaces"))?,
                    ),
                    di_detail: std::mem::transmute::<FarProc, SetupDiGetDeviceInterfaceDetailWFn>(
                        GetProcAddress(setup, s!("SetupDiGetDeviceInterfaceDetailW"))?,
                    ),
                    di_destroy: std::mem::transmute::<FarProc, SetupDiDestroyDeviceInfoListFn>(
                        GetProcAddress(setup, s!("SetupDiDestroyDeviceInfoList"))?,
                    ),
                    create_file: std::mem::transmute::<FarProc, CreateFileWFn>(GetProcAddress(
                        kern,
                        s!("CreateFileW"),
                    )?),
                    read_file: std::mem::transmute::<FarProc, ReadFileFn>(GetProcAddress(
                        kern,
                        s!("ReadFile"),
                    )?),
                    close_handle: std::mem::transmute::<FarProc, CloseHandleFn>(GetProcAddress(
                        kern,
                        s!("CloseHandle"),
                    )?),
                    create_event: std::mem::transmute::<FarProc, CreateEventWFn>(GetProcAddress(
                        kern,
                        s!("CreateEventW"),
                    )?),
                    reset_event: std::mem::transmute::<FarProc, ResetEventFn>(GetProcAddress(
                        kern,
                        s!("ResetEvent"),
                    )?),
                    wait_single: std::mem::transmute::<FarProc, WaitForSingleObjectFn>(
                        GetProcAddress(kern, s!("WaitForSingleObject"))?,
                    ),
                    get_overlapped: std::mem::transmute::<FarProc, GetOverlappedResultFn>(
                        GetProcAddress(kern, s!("GetOverlappedResult"))?,
                    ),
                    cancel_io: std::mem::transmute::<FarProc, CancelIoFn>(GetProcAddress(
                        kern,
                        s!("CancelIo"),
                    )?),
                    get_last_error: std::mem::transmute::<FarProc, GetLastErrorFn>(GetProcAddress(
                        kern,
                        s!("GetLastError"),
                    )?),
                })
            }
        }
    }

    pub(crate) struct HidDevice {
        handle: *mut c_void,
        event: *mut c_void,
        preparsed: *mut c_void,
        kind: HidKind,
        report_len: usize,
        read_buf: Vec<u8>,
        pending: bool,
        overlapped: Overlapped,
        close_handle: CloseHandleFn,
        free_preparsed: HidDFreePreparsedDataFn,
        cancel_io: CancelIoFn,
    }

    unsafe impl Send for HidDevice {}

    impl Drop for HidDevice {
        fn drop(&mut self) {
            unsafe {
                if self.pending {
                    let _ = (self.cancel_io)(self.handle);
                }
                if !self.preparsed.is_null() {
                    let _ = (self.free_preparsed)(self.preparsed);
                }
                if !self.event.is_null() {
                    let _ = (self.close_handle)(self.event);
                }
                if !self.handle.is_null() && self.handle as isize != INVALID_HANDLE {
                    let _ = (self.close_handle)(self.handle);
                }
            }
        }
    }

    impl HidDevice {
        pub(crate) fn kind(&self) -> HidKind {
            self.kind
        }

        /// Reads the latest available HID report without blocking indefinitely.
        /// Returns `Ok(Some(bytes))` when a fresh report arrived, `Ok(None)` on idle timeout,
        /// and `Err(())` when the device was disconnected.
        pub(crate) fn poll_report(&mut self, api: &HidApi, wait_ms: u32) -> Result<Option<Vec<u8>>, ()> {
            unsafe {
                if !self.pending {
                    let _ = (api.reset_event)(self.event);
                    self.overlapped = Overlapped {
                        h_event: self.event,
                        ..Overlapped::default()
                    };
                    let mut got: u32 = 0;
                    let ok = (api.read_file)(
                        self.handle,
                        self.read_buf.as_mut_ptr(),
                        self.report_len as u32,
                        &mut got,
                        &mut self.overlapped,
                    );
                    if ok != 0 {
                        if got > 0 {
                            return Ok(Some(self.read_buf[..got as usize].to_vec()));
                        }
                        return Ok(None);
                    }
                    let err = (api.get_last_error)();
                    if err == ERROR_IO_PENDING {
                        self.pending = true;
                    } else {
                        return Err(());
                    }
                }

                let wr = (api.wait_single)(self.event, wait_ms);
                if wr == WAIT_OBJECT_0 {
                    let mut got: u32 = 0;
                    let ok = (api.get_overlapped)(self.handle, &self.overlapped, &mut got, 0);
                    self.pending = false;
                    if ok == 0 {
                        return Err(());
                    }
                    if got > 0 {
                        return Ok(Some(self.read_buf[..got as usize].to_vec()));
                    }
                }
                Ok(None)
            }
        }

        /// Decodes a generic HID report into `(buttons_mask, stick_lx, stick_ly)` using `HidP_*`.
        pub(crate) fn parse_generic_report(&self, api: &HidApi, report: &[u8]) -> Option<(u16, i16, i16)> {
            if self.preparsed.is_null() || report.is_empty() {
                return None;
            }
            unsafe {
                let mut usages = [0u16; 24];
                let mut usage_len = usages.len() as u32;
                let mut buttons: u16 = 0;
                if (api.get_usages)(
                    HIDP_INPUT,
                    0x09, // Button page
                    0,
                    usages.as_mut_ptr(),
                    &mut usage_len,
                    self.preparsed,
                    report.as_ptr(),
                    report.len() as u32,
                ) == HIDP_STATUS_SUCCESS
                {
                    for &u in usages.iter().take((usage_len as usize).min(usages.len())) {
                        // Standard DirectInput order: 1=West/X, 2=South/A, 3=East/B, 4=North/Y,
                        // 5=L1, 6=R1, 9=Select, 10=Start, 11=L3, 12=R3
                        buttons |= match u {
                            1 => 0x4000,
                            2 => 0x1000,
                            3 => 0x2000,
                            4 => 0x8000,
                            5 => 0x0100,
                            6 => 0x0200,
                            9 => 0x0020,
                            10 => 0x0010,
                            11 => 0x0040,
                            12 => 0x0080,
                            _ => 0,
                        };
                    }
                }

                let mut hat: u32 = 0x0F;
                if (api.get_usage_value)(
                    HIDP_INPUT,
                    0x01,
                    0,
                    0x39, // Hat switch
                    &mut hat,
                    self.preparsed,
                    report.as_ptr(),
                    report.len() as u32,
                ) == HIDP_STATUS_SUCCESS
                {
                    buttons |= match hat {
                        0 => 0x0001,
                        1 => 0x0001 | 0x0008,
                        2 => 0x0008,
                        3 => 0x0002 | 0x0008,
                        4 => 0x0002,
                        5 => 0x0002 | 0x0004,
                        6 => 0x0004,
                        7 => 0x0001 | 0x0004,
                        _ => 0,
                    };
                }

                let mut raw_x: u32 = 128;
                let mut raw_y: u32 = 128;
                let has_x = (api.get_usage_value)(
                    HIDP_INPUT,
                    0x01,
                    0,
                    0x30,
                    &mut raw_x,
                    self.preparsed,
                    report.as_ptr(),
                    report.len() as u32,
                ) == HIDP_STATUS_SUCCESS;
                let has_y = (api.get_usage_value)(
                    HIDP_INPUT,
                    0x01,
                    0,
                    0x31,
                    &mut raw_y,
                    self.preparsed,
                    report.as_ptr(),
                    report.len() as u32,
                ) == HIDP_STATUS_SUCCESS;

                let norm = |v: u32| -> i16 {
                    if v > 255 {
                        // 16-bit axis (0..=65535)
                        (v.min(65535) as i32 - 32768).clamp(-32768, 32767) as i16
                    } else {
                        ((v as i32 - 128) * 256).clamp(-32768, 32767) as i16
                    }
                };
                let lx = if has_x { norm(raw_x) } else { 0 };
                let ly = if has_y { -norm(raw_y) } else { 0 };
                Some((buttons, lx, ly))
            }
        }
    }

    fn classify_hid_kind(vid: u16, pid: u16, path_lower: &str, usage_page: u16, usage: u16) -> Option<HidKind> {
        // Skip XInput-managed Xbox controllers so they are never double-read via HID.
        if path_lower.contains("ig_") || (vid == 0x045E && path_lower.contains("xinput")) {
            return None;
        }
        if vid == 0x054C {
            return match pid {
                0x05C4 | 0x09CC | 0x0BA0 => Some(HidKind::DualShock4),
                0x0CE6 | 0x0DF2 => Some(HidKind::DualSense),
                _ if usage_page == 0x01 && (usage == 0x04 || usage == 0x05) => Some(HidKind::Generic),
                _ => None,
            };
        }
        if vid == 0x057E && pid == 0x2009 {
            return Some(HidKind::SwitchPro);
        }
        if usage_page == 0x01 && (usage == 0x04 || usage == 0x05) {
            return Some(HidKind::Generic);
        }
        None
    }

    /// Probes connected non-XInput HID gamepads and opens the first matching device
    /// (preferring known PlayStation / Switch Pro pads over generic HID).
    pub(crate) fn open_first_gamepad(api: &HidApi) -> Option<HidDevice> {
        unsafe {
            let mut guid = GUID::zeroed();
            (api.get_hid_guid)(&mut guid);
            let dev_info = (api.di_get_devs)(
                &guid,
                std::ptr::null(),
                std::ptr::null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            );
            if dev_info.is_null() || dev_info as isize == INVALID_HANDLE {
                return None;
            }

            let mut best: Option<HidDevice> = None;
            let mut idx: u32 = 0;
            loop {
                let mut if_data = SpDeviceInterfaceData {
                    cb_size: std::mem::size_of::<SpDeviceInterfaceData>() as u32,
                    ..SpDeviceInterfaceData::default()
                };
                if (api.di_enum)(dev_info, std::ptr::null(), &guid, idx, &mut if_data) == 0 {
                    break;
                }
                idx += 1;

                let mut req_len: u32 = 0;
                let _ = (api.di_detail)(dev_info, &if_data, std::ptr::null_mut(), 0, &mut req_len, std::ptr::null_mut());
                if !(6..=2048).contains(&req_len) {
                    continue;
                }
                let mut detail_buf = vec![0u8; req_len as usize];
                // SP_DEVICE_INTERFACE_DETAIL_DATA_W.cbSize = 8 on 64-bit Windows, 6 on 32-bit
                let cb = if cfg!(target_pointer_width = "64") { 8u32 } else { 6u32 };
                detail_buf[0..4].copy_from_slice(&cb.to_le_bytes());
                if (api.di_detail)(
                    dev_info,
                    &if_data,
                    detail_buf.as_mut_ptr().cast(),
                    req_len,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ) == 0
                {
                    continue;
                }

                let path_bytes = &detail_buf[4..];
                let mut wide = Vec::with_capacity(path_bytes.len() / 2);
                for chunk in path_bytes.as_chunks::<2>().0 {
                    let ch = u16::from_le_bytes(*chunk);
                    if ch == 0 {
                        break;
                    }
                    wide.push(ch);
                }
                if wide.is_empty() {
                    continue;
                }
                let path_lower = OsString::from_wide(&wide).to_string_lossy().to_ascii_lowercase();
                wide.push(0);

                let handle = (api.create_file)(
                    wide.as_ptr(),
                    GENERIC_READ,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    std::ptr::null_mut(),
                );
                if handle.is_null() || handle as isize == INVALID_HANDLE {
                    continue;
                }

                let mut attrs = HiddAttributes {
                    size: std::mem::size_of::<HiddAttributes>() as u32,
                    ..HiddAttributes::default()
                };
                if (api.get_attrs)(handle, &mut attrs) == 0 {
                    let _ = (api.close_handle)(handle);
                    continue;
                }

                let mut preparsed: *mut c_void = std::ptr::null_mut();
                if (api.get_preparsed)(handle, &mut preparsed) == 0 || preparsed.is_null() {
                    let _ = (api.close_handle)(handle);
                    continue;
                }

                let mut caps = HidpCaps::default();
                let caps_ok = (api.get_caps)(preparsed, &mut caps) == HIDP_STATUS_SUCCESS;
                let kind = if caps_ok {
                    classify_hid_kind(attrs.vendor_id, attrs.product_id, &path_lower, caps.usage_page, caps.usage)
                } else {
                    None
                };

                let Some(kind) = kind else {
                    let _ = (api.free_preparsed)(preparsed);
                    let _ = (api.close_handle)(handle);
                    continue;
                };

                let report_len = (caps.input_report_byte_length as usize).clamp(64, 512);
                let event = (api.create_event)(std::ptr::null(), 1, 0, std::ptr::null());
                if event.is_null() {
                    let _ = (api.free_preparsed)(preparsed);
                    let _ = (api.close_handle)(handle);
                    continue;
                }

                let dev = HidDevice {
                    handle,
                    event,
                    preparsed,
                    kind,
                    report_len,
                    read_buf: vec![0u8; report_len],
                    pending: false,
                    overlapped: Overlapped::default(),
                    close_handle: api.close_handle,
                    free_preparsed: api.free_preparsed,
                    cancel_io: api.cancel_io,
                };
                if kind != HidKind::Generic {
                    let _ = (api.di_destroy)(dev_info);
                    return Some(dev);
                }
                if best.is_none() {
                    best = Some(dev);
                }
            }

            let _ = (api.di_destroy)(dev_info);
            best
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_pasted_input_handles_urls_quoted_folders_and_files() {
        assert!(resolve_pasted_input("   ").is_none());

        let url = resolve_pasted_input("  \"https://rustyard.store/apps/prismdeck/\" ")
            .expect("url should resolve");
        assert_eq!(url.category, EntryCategory::Url);
        assert!(url.is_uri);
        assert_eq!(url.title, "rustyard.store");
        assert_eq!(url.target, "https://rustyard.store/apps/prismdeck/");

        let tmp_dir = std::env::temp_dir();
        let quoted_dir = format!("\"{}\"", tmp_dir.to_string_lossy());
        let folder = resolve_pasted_input(&quoted_dir).expect("temp dir should resolve");
        assert_eq!(folder.category, EntryCategory::Folder);
        assert!(!folder.is_uri);
        assert!(!folder.category.is_executable());

        let steam = resolve_pasted_input("steam://rungameid/730").expect("steam uri");
        assert_eq!(steam.category, EntryCategory::Game);
        assert!(steam.is_uri);
    }

    #[test]
    fn image_path_verification_and_shutdown_signal_work() {
        assert!(image_path_matches_exe(
            r"C:\Games\Valorant\VALORANT-Win64-Shipping.exe",
            "valorant-win64-shipping.exe"
        ));
        assert!(!image_path_matches_exe(
            r"C:\Windows\System32\svchost.exe",
            "game.exe"
        ));
        assert!(!image_path_matches_exe(r"C:\Games\game.exe", ""));
        assert_eq!(force_kill_by_exe_name_checked(""), KillOutcome::NotFound);
        assert!(!is_app_shutting_down());
        let _ = is_fullscreen_app_active();
    }

    #[test]
    fn borderless_and_tracked_game_detection_works() {
        let tracked = vec!["eldenring.exe".to_string()];
        // Windowed tracked game still triggers hide
        assert!(is_borderless_game_window("eldenring.exe", true, 1280, 720, 1920, 1080, &tracked));
        // Untracked borderless fullscreen game triggers hide
        assert!(is_borderless_game_window("somegame.exe", false, 1920, 1080, 1920, 1080, &tracked));
        // Desktop / browser / PrismDeck never trigger false borderless game hide
        assert!(!is_borderless_game_window("explorer.exe", false, 1920, 1080, 1920, 1080, &tracked));
        assert!(!is_borderless_game_window("brave.exe", false, 1920, 1080, 1920, 1080, &tracked));
        assert!(!is_borderless_game_window("prismdeck.exe", false, 1920, 1080, 1920, 1080, &tracked));
        // Normal captioned untracked app does not hide
        assert!(!is_borderless_game_window("notepad.exe", true, 1920, 1080, 1920, 1080, &tracked));
    }

    #[test]
    fn safe_game_install_dir_rejects_system_and_generic_roots() {
        assert!(is_safe_game_install_dir(Path::new(r"F:\God of War Ragnarok-28\God of War Ragnarok")));
        assert!(is_safe_game_install_dir(Path::new(r"D:\Forever Ago")));
        assert!(is_safe_game_install_dir(Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Elden Ring")));
        assert!(!is_safe_game_install_dir(Path::new(r"C:\")));
        assert!(!is_safe_game_install_dir(Path::new(r"C:\Windows\System32")));
        assert!(!is_safe_game_install_dir(Path::new(r"C:\Program Files")));
        assert!(!is_safe_game_install_dir(Path::new(r"C:\Program Files (x86)\Steam")));
        assert!(!is_safe_game_install_dir(Path::new(r"C:\Users\Ziad\Desktop")));
        assert!(!is_safe_game_install_dir(Path::new(r"F:\Games")));
    }
}
