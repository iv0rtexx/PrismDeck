//! Phase 2: Per-Game Windows & Display Automation
//! - Ref-counted Windows HDR toggle (`DisplayConfigSetDeviceInfo`)
//! - Disable Fullscreen Optimizations (`AppCompatFlags\Layers`)
//! - Ref-counted Display Mode override (`ChangeDisplaySettingsExW`)
//! - CPU Core Affinity (`SetProcessAffinityMask`)
//! - Gameplay-only Win-Key Lock (`WH_KEYBOARD_LL`) & Prevent Sleep (`SetThreadExecutionState`)

use crate::storage::DisplayModeOverride;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes,
    QueryDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
    DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{CloseHandle, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplaySettingsW, CDS_FULLSCREEN, CDS_RESET, DEVMODEW,
    DISP_CHANGE_SUCCESSFUL, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH,
    ENUM_CURRENT_SETTINGS,
};
use windows::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Threading::{
    OpenProcess, SetProcessAffinityMask, PROCESS_SET_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    HHOOK, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

// ============================================================================
// 1. Ref-Counted Windows HDR Toggle
// ============================================================================

#[derive(Default)]
struct HdrGuard {
    /// `(adapter_id_low, adapter_id_high, target_id, was_enabled)`
    saved_targets: Vec<(u32, i32, u32, bool)>,
    active_entries: HashSet<String>,
}

static HDR_STATE: OnceLock<Mutex<HdrGuard>> = OnceLock::new();

pub fn activate_hdr_for_game(entry_id: &str) -> bool {
    let lock = HDR_STATE.get_or_init(|| Mutex::new(HdrGuard::default()));
    let Ok(mut guard) = lock.lock() else {
        return false;
    };

    let mut any_set = false;
    unsafe {
        let mut num_paths: u32 = 0;
        let mut num_modes: u32 = 0;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut num_paths, &mut num_modes)
            .is_ok()
            && num_paths > 0
        {
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes as usize];
            if QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut num_paths,
                paths.as_mut_ptr(),
                &mut num_modes,
                modes.as_mut_ptr(),
                None,
            )
            .is_ok()
            {
                let capture_prev = guard.saved_targets.is_empty();
                for p in &paths[..num_paths as usize] {
                    let adapter = p.targetInfo.adapterId;
                    let target_id = p.targetInfo.id;
                    let mut info = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
                        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                            size: std::mem::size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
                            adapterId: adapter,
                            id: target_id,
                        },
                        ..Default::default()
                    };
                    if DisplayConfigGetDeviceInfo(&mut info.header) == 0 {
                        let bits = info.Anonymous.value;
                        let supported = (bits & 0x1) != 0;
                        let enabled = (bits & 0x2) != 0;
                        if supported {
                            if capture_prev {
                                guard.saved_targets.push((
                                    adapter.LowPart,
                                    adapter.HighPart,
                                    target_id,
                                    enabled,
                                ));
                            }
                            if !enabled {
                                let mut set_info = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE {
                                    header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                                        r#type: DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
                                        size: std::mem::size_of::<
                                            DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE,
                                        >() as u32,
                                        adapterId: adapter,
                                        id: target_id,
                                    },
                                    ..Default::default()
                                };
                                set_info.Anonymous.value = 1; // enableAdvancedColor = 1
                                if DisplayConfigSetDeviceInfo(&set_info.header) == 0 {
                                    any_set = true;
                                }
                            } else {
                                any_set = true;
                            }
                        }
                    }
                }
            }
        }
    }

    if any_set {
        guard.active_entries.insert(entry_id.to_string());
    }
    any_set
}

pub fn release_hdr_for_game(entry_id: &str) {
    let Some(lock) = HDR_STATE.get() else {
        return;
    };
    let Ok(mut guard) = lock.lock() else {
        return;
    };
    if !guard.active_entries.remove(entry_id) || !guard.active_entries.is_empty() {
        return;
    }
    restore_hdr_targets(&mut guard.saved_targets);
}

pub fn restore_hdr_if_active() {
    let Some(lock) = HDR_STATE.get() else {
        return;
    };
    if let Ok(mut guard) = lock.lock() {
        guard.active_entries.clear();
        restore_hdr_targets(&mut guard.saved_targets);
    }
}

fn restore_hdr_targets(saved: &mut Vec<(u32, i32, u32, bool)>) {
    for (low, high, target_id, was_enabled) in saved.drain(..) {
        unsafe {
            let mut set_info = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
                    size: std::mem::size_of::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>() as u32,
                    adapterId: windows::Win32::Foundation::LUID {
                        LowPart: low,
                        HighPart: high,
                    },
                    id: target_id,
                },
                ..Default::default()
            };
            set_info.Anonymous.value = if was_enabled { 1 } else { 0 };
            let _ = DisplayConfigSetDeviceInfo(&set_info.header);
        }
    }
}

