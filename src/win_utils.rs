use crate::storage::{clean_title, detect_category, exe_dir, generate_id, GameEntry, HotkeyConfig};
use std::collections::HashSet;
use std::fs;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{w, Interface, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_ALREADY_EXISTS, HANDLE, HLOCAL, HWND, LPARAM,
    LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, DeleteObject, GetDC, GetDeviceCaps, GetMonitorInfoW, MonitorFromPoint, ReleaseDC,
    LOGPIXELSX, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
    QueryInformationJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{PowerGetActiveScheme, PowerSetActiveScheme};
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, ERole, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, QueryFullProcessImageNameW, SetPriorityClass, TerminateProcess,
    HIGH_PRIORITY_CLASS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, SetFocus, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT,
};
use windows::Win32::UI::Shell::{
    IShellLinkW, SHBrowseForFolderW, SHGetPathFromIDListW, SHQueryUserNotificationState,
    ShellExecuteW, ShellLink, Shell_NotifyIconW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
    BROWSEINFOW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetMessageW, GetShellWindow, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
    PostQuitMessage, RegisterClassW, SendMessageW, SetForegroundWindow, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, TrackPopupMenu,
    GWL_EXSTYLE, GW_HWNDNEXT, HICON, HWND_TOPMOST, ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, MSG, SM_CXSCREEN, SM_CXSMICON, SM_CYSCREEN, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, SW_SHOWNORMAL,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_APP, WM_COMMAND, WM_COPYDATA, WM_DESTROY, WM_HOTKEY,
    WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW,
};

const HOTKEY_ID: i32 = 0x5044;
const RESUME_HOTKEY_ID: i32 = 0x5045;
const WM_TRAY_ICON: u32 = WM_APP + 42;
const WM_WAKE_EXISTING: u32 = WM_APP + 43;
const WM_REBIND_HOTKEY: u32 = WM_APP + 44;
const WM_REBIND_RESUME_HOTKEY: u32 = WM_APP + 45;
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
const URI_CLASSES_ROOT: &str = "Software\\Classes\\prismdeck";
const COPYDATA_LAUNCH_MAGIC: usize = 0x5044_4C4E;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellAction {
    Toggle,
    AddGame,
    Center,
    ToggleAutostart,
    QuickResume,
    LaunchGame(String),
    Quit,
}

static ACTION_CB: OnceLock<Arc<dyn Fn(ShellAction) + Send + Sync + 'static>> = OnceLock::new();
static HOTKEY_CB: OnceLock<Arc<dyn Fn(bool) + Send + Sync + 'static>> = OnceLock::new();
static INSTANCE_MUTEX: OnceLock<isize> = OnceLock::new();
static TRAY_HWND: OnceLock<isize> = OnceLock::new();
static CURRENT_HOTKEY: OnceLock<Mutex<HotkeyConfig>> = OnceLock::new();
static RESUME_HOTKEY_STATE: OnceLock<Mutex<(bool, HotkeyConfig)>> = OnceLock::new();
static SUPPRESS_HOTKEY_FULLSCREEN: AtomicBool = AtomicBool::new(false);
static POWER_PLAN_STATE: OnceLock<Mutex<PowerPlanGuard>> = OnceLock::new();
static AUDIO_DEVICE_STATE: OnceLock<Mutex<AudioDeviceGuard>> = OnceLock::new();

/// Standard Windows "High Performance" power scheme GUID: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c
const GUID_HIGH_PERFORMANCE: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

#[derive(Default)]
struct PowerPlanGuard {
    previous_scheme: Option<GUID>,
    active_entries: HashSet<String>,
}

pub fn activate_high_perf_power_plan(entry_id: &str) -> bool {
    let guard_lock = POWER_PLAN_STATE.get_or_init(|| Mutex::new(PowerPlanGuard::default()));
    let Ok(mut guard) = guard_lock.lock() else {
        return false;
    };
    if guard.previous_scheme.is_none() {
        unsafe {
            let mut active_ptr: *mut GUID = std::ptr::null_mut();
            if PowerGetActiveScheme(None, &mut active_ptr).is_ok() && !active_ptr.is_null() {
                let prev = *active_ptr;
                let _ = LocalFree(HLOCAL(active_ptr.cast()));
                guard.previous_scheme = Some(prev);
            }
        }
    }
    let ok = unsafe { PowerSetActiveScheme(None, Some(&GUID_HIGH_PERFORMANCE)).is_ok() };
    if ok {
        guard.active_entries.insert(entry_id.to_string());
    }
    ok
}