// ============================================================================
// 2. Per-Game Disable Fullscreen Optimizations (FSO)
// ============================================================================

const APPCOMPAT_LAYERS_KEY: &str =
    "Software\\Microsoft\\Windows NT\\CurrentVersion\\AppCompatFlags\\Layers";
const FSO_FLAG: &str = "DISABLEDXMAXIMIZEDWINDOWEDMODE";

pub fn set_disable_fso_for_exe(exe_path: &str, disable: bool) -> Result<(), String> {
    let clean = exe_path.trim().trim_matches('"');
    if clean.is_empty() {
        return Err("No executable path".to_string());
    }
    unsafe {
        let sk = HSTRING::from(APPCOMPAT_LAYERS_KEY);
        let vn = HSTRING::from(clean);

        // Read existing flags if any
        let mut existing = String::new();
        let mut rkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), 0, KEY_READ, &mut rkey).is_ok() {
            let mut size: u32 = 0;
            if RegQueryValueExW(rkey, PCWSTR(vn.as_ptr()), None, None, None, Some(&mut size))
                .is_ok()
                && size > 0
            {
                let mut buf = vec![0u8; size as usize];
                if RegQueryValueExW(
                    rkey,
                    PCWSTR(vn.as_ptr()),
                    None,
                    None,
                    Some(buf.as_mut_ptr()),
                    Some(&mut size),
                )
                .is_ok()
                {
                    let u16s: Vec<u16> = buf
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect();
                    let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
                    existing = String::from_utf16_lossy(&u16s[..end]);
                }
            }
            let _ = RegCloseKey(rkey);
        }

        let mut tokens: Vec<String> = existing
            .split_whitespace()
            .filter(|t| !t.eq_ignore_ascii_case(FSO_FLAG) && *t != "~")
            .map(str::to_string)
            .collect();
        if disable {
            tokens.push(FSO_FLAG.to_string());
        }

        let mut wkey = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sk.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut wkey,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW failed: {e}"))?;

        let res = if tokens.is_empty() {
            let _ = RegDeleteValueW(wkey, PCWSTR(vn.as_ptr()));
            Ok(())
        } else {
            let value = format!("~ {}", tokens.join(" "));
            let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
            RegSetValueExW(wkey, PCWSTR(vn.as_ptr()), 0, REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("RegSetValueExW failed: {e}"))
        };
        let _ = RegCloseKey(wkey);
        res
    }
}

// ============================================================================
// 3. Ref-Counted Display Mode Override (Resolution / Refresh Rate)
// ============================================================================

#[derive(Default)]
struct DisplayModeGuard {
    previous_mode: Option<DEVMODEW>,
    active_entries: HashSet<String>,
}

static DISPLAY_MODE_STATE: OnceLock<Mutex<DisplayModeGuard>> = OnceLock::new();

pub fn activate_display_mode_for_game(entry_id: &str, mode: DisplayModeOverride) -> bool {
    if mode.width == 0 && mode.height == 0 && mode.refresh_hz == 0 {
        return false;
    }
    let lock = DISPLAY_MODE_STATE.get_or_init(|| Mutex::new(DisplayModeGuard::default()));
    let Ok(mut guard) = lock.lock() else {
        return false;
    };

    unsafe {
        let mut current = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if !EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut current).as_bool() {
            return false;
        }
        if guard.previous_mode.is_none() {
            guard.previous_mode = Some(current);
        }

        let mut desired = current;
        desired.dmFields = Default::default();
        if mode.width > 0 && mode.height > 0 {
            desired.dmPelsWidth = mode.width;
            desired.dmPelsHeight = mode.height;
            desired.dmFields |= DM_PELSWIDTH | DM_PELSHEIGHT;
        }
        if mode.refresh_hz > 0 {
            desired.dmDisplayFrequency = mode.refresh_hz;
            desired.dmFields |= DM_DISPLAYFREQUENCY;
        }
        let ok = ChangeDisplaySettingsExW(
            PCWSTR::null(),
            Some(&desired),
            None,
            CDS_FULLSCREEN,
            None,
        ) == DISP_CHANGE_SUCCESSFUL;
        if ok {
            guard.active_entries.insert(entry_id.to_string());
        }
        ok
    }
}

pub fn release_display_mode_for_game(entry_id: &str) {
    let Some(lock) = DISPLAY_MODE_STATE.get() else {
        return;
    };
    let Ok(mut guard) = lock.lock() else {
        return;
    };
    if !guard.active_entries.remove(entry_id) || !guard.active_entries.is_empty() {
        return;
    }
    if let Some(prev) = guard.previous_mode.take() {
        unsafe {
            let _ = ChangeDisplaySettingsExW(PCWSTR::null(), Some(&prev), None, CDS_RESET, None);
        }
    }
}

pub fn restore_display_mode_if_active() {
    let Some(lock) = DISPLAY_MODE_STATE.get() else {
        return;
    };
    if let Ok(mut guard) = lock.lock() {
        guard.active_entries.clear();
        if let Some(prev) = guard.previous_mode.take() {
            unsafe {
                let _ =
                    ChangeDisplaySettingsExW(PCWSTR::null(), Some(&prev), None, CDS_RESET, None);
            }
        }
    }
}

// ============================================================================
// 4. CPU Core Affinity
// ============================================================================

pub fn apply_cpu_affinity_by_pid(pid: u32, mask: usize) -> bool {
    if pid == 0 || mask == 0 {
        return false;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) else {
            return false;
        };
        let ok = SetProcessAffinityMask(handle, mask).is_ok();
        let _ = CloseHandle(handle);
        ok
    }
}

// ============================================================================
// 5. Gameplay-Only Win-Key Lock & Prevent Sleep
// ============================================================================