pub fn release_high_perf_power_plan(entry_id: &str) -> bool {
    let Some(guard_lock) = POWER_PLAN_STATE.get() else {
        return false;
    };
    let Ok(mut guard) = guard_lock.lock() else {
        return false;
    };
    if !guard.active_entries.remove(entry_id) {
        return false;
    }
    if guard.active_entries.is_empty() {
        if let Some(prev) = guard.previous_scheme.take() {
            unsafe {
                return PowerSetActiveScheme(None, Some(&prev)).is_ok();
            }
        }
    }
    false
}

pub fn restore_power_plan_if_active() {
    let Some(guard_lock) = POWER_PLAN_STATE.get() else {
        return;
    };
    if let Ok(mut guard) = guard_lock.lock() {
        guard.active_entries.clear();
        if let Some(prev) = guard.previous_scheme.take() {
            unsafe {
                let _ = PowerSetActiveScheme(None, Some(&prev));
            }
        }
    }
}

pub fn run_hook_command_async(cmd_str: String, working_dir: Option<String>) {
    let trimmed = cmd_str.trim().to_string();
    if trimmed.is_empty() {
        return;
    }
    std::thread::Builder::new()
        .name("prismdeck-hook".to_string())
        .spawn(move || {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let mut cmd = Command::new("cmd.exe");
            cmd.creation_flags(CREATE_NO_WINDOW);
            cmd.raw_arg(format!("/C {trimmed}"));
            if let Some(ref wd) = working_dir {
                let w = wd.trim();
                if !w.is_empty() && Path::new(w).is_dir() {
                    cmd.current_dir(w);
                }
            }
            let _ = cmd.status();
        })
        .ok();
}

pub fn set_suppress_hotkey_in_fullscreen(enabled: bool) {
    SUPPRESS_HOTKEY_FULLSCREEN.store(enabled, AtomicOrdering::Relaxed);
}

pub fn is_exclusive_fullscreen() -> bool {
    unsafe {
        match SHQueryUserNotificationState() {
            Ok(state) => state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_BUSY,
            Err(_) => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
}

#[derive(Default)]
struct AudioDeviceGuard {
    previous_device_id: Option<String>,
    active_entries: HashSet<String>,
}

pub fn list_audio_output_devices() -> Vec<AudioOutputDevice> {
    let mut out = Vec::new();
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = init.is_ok();
        let _ = (|| -> Option<()> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
            let collection = enumerator
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                .ok()?;
            let count = collection.GetCount().ok()?;
            for i in 0..count {
                let Ok(dev) = collection.Item(i) else {
                    continue;
                };
                let Ok(id_pwstr) = dev.GetId() else {
                    continue;
                };
                let id = id_pwstr.to_string().unwrap_or_default();
                CoTaskMemFree(Some(id_pwstr.0.cast()));
                if id.is_empty() {
                    continue;
                }
                let name = dev
                    .OpenPropertyStore(STGM_READ)
                    .ok()
                    .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName).ok())
                    .map(|pv| pv.to_string())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| id.clone());
                out.push(AudioOutputDevice { id, name });
            }
            Some(())
        })();
        if should_uninit {
            CoUninitialize();
        }
    }
    out
}

fn get_default_audio_output_id() -> Option<String> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = init.is_ok();
        let res = (|| -> Option<String> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
            let dev = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()?;
            let id_pwstr = dev.GetId().ok()?;
            let id = id_pwstr.to_string().ok()?;
            CoTaskMemFree(Some(id_pwstr.0.cast()));
            if id.is_empty() { None } else { Some(id) }
        })();
        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

pub fn set_default_audio_output_device(device_id: &str) -> bool {
    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

    #[repr(C)]
    struct IPolicyConfigVtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32,
        _pad: [usize; 10],
        set_default_endpoint:
            unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR, ERole) -> windows::core::HRESULT,
    }

    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = init.is_ok();
        let mut ok = false;
        let mut raw_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        if let Ok(unk) = windows::Win32::System::Com::CoCreateInstance::<_, windows::core::IUnknown>(
            &CLSID_POLICY_CONFIG,
            None,
            CLSCTX_INPROC_SERVER,
        ) {
            if unk.query(&IID_POLICY_CONFIG, &mut raw_ptr).is_ok() && !raw_ptr.is_null() {
                let vtbl = *(raw_ptr as *const *const IPolicyConfigVtbl);
                let dev_w = HSTRING::from(device_id);
                let r1 = ((*vtbl).set_default_endpoint)(raw_ptr, PCWSTR(dev_w.as_ptr()), eConsole);
                let r2 = ((*vtbl).set_default_endpoint)(raw_ptr, PCWSTR(dev_w.as_ptr()), eMultimedia);
                let _ = ((*vtbl).set_default_endpoint)(raw_ptr, PCWSTR(dev_w.as_ptr()), eCommunications);
                ((*vtbl).release)(raw_ptr);
                ok = r1.is_ok() || r2.is_ok();
            }
        }
        if should_uninit {
            CoUninitialize();
        }
        ok
    }
}

pub fn activate_game_audio_device(entry_id: &str, device_id: &str) -> bool {
    let guard_lock = AUDIO_DEVICE_STATE.get_or_init(|| Mutex::new(AudioDeviceGuard::default()));
    let Ok(mut guard) = guard_lock.lock() else {
        return false;
    };
    if guard.previous_device_id.is_none() {
        guard.previous_device_id = get_default_audio_output_id();
    }
    let ok = set_default_audio_output_device(device_id);
    if ok {
        guard.active_entries.insert(entry_id.to_string());
    }
    ok
}

pub fn release_game_audio_device(entry_id: &str) -> bool {
    let Some(guard_lock) = AUDIO_DEVICE_STATE.get() else {
        return false;
    };
    let Ok(mut guard) = guard_lock.lock() else {
        return false;
    };
    if !guard.active_entries.remove(entry_id) {
        return false;
    }
    if guard.active_entries.is_empty() {
        if let Some(prev) = guard.previous_device_id.take() {
            return set_default_audio_output_device(&prev);
        }
    }
    false
}

pub fn restore_audio_device_if_active() {
    let Some(guard_lock) = AUDIO_DEVICE_STATE.get() else {
        return;
    };
    if let Ok(mut guard) = guard_lock.lock() {
        guard.active_entries.clear();
        if let Some(prev) = guard.previous_device_id.take() {
            let _ = set_default_audio_output_device(&prev);
        }
    }
}

pub fn parse_cli_launch_arg() -> Option<String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].trim();
        if a.eq_ignore_ascii_case("--launch") || a.eq_ignore_ascii_case("-l") {
            if let Some(next) = args.get(i + 1) {
                let id = next.trim();
                if !id.is_empty() {
                    return Some(id.to_string());
                }
            }
        } else if let Some(rest) = a.strip_prefix("--launch=") {
            let id = rest.trim();
            if !id.is_empty() {
                return Some(id.to_string());
            }
        } else if a.to_ascii_lowercase().starts_with("prismdeck://launch/") {
            let raw = &a["prismdeck://launch/".len()..];
            let trimmed = raw.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                return Some(trimmed.replace("%20", " "));
            }
        }
        i += 1;
    }
    None
}

pub fn is_uri_protocol_registered() -> bool {
    unsafe {
        let subkey = HSTRING::from(format!("{URI_CLASSES_ROOT}\\shell\\open\\command"));
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut key).is_err() {
            return false;
        }
        let mut size: u32 = 0;
        let ok = RegQueryValueExW(key, PCWSTR::null(), None, None, None, Some(&mut size)).is_ok()
            && size > 0;
        let _ = RegCloseKey(key);
        ok
    }
}

fn reg_set_hkcu_sz(subkey_path: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
    unsafe {
        let sk = HSTRING::from(subkey_path);
        let mut key = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sk.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW failed: {e}"))?;
        let wide: Vec<u16> = data.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
        let vn_hstring = value_name.map(HSTRING::from);
        let vn_ptr = match &vn_hstring {
            Some(h) => PCWSTR(h.as_ptr()),
            None => PCWSTR::null(),
        };
        let res = RegSetValueExW(key, vn_ptr, 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(key);
        res.ok().map_err(|e| format!("RegSetValueExW failed: {e}"))
    }
}

pub fn register_uri_protocol() -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .to_string();
    reg_set_hkcu_sz(URI_CLASSES_ROOT, None, "URL:PrismDeck Protocol")?;
    reg_set_hkcu_sz(URI_CLASSES_ROOT, Some("URL Protocol"), "")?;
    reg_set_hkcu_sz(&format!("{URI_CLASSES_ROOT}\\DefaultIcon"), None, &format!("\"{exe}\",0"))?;
    reg_set_hkcu_sz(&format!("{URI_CLASSES_ROOT}\\shell\\open\\command"), None, &format!("\"{exe}\" \"%1\""))?;
    Ok(())
}