static WIN_KEY_LOCK_ACTIVE: AtomicBool = AtomicBool::new(false);
static WIN_KEY_HOOK_THREAD: OnceLock<Mutex<Option<u32>>> = OnceLock::new();
static PREVENT_SLEEP_ACTIVE: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn win_key_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && WIN_KEY_LOCK_ACTIVE.load(Ordering::Relaxed) {
        let msg = wparam.0 as u32;
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            // VK_LWIN = 0x5B, VK_RWIN = 0x5C
            if kb.vkCode == 0x5B || kb.vkCode == 0x5C {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

/// Installs/removes the low-level Win-Key lock hook dynamically so there is ZERO hook
/// overhead when no game is running or the setting is disabled.
pub fn sync_win_key_lock(active: bool) {
    let was = WIN_KEY_LOCK_ACTIVE.swap(active, Ordering::SeqCst);
    if active == was {
        return;
    }
    let tid_lock = WIN_KEY_HOOK_THREAD.get_or_init(|| Mutex::new(None));
    if active {
        let guard = match tid_lock.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if guard.is_some() {
            return;
        }
        let tid_lock_ref = tid_lock;
        let _ = std::thread::Builder::new()
            .name("prismdeck-winkey-lock".to_string())
            .spawn(move || unsafe {
                let tid = windows::Win32::System::Threading::GetCurrentThreadId();
                if let Ok(mut g) = tid_lock_ref.lock() {
                    *g = Some(tid);
                }
                if let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(win_key_ll_proc), None, 0)
                {
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        if !WIN_KEY_LOCK_ACTIVE.load(Ordering::Relaxed) {
                            break;
                        }
                    }
                    let _ = UnhookWindowsHookEx(hook);
                }
                if let Ok(mut g) = tid_lock_ref.lock() {
                    *g = None;
                }
            });
        // Mark placeholder until thread stores real tid
        drop(guard);
    } else if let Ok(mut guard) = tid_lock.lock() {
        if let Some(tid) = guard.take() {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Keeps the display and system awake while a tracked game is running (controller-only sessions).
pub fn sync_prevent_sleep(active: bool) {
    let was = PREVENT_SLEEP_ACTIVE.swap(active, Ordering::SeqCst);
    if active == was {
        return;
    }
    unsafe {
        if active {
            let _ =
                SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
        } else {
            let _ = SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}

/// Unconditionally restores all Phase 2 & 3 automation state on PrismDeck exit.
pub fn restore_all_on_exit() {
    sync_win_key_lock(false);
    sync_prevent_sleep(false);
    restore_hdr_if_active();
    restore_display_mode_if_active();
    restore_focus_audio_if_active();
}

// ============================================================================
// 6. Phase 3: Focus Audio (Duck non-game sessions to 15% and restore on exit)
// ============================================================================

#[derive(Default)]
struct FocusAudioGuard {
    /// Saved original master volume per PID before ducking
    saved_volumes: HashMap<u32, f32>,
    active_entries: HashSet<String>,
}

static FOCUS_AUDIO_STATE: OnceLock<Mutex<FocusAudioGuard>> = OnceLock::new();

pub fn activate_focus_audio_for_game(entry_id: &str, game_exe: Option<&str>) -> bool {
    let lock = FOCUS_AUDIO_STATE.get_or_init(|| Mutex::new(FocusAudioGuard::default()));
    let Ok(mut guard) = lock.lock() else {
        return false;
    };

    let our_pid = std::process::id();
    let game_exe_lower = game_exe.map(|s| s.trim().to_ascii_lowercase());
    let mut ducked_any = false;

    unsafe {
        use windows::Win32::Media::Audio::{
            eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
            ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        };
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        };

        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = init.is_ok();
        let _ = (|| -> Option<()> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
            let endpoints = enumerator
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                .ok()?;
            let ep_count = endpoints.GetCount().ok()?;
            for ep_i in 0..ep_count {
                let Ok(dev) = endpoints.Item(ep_i) else { continue };
                let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_INPROC_SERVER, None) else { continue };
                let Ok(sessions) = mgr.GetSessionEnumerator() else { continue };
                let Ok(count) = sessions.GetCount() else { continue };
                for i in 0..count {
                    let Ok(ctrl) = sessions.GetSession(i) else { continue };
                    let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else { continue };
                    let Ok(pid) = ctrl2.GetProcessId() else { continue };
                    if pid == 0 || pid == our_pid {
                        continue;
                    }
                    if let Some(ref gexe) = game_exe_lower {
                        if let Some(p_name) = exe_name_for_pid(pid) {
                            if p_name == *gexe {
                                continue;
                            }
                        }
                    }
                    if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                        if let Ok(cur_vol) = vol.GetMasterVolume() {
                            if cur_vol > 0.16 {
                                guard.saved_volumes.entry(pid).or_insert(cur_vol);
                                let _ = vol.SetMasterVolume((cur_vol * 0.15).clamp(0.05, 0.15), std::ptr::null());
                                ducked_any = true;
                            }
                        }
                    }
                }
            }
            Some(())
        })();
        if should_uninit {
            CoUninitialize();
        }
    }

    guard.active_entries.insert(entry_id.to_string());
    ducked_any || !guard.saved_volumes.is_empty()
}

pub fn release_focus_audio_for_game(entry_id: &str) {
    let Some(lock) = FOCUS_AUDIO_STATE.get() else { return };
    let Ok(mut guard) = lock.lock() else { return };
    if !guard.active_entries.remove(entry_id) || !guard.active_entries.is_empty() {
        return;
    }
    restore_ducked_volumes(&mut guard.saved_volumes);
}

pub fn restore_focus_audio_if_active() {
    let Some(lock) = FOCUS_AUDIO_STATE.get() else { return };
    if let Ok(mut guard) = lock.lock() {
        guard.active_entries.clear();
        restore_ducked_volumes(&mut guard.saved_volumes);
    }
}

fn restore_ducked_volumes(saved: &mut HashMap<u32, f32>) {
    if saved.is_empty() {
        return;
    }
    let to_restore = std::mem::take(saved);
    unsafe {
        use windows::Win32::Media::Audio::{
            eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
            ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        };
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        };
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = init.is_ok();
        let _ = (|| -> Option<()> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
            let endpoints = enumerator
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                .ok()?;
            let ep_count = endpoints.GetCount().ok()?;
            for ep_i in 0..ep_count {
                let Ok(dev) = endpoints.Item(ep_i) else { continue };
                let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_INPROC_SERVER, None) else { continue };
                let Ok(sessions) = mgr.GetSessionEnumerator() else { continue };
                let Ok(count) = sessions.GetCount() else { continue };
                for i in 0..count {
                    let Ok(ctrl) = sessions.GetSession(i) else { continue };
                    let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else { continue };
                    let Ok(pid) = ctrl2.GetProcessId() else { continue };
                    if let Some(&orig) = to_restore.get(&pid) {
                        if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                            let _ = vol.SetMasterVolume(orig.clamp(0.0, 1.0), std::ptr::null());
                        }
                    }
                }
            }
            Some(())
        })();
        if should_uninit {
            CoUninitialize();
        }
    }
}

fn exe_name_for_pid(pid: u32) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::System::Threading::{
        QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        std::path::Path::new(&full)
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
    }
}

/// Returns the current system master audio peak level `[0.0..1.0]` via `IAudioMeterInformation`.
/// Caller MUST only invoke while the Dock is visible (zero polling during `SW_HIDE`!).
pub fn get_audio_peak_level() -> f32 {
    unsafe {
        use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
        use windows::Win32::Media::Audio::{
            eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
        };
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        };
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = init.is_ok();
        let peak = (|| -> Option<f32> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
            let dev = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()?;
            let meter: IAudioMeterInformation = dev.Activate(CLSCTX_INPROC_SERVER, None).ok()?;
            meter.GetPeakValue().ok()
        })()
        .unwrap_or(0.0);
        if should_uninit {
            CoUninitialize();
        }
        peak.clamp(0.0, 1.0)
    }
}