pub fn unregister_uri_protocol() -> Result<(), String> {
    unsafe {
        let sk = HSTRING::from(URI_CLASSES_ROOT);
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()));
        Ok(())
    }
}

pub fn browse_save_backup_zip(owner_hwnd: isize) -> Option<PathBuf> {
    unsafe {
        let mut file_buf = vec![0u16; 1024];
        let default_name: Vec<u16> = "prismdeck-backup.zip".encode_utf16().collect();
        file_buf[..default_name.len()].copy_from_slice(&default_name);
        let filter: Vec<u16> = "PrismDeck Backup (*.zip)\0*.zip\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let def_ext = HSTRING::from("zip");
        let title = HSTRING::from("Export Portable Backup - PrismDeck");
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd_from_isize(owner_hwnd),
            lpstrFilter: PCWSTR(filter.as_ptr()),
            nFilterIndex: 1,
            lpstrFile: PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            lpstrDefExt: PCWSTR(def_ext.as_ptr()),
            Flags: OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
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

pub fn browse_open_backup_zip(owner_hwnd: isize) -> Option<PathBuf> {
    unsafe {
        let mut file_buf = vec![0u16; 1024];
        let filter: Vec<u16> = "PrismDeck Backup (*.zip)\0*.zip\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = HSTRING::from("Import Portable Backup - PrismDeck");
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

const BRAND_LOGO_PNG: &[u8] = include_bytes!("../assets/prismdeck-logo.png");

/// Acquires a single-instance mutex. If another PrismDeck is already running,
/// forwards any CLI launch target via `WM_COPYDATA` (or wakes/toggles that instance)
/// and returns `false`.
pub fn acquire_single_instance_or_wake(launch_target: Option<&str>) -> bool {
    unsafe {
        let Ok(mutex) = CreateMutexW(None, false, w!("Local\\PrismDeckSingleInstance")) else {
            return true;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex);
            if let Ok(existing) = FindWindowW(w!("PrismDeckTrayWnd"), PCWSTR::null()) {
                if !existing.0.is_null() {
                    if let Some(target_id) = launch_target {
                        let bytes = target_id.as_bytes();
                        let cds = COPYDATASTRUCT {
                            dwData: COPYDATA_LAUNCH_MAGIC,
                            cbData: bytes.len() as u32,
                            lpData: bytes.as_ptr() as *mut core::ffi::c_void,
                        };
                        let _ = SendMessageW(
                            existing,
                            WM_COPYDATA,
                            WPARAM(0),
                            LPARAM(&cds as *const COPYDATASTRUCT as isize),
                        );
                    } else {
                        let _ = PostMessageW(existing, WM_WAKE_EXISTING, WPARAM(0), LPARAM(0));
                    }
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

/// Queries the effective DPI scale for the monitor containing `(x, y)` via
/// `shcore.dll!GetDpiForMonitor` (Windows 8.1+ / 10 / 11), falling back to
/// [`system_dpi_scale`] if unavailable.
pub fn monitor_dpi_scale_for_point(x: i32, y: i32) -> f32 {
    use windows::core::s;
    use windows::Win32::Graphics::Gdi::HMONITOR;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    const MDT_EFFECTIVE_DPI: u32 = 0;
    type FarProc = unsafe extern "system" fn() -> isize;
    type GetDpiForMonitorFn = unsafe extern "system" fn(HMONITOR, u32, *mut u32, *mut u32) -> i32;

    unsafe {
        let pt = POINT { x, y };
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if mon.0.is_null() {
            return system_dpi_scale();
        }
        if let Ok(shcore) = LoadLibraryW(w!("shcore.dll")) {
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

pub fn apply_tool_window_style(hwnd_raw: isize, show_in_streams: bool) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_raw);
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let desired = ex_style | (WS_EX_TOOLWINDOW.0 as isize);
        if desired != ex_style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
        }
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
        let filter: Vec<u16> = "Games & Shortcuts (*.exe;*.lnk;*.url)\0*.exe;*.lnk;*.url\0Executables (*.exe)\0*.exe\0Shortcuts (*.lnk;*.url)\0*.lnk;*.url\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = HSTRING::from("Add Game or Launcher - PrismDeck");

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

/// Opens the official GitHub Releases page manually in the default browser (zero background HTTP).
pub fn open_releases_page() {
    unsafe {
        let url = HSTRING::from(RELEASES_URL);
        let _ = ShellExecuteW(
            HWND::default(),
            w!("open"),
            PCWSTR(url.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Lists immediate subkey names under `HKLM\<subkey_path>` (used for GOG & Ubisoft game scanners).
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
            let endpoints = enumerator
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                .ok()?;
            let ep_count = endpoints.GetCount().ok()?;

            let mut target_vols: Vec<ISimpleAudioVolume> = Vec::new();
            let mut any_unmuted = false;

            for ep_i in 0..ep_count {
                let Ok(device) = endpoints.Item(ep_i) else {
                    continue;
                };
                let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_INPROC_SERVER, None) else {
                    continue;
                };
                let Ok(sessions) = manager.GetSessionEnumerator() else {
                    continue;
                };
                let Ok(count) = sessions.GetCount() else {
                    continue;
                };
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

/// Updates the optional Quick-Resume global hotkey (e.g. Alt+Shift+G) on the shell thread.
pub fn rebind_quick_resume_hotkey(enabled: bool, hk: HotkeyConfig) {
    let st = RESUME_HOTKEY_STATE.get_or_init(|| Mutex::new((enabled, hk)));
    if let Ok(mut g) = st.lock() {
        *g = (enabled, hk);
    }
    if let Some(&raw) = TRAY_HWND.get() {
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(hwnd_from_isize(raw), WM_REBIND_RESUME_HOTKEY, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Opens either a file (with default app, e.g. `.ini`) or a folder in Explorer.
pub fn open_path_or_file(path_str: &str) -> bool {
    let trimmed = path_str.trim().trim_matches('"');
    if trimmed.is_empty() {
        return false;
    }
    let p = Path::new(trimmed);
    if !p.exists() {
        return false;
    }
    if p.is_dir() {
        return open_folder_path(trimmed);
    }
    unsafe {
        let path_w = HSTRING::from(trimmed);
        let res = ShellExecuteW(
            HWND::default(),
            w!("open"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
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

            if let Some(st) = RESUME_HOTKEY_STATE.get() {
                if let Ok(g) = st.lock() {
                    if g.0 {
                        let _ = RegisterHotKey(hwnd, RESUME_HOTKEY_ID, hk_modifiers(g.1), g.1.vk);
                    }
                }
            }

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
                    let suppress = SUPPRESS_HOTKEY_FULLSCREEN.load(AtomicOrdering::Relaxed)
                        && is_exclusive_fullscreen();
                    if !suppress {
                        if let Some(cb) = ACTION_CB.get() {
                            cb(ShellAction::Toggle);
                        }
                    }
                } else if msg.message == WM_HOTKEY && msg.wParam.0 == RESUME_HOTKEY_ID as usize {
                    let suppress = SUPPRESS_HOTKEY_FULLSCREEN.load(AtomicOrdering::Relaxed)
                        && is_exclusive_fullscreen();
                    if !suppress {
                        if let Some(cb) = ACTION_CB.get() {
                            cb(ShellAction::QuickResume);
                        }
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
                } else if msg.message == WM_REBIND_RESUME_HOTKEY {
                    let _ = UnregisterHotKey(hwnd, RESUME_HOTKEY_ID);
                    if let Some(st) = RESUME_HOTKEY_STATE.get() {
                        if let Ok(g) = st.lock() {
                            if g.0 {
                                let _ = RegisterHotKey(hwnd, RESUME_HOTKEY_ID, hk_modifiers(g.1), g.1.vk);
                            }
                        }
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
            let _ = UnregisterHotKey(hwnd, RESUME_HOTKEY_ID);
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
        WM_COPYDATA => {
            let cds_ptr = lparam.0 as *const COPYDATASTRUCT;
            if !cds_ptr.is_null() {
                let cds = &*cds_ptr;
                if cds.dwData == COPYDATA_LAUNCH_MAGIC
                    && !cds.lpData.is_null()
                    && cds.cbData > 0
                    && cds.cbData <= 4096
                {
                    let slice = std::slice::from_raw_parts(
                        cds.lpData as *const u8,
                        cds.cbData as usize,
                    );
                    if let Ok(target_id) = std::str::from_utf8(slice) {
                        let cleaned = target_id.trim().to_string();
                        if !cleaned.is_empty() {
                            if let Some(cb) = ACTION_CB.get() {
                                cb(ShellAction::LaunchGame(cleaned));
                            }
                        }
                    }
                }
            }
            LRESULT(1)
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
        WM_DESTROY => {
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
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    let stem = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Game");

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
                config_dir: None,
                notes: String::new(),
                run_as_admin: false,
                high_priority: false,
                save_dir: None,
                auto_close_launcher: None,
                pre_launch_cmd: None,
                post_exit_cmd: None,
                auto_high_perf_power: false,
                audio_output_device_id: None,
                audio_output_device_name: None,
                enable_hdr: false,
                disable_fso: false,
                display_mode: None,
                cpu_affinity_mask: None,
                companion_app: None,
                companion_close_on_exit: false,
                focus_audio: false,
                auto_backup_saves: false,
                total_play_secs: 0,
                last_played_unix: None,
                launch_count: 0,
            })
        }
        "lnk" => resolve_lnk(path, stem),
        "url" => resolve_url(path, stem),
        _ => None,
    }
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
                config_dir: None,
                notes: String::new(),
                run_as_admin: false,
                high_priority: false,
                save_dir: None,
                auto_close_launcher: None,
                pre_launch_cmd: None,
                post_exit_cmd: None,
                auto_high_perf_power: false,
                audio_output_device_id: None,
                audio_output_device_name: None,
                enable_hdr: false,
                disable_fso: false,
                display_mode: None,
                cpu_affinity_mask: None,
                companion_app: None,
                companion_close_on_exit: false,
                focus_audio: false,
                auto_backup_saves: false,
                total_play_secs: 0,
                last_played_unix: None,
                launch_count: 0,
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
        config_dir: None,
        notes: String::new(),
        run_as_admin: false,
        high_priority: false,
        save_dir: None,
        auto_close_launcher: None,
        pre_launch_cmd: None,
        post_exit_cmd: None,
        auto_high_perf_power: false,
        audio_output_device_id: None,
        audio_output_device_name: None,
        enable_hdr: false,
        disable_fso: false,
        display_mode: None,
        cpu_affinity_mask: None,
        companion_app: None,
        companion_close_on_exit: false,
        focus_audio: false,
        auto_backup_saves: false,
        total_play_secs: 0,
        last_played_unix: None,
        launch_count: 0,
    })
}

pub fn launch_entry(entry: &GameEntry) -> Result<LaunchResult, String> {
    let override_exe = entry
        .tracked_process
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());

    if entry.is_uri || is_uri_target(&entry.target) {
        let verb = if entry.run_as_admin {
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
    if let Some(mask) = entry.cpu_affinity_mask {
        if mask > 0 {
            let _ = crate::sys_auto::apply_cpu_affinity_by_pid(child.id(), mask);
        }
    }
    let job = assign_to_new_job(&child);

    Ok(LaunchResult { job, tracked_exe })
}

/// Terminates all processes matching a tracked executable name (used by the
/// Now Playing HUD Force Kill button for frozen games).
pub fn force_kill_by_exe_name(exe_name: &str) -> u32 {
    let needle = exe_name.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return 0;
    }
    let mut killed = 0u32;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return 0;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let name = utf16_z_to_string(&entry.szExeFile).to_ascii_lowercase();
                if name == needle && entry.th32ProcessID != 0 {
                    if let Ok(proc_h) = OpenProcess(PROCESS_TERMINATE, false, entry.th32ProcessID) {
                        if TerminateProcess(proc_h, 1).is_ok() {
                            killed += 1;
                        }
                        let _ = CloseHandle(proc_h);
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    killed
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
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    unsafe {
        let crypt = LoadLibraryW(w!("crypt32.dll")).ok()?;
        let kern = LoadLibraryW(w!("kernel32.dll")).ok()?;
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
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    if ciphertext.is_empty() {
        return None;
    }
    unsafe {
        let crypt = LoadLibraryW(w!("crypt32.dll")).ok()?;
        let kern = LoadLibraryW(w!("kernel32.dll")).ok()?;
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
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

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
                let hid = LoadLibraryW(w!("hid.dll")).ok()?;
                let setup = LoadLibraryW(w!("setupapi.dll")).ok()?;
                let kern = LoadLibraryW(w!("kernel32.dll")).ok()?;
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
