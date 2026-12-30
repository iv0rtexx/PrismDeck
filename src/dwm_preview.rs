//! Process-identity running app detection and live Windows DWM thumbnail hover previews.
//!
//! # Zero-Idle Guarantee
//! `RunningWindowIndex::poll_if_due()` is invoked only while the dock is open and visible;
//! zero enumeration occurs while hidden (`SW_HIDE`). `DwmThumbnailController` unregisters its
//! DWM handle immediately whenever the hover leaves, a menu opens, or the dock hides.
//!
//! # Identity Matching
//! Matches running windows by full executable path (`QueryFullProcessImageNameW`) or a
//! verified game-specific install folder (`is_safe_game_install_dir`), avoiding false matches
//! on generic bare `.exe` names. Bare process-name matching is used only for URI-launched
//! store entries (`is_uri == true`) with an explicit `tracked_process`.

use crate::storage::GameEntry;
use crate::win_utils::{hwnd_from_isize, is_safe_game_install_dir};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail,
    DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWMWA_CLOAKED,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow, ShowWindow, GWL_EXSTYLE, SW_RESTORE,
    WS_EX_TOOLWINDOW,
};

#[derive(Debug, Clone)]
pub struct RunningWindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub full_image_path: String,
    pub is_minimized: bool,
}

#[derive(Debug, Clone)]
pub struct MatchedAppWindows {
    pub primary_hwnd: isize,
    pub primary_title: String,
    pub window_count: usize,
}

pub struct RunningWindowIndex {
    pub matched_by_entry: HashMap<String, MatchedAppWindows>,
    last_poll: Option<Instant>,
}

impl Default for RunningWindowIndex {
    fn default() -> Self {
        Self::new()
    }
}

impl RunningWindowIndex {
    pub fn new() -> Self {
        Self {
            matched_by_entry: HashMap::new(),
            last_poll: None,
        }
    }

    pub fn clear_on_hide(&mut self) {
        self.last_poll = None;
    }

    /// Refreshes running-window matches at most once every 1.2 seconds while visible.
    pub fn poll_if_due(&mut self, our_hwnd: isize, entries: &[GameEntry]) {
        let now = Instant::now();
        if let Some(last) = self.last_poll {
            if now.saturating_duration_since(last) < Duration::from_millis(1200) {
                return;
            }
        }
        self.last_poll = Some(now);
        let windows = enumerate_running_windows(our_hwnd);
        let mut next: HashMap<String, MatchedAppWindows> = HashMap::new();
        for entry in entries {
            if entry.category.is_separator() {
                continue;
            }
            let hits = match_entry_windows(entry, &windows);
            if let Some(first) = hits.first() {
                // Prefer a non-minimized window as primary preview/focus target when available
                let chosen = hits
                    .iter()
                    .find(|w| !w.is_minimized)
                    .copied()
                    .unwrap_or(first);
                next.insert(
                    entry.id.clone(),
                    MatchedAppWindows {
                        primary_hwnd: chosen.hwnd,
                        primary_title: chosen.title.clone(),
                        window_count: hits.len(),
                    },
                );
            }
        }
        self.matched_by_entry = next;
    }
}

/// Normalizes a Windows path for case-insensitive exact/prefix matching.
pub fn normalize_win_path(raw: &str) -> String {
    raw.trim()
        .trim_matches('"')
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

/// Returns true if a directory leaf looks like a nested runtime/versioned subfolder
/// (e.g. `app-1.0.9275`, `phoenix-2.0.1`, `Binaries`, `Win64`, `Application`, `current`).
fn is_nested_version_or_bin_leaf(leaf_lower: &str) -> bool {
    matches!(
        leaf_lower,
        "win64"
            | "win32"
            | "binaries"
            | "bin"
            | "x64"
            | "x86"
            | "application"
            | "current"
            | "launcher"
            | "client"
            | "runtime"
            | "resources"
            | "app"
    ) || leaf_lower.starts_with("app-")
        || leaf_lower.starts_with("phoenix-")
        || leaf_lower.starts_with("version-")
        || (leaf_lower.starts_with('v')
            && leaf_lower.len() >= 2
            && leaf_lower
                .as_bytes()
                .get(1)
                .map(|b| b.is_ascii_digit())
                .unwrap_or(false))
}

/// Collects a safe directory prefix plus up to 3 safe ancestor roots above versioned/bin subfolders.
fn push_safe_dir_candidates(start: &Path, out: &mut Vec<String>) {
    let mut cur = start;
    for step in 0..4 {
        if is_safe_game_install_dir(cur) {
            let mut norm = normalize_win_path(&cur.to_string_lossy());
            norm.push('\\');
            if !out.contains(&norm) {
                out.push(norm);
            }
        }
        let leaf = cur
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if step < 3 && is_nested_version_or_bin_leaf(&leaf) {
            if let Some(up) = cur.parent() {
                cur = up;
                continue;
            }
        }
        break;
    }
}

/// Extracts `<App.exe>` from Squirrel-style arguments like `--processStart Discord.exe`.
fn parse_process_start_arg(args: &str) -> Option<String> {
    let tokens: Vec<&str> = args.split_whitespace().collect();
    for (i, tok) in tokens.iter().enumerate() {
        let lower = tok.to_ascii_lowercase();
        if lower == "--processstart" || lower == "--process-start" {
            if let Some(next) = tokens.get(i + 1) {
                let clean = next.trim_matches('"').trim_matches('\'').to_ascii_lowercase();
                if clean.ends_with(".exe") {
                    return Some(clean);
                }
            }
        } else if let Some(rest) = lower
            .strip_prefix("--processstart=")
            .or_else(|| lower.strip_prefix("--process-start="))
        {
            let clean = rest.trim_matches('"').trim_matches('\'').to_string();
            if clean.ends_with(".exe") {
                return Some(clean);
            }
        }
    }
    None
}

/// Rejects generic launcher/runtime filenames from bare filename fallback matching.
fn is_generic_bare_exe(exe_lower: &str) -> bool {
    let stem = exe_lower.strip_suffix(".exe").unwrap_or(exe_lower);
    if stem.len() < 4 {
        return true;
    }
    matches!(
        exe_lower,
        "launcher.exe"
            | "update.exe"
            | "updater.exe"
            | "game.exe"
            | "client.exe"
            | "bootstrapper.exe"
            | "setup.exe"
            | "installer.exe"
            | "uninstall.exe"
            | "unins000.exe"
            | "start.exe"
            | "main.exe"
            | "app.exe"
            | "runner.exe"
            | "helper.exe"
            | "host.exe"
            | "stub.exe"
            | "play.exe"
            | "run.exe"
            | "nw.exe"
            | "electron.exe"
            | "java.exe"
            | "javaw.exe"
            | "python.exe"
            | "pythonw.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "conhost.exe"
            | "explorer.exe"
            | "rundll32.exe"
            | "msiexec.exe"
            | "applicationframehost.exe"
    )
}

/// Matches running top-level windows to `entry` in three tiers:
/// 1. Exact executable path (`entry.target == full_image_path`).
/// 2. Any verified app/game install root from `target`, `working_dir`, or `icon_path`,
///    walking up out of versioned/bin subfolders (`app-*`, `phoenix-*`, `Binaries\Win64`, etc.).
/// 3. Fallback filename match (ONLY if tiers 1-2 found nothing) for explicit `tracked_process`,
///    Squirrel `--processStart <App.exe>`, WindowsApps/MSIX aliases, and specific non-generic
///    app binaries (e.g. `discord.exe`, `spotify.exe`, `whatsapp.exe`).
pub fn match_entry_windows<'a>(
    entry: &GameEntry,
    windows: &'a [RunningWindowInfo],
) -> Vec<&'a RunningWindowInfo> {
    let target_norm = normalize_win_path(&entry.target);
    let exact_target = if !entry.is_uri && target_norm.ends_with(".exe") {
        Some(target_norm.clone())
    } else {
        None
    };

    let mut safe_dir_prefixes: Vec<String> = Vec::new();
    if !entry.is_uri {
        if let Some(parent) = Path::new(&entry.target).parent() {
            push_safe_dir_candidates(parent, &mut safe_dir_prefixes);
        }
        if let Some(wd) = entry.working_dir.as_deref().filter(|s| !s.trim().is_empty()) {
            push_safe_dir_candidates(Path::new(wd), &mut safe_dir_prefixes);
        }
    }
    if let Some(ip) = entry.icon_path.as_deref().filter(|s| !s.trim().is_empty()) {
        if let Some(parent) = Path::new(ip).parent() {
            push_safe_dir_candidates(parent, &mut safe_dir_prefixes);
        }
    }

    // Tier 1 & Tier 2: exact full path or verified app/game install root prefix.
    let mut out = Vec::new();
    for win in windows {
        let wpath = normalize_win_path(&win.full_image_path);
        if wpath.is_empty() {
            continue;
        }
        let exact_hit = exact_target.as_deref() == Some(wpath.as_str());
        let dir_hit = safe_dir_prefixes
            .iter()
            .any(|pref| wpath.starts_with(pref.as_str()));
        if exact_hit || dir_hit {
            out.push(win);
        }
    }
    if !out.is_empty() {
        return out;
    }

    // Tier 3: unambiguous exe-name fallback (handles Store/WindowsApps aliases, Squirrel
    // `--processStart`, URI entries with `tracked_process`, and relocated/updated apps)
    // while strictly rejecting generic launcher names like `launcher.exe` or `update.exe`.
    let mut candidate_exes: Vec<String> = Vec::new();
    if let Some(tp) = entry
        .tracked_process
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.ends_with(".exe"))
    {
        candidate_exes.push(tp);
    }
    if let Some(ps) = parse_process_start_arg(&entry.args) {
        if !is_generic_bare_exe(&ps) && !candidate_exes.contains(&ps) {
            candidate_exes.push(ps);
        }
    }
    let is_windowsapps_alias = target_norm.contains("\\microsoft\\windowsapps\\");
    if let Some(en) = entry
        .exe_name
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.ends_with(".exe"))
    {
        if (is_windowsapps_alias || !is_generic_bare_exe(&en)) && !candidate_exes.contains(&en) {
            candidate_exes.push(en);
        }
    } else if !entry.is_uri && target_norm.ends_with(".exe") {
        if let Some(fname) = Path::new(&target_norm)
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
        {
            if (is_windowsapps_alias || !is_generic_bare_exe(&fname))
                && !candidate_exes.contains(&fname)
            {
                candidate_exes.push(fname);
            }
        }
    }

    if candidate_exes.is_empty() {
        return out;
    }

    for win in windows {
        let wpath = normalize_win_path(&win.full_image_path);
        if wpath.is_empty() {
            continue;
        }
        let Some(wfname) = Path::new(&wpath).file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if candidate_exes
            .iter()
            .any(|cand| wfname.eq_ignore_ascii_case(cand))
        {
            out.push(win);
        }
    }
    out
}

/// Restores (if minimized) and focuses a running window by HWND.
pub fn focus_running_window(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = hwnd_from_isize(hwnd_raw);
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
        true
    }
}

struct EnumCtx {
    our_pid: u32,
    our_hwnd: isize,
    pid_path_cache: HashMap<u32, String>,
    out: Vec<RunningWindowInfo>,
}

unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumCtx);
    if hwnd.0 as isize == ctx.our_hwnd || !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if (ex & WS_EX_TOOLWINDOW.0) != 0 {
        return BOOL(1);
    }
    // Skip UWP suspended/cloaked virtual-desktop windows
    let mut cloaked: u32 = 0;
    let _ = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        (&mut cloaked as *mut u32).cast(),
        std::mem::size_of::<u32>() as u32,
    );
    if cloaked != 0 {
        return BOOL(1);
    }

    let mut title_buf = [0u16; 160];
    let tlen = GetWindowTextW(hwnd, &mut title_buf) as usize;
    if tlen == 0 {
        return BOOL(1);
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == ctx.our_pid {
        return BOOL(1);
    }

    let mut full_path = if let Some(cached) = ctx.pid_path_cache.get(&pid) {
        cached.clone()
    } else {
        let queried = query_process_image_path(pid).unwrap_or_default();
        ctx.pid_path_cache.insert(pid, queried.clone());
        queried
    };
    if full_path.is_empty() {
        return BOOL(1);
    }

    // For UWP/MSIX Store apps hosted inside `ApplicationFrameHost.exe` (e.g. WhatsApp,
    // Xbox, Calculator), resolve the real hosted `Windows.UI.Core.CoreWindow` process path
    // while keeping the outer top-level HWND for DWM thumbnail preview & focus.
    if full_path
        .to_ascii_lowercase()
        .ends_with("\\applicationframehost.exe")
    {
        if let Ok(core_hwnd) = FindWindowExW(
            hwnd,
            HWND::default(),
            w!("Windows.UI.Core.CoreWindow"),
            PCWSTR::null(),
        ) {
            if !core_hwnd.0.is_null() {
                let mut child_pid: u32 = 0;
                GetWindowThreadProcessId(core_hwnd, Some(&mut child_pid));
                if child_pid != 0 && child_pid != pid {
                    let child_path = if let Some(cached) = ctx.pid_path_cache.get(&child_pid) {
                        cached.clone()
                    } else {
                        let queried = query_process_image_path(child_pid).unwrap_or_default();
                        ctx.pid_path_cache.insert(child_pid, queried.clone());
                        queried
                    };
                    if !child_path.is_empty() {
                        full_path = child_path;
                    }
                }
            }
        }
    }

    let title = String::from_utf16_lossy(&title_buf[..tlen]);
    ctx.out.push(RunningWindowInfo {
        hwnd: hwnd.0 as isize,
        title,
        full_image_path: full_path,
        is_minimized: IsIconic(hwnd).as_bool(),
    });
    BOOL(1)
}

fn query_process_image_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(h);
        if ok && len > 0 {
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        } else {
            None
        }
    }
}

pub fn enumerate_running_windows(our_hwnd: isize) -> Vec<RunningWindowInfo> {
    let mut ctx = EnumCtx {
        our_pid: std::process::id(),
        our_hwnd,
        pid_path_cache: HashMap::new(),
        out: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_windows_cb), LPARAM((&mut ctx as *mut EnumCtx) as isize));
    }
    ctx.out
}

/// Manages a single live Windows DWM thumbnail composited directly inside our glass preview card.
pub struct DwmThumbnailController {
    handle: isize,
    dest_hwnd: isize,
    src_hwnd: isize,
    last_rect: (i32, i32, i32, i32),
    last_opacity: u8,
}

impl Default for DwmThumbnailController {
    fn default() -> Self {
        Self::new()
    }
}

impl DwmThumbnailController {
    pub fn new() -> Self {
        Self {
            handle: 0,
            dest_hwnd: 0,
            src_hwnd: 0,
            last_rect: (0, 0, 0, 0),
            last_opacity: 0,
        }
    }

    pub fn hide(&mut self) {
        if self.handle != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(self.handle);
            }
            self.handle = 0;
            self.src_hwnd = 0;
            self.dest_hwnd = 0;
            self.last_rect = (0, 0, 0, 0);
            self.last_opacity = 0;
        }
    }

    /// Registers or updates the live DWM thumbnail for `src_hwnd` inside `dest_rect_phys`
    /// (physical client-area pixels of `dest_hwnd`), preserving the source window's aspect ratio.
    pub fn show(
        &mut self,
        dest_hwnd: isize,
        src_hwnd: isize,
        dest_rect_phys: (i32, i32, i32, i32),
        opacity: u8,
    ) -> bool {
        if dest_hwnd == 0 || src_hwnd == 0 || opacity < 8 {
            self.hide();
            return false;
        }
        let box_w = dest_rect_phys.2 - dest_rect_phys.0;
        let box_h = dest_rect_phys.3 - dest_rect_phys.1;
        if box_w < 16 || box_h < 16 {
            self.hide();
            return false;
        }

        if self.handle == 0 || self.dest_hwnd != dest_hwnd || self.src_hwnd != src_hwnd {
            self.hide();
            let reg = unsafe {
                DwmRegisterThumbnail(hwnd_from_isize(dest_hwnd), hwnd_from_isize(src_hwnd))
            };
            let Ok(h) = reg else {
                return false;
            };
            self.handle = h;
            self.dest_hwnd = dest_hwnd;
            self.src_hwnd = src_hwnd;
            self.last_rect = (0, 0, 0, 0);
            self.last_opacity = 0;
        }

        // Aspect-fit thumbnail neatly inside dest_rect_phys
        let fitted = unsafe {
            match DwmQueryThumbnailSourceSize(self.handle) {
                Ok(sz) if sz.cx > 0 && sz.cy > 0 => {
                    let scale = (box_w as f32 / sz.cx as f32).min(box_h as f32 / sz.cy as f32);
                    let fw = ((sz.cx as f32 * scale).round() as i32).clamp(8, box_w);
                    let fh = ((sz.cy as f32 * scale).round() as i32).clamp(8, box_h);
                    let ox = dest_rect_phys.0 + (box_w - fw) / 2;
                    let oy = dest_rect_phys.1 + (box_h - fh) / 2;
                    (ox, oy, ox + fw, oy + fh)
                }
                _ => dest_rect_phys,
            }
        };

        if fitted == self.last_rect && opacity == self.last_opacity {
            return true;
        }

        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION
                | DWM_TNP_OPACITY
                | DWM_TNP_VISIBLE
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT {
                left: fitted.0,
                top: fitted.1,
                right: fitted.2,
                bottom: fitted.3,
            },
            rcSource: RECT::default(),
            opacity,
            fVisible: BOOL(1),
            fSourceClientAreaOnly: BOOL(1),
        };
        let ok = unsafe { DwmUpdateThumbnailProperties(self.handle, &props).is_ok() };
        if ok {
            self.last_rect = fitted;
            self.last_opacity = opacity;
            true
        } else {
            self.hide();
            false
        }
    }
}

impl Drop for DwmThumbnailController {
    fn drop(&mut self) {
        self.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::EntryCategory;

    fn sample_entry(target: &str, working_dir: Option<&str>, is_uri: bool) -> GameEntry {
        GameEntry {
            id: "test_1".to_string(),
            title: "Test App".to_string(),
            target: target.to_string(),
            args: String::new(),
            working_dir: working_dir.map(str::to_string),
            icon_path: None,
            icon_index: 0,
            category: EntryCategory::Game,
            accent_rgb: [56, 189, 248],
            is_uri,
            exe_name: Some("launcher.exe".to_string()),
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
        }
    }

    #[test]
    fn identity_matching_rejects_unrelated_same_bare_exe_name() {
        let entry = sample_entry(
            r"F:\MyGame\Launcher.exe",
            Some(r"F:\MyGame"),
            false,
        );
        let windows = vec![
            // Same bare filename (`Launcher.exe`) in a totally different app -> MUST NOT MATCH!
            RunningWindowInfo {
                hwnd: 100,
                title: "Other App".to_string(),
                full_image_path: r"C:\OtherApp\Launcher.exe".to_string(),
                is_minimized: false,
            },
            // Real game binary inside the verified game folder -> MUST MATCH!
            RunningWindowInfo {
                hwnd: 200,
                title: "MyGame".to_string(),
                full_image_path: r"F:\MyGame\Binaries\Win64\MyGame-Win64-Shipping.exe".to_string(),
                is_minimized: false,
            },
        ];
        let hits = match_entry_windows(&entry, &windows);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].hwnd, 200);
    }

    #[test]
    fn identity_matching_supports_multiple_windows_of_same_app() {
        let entry = sample_entry(
            r"C:\Program Files\App\Code.exe",
            Some(r"C:\Program Files\App"),
            false,
        );
        let windows = vec![
            RunningWindowInfo {
                hwnd: 10,
                title: "Workspace A".to_string(),
                full_image_path: r"C:\Program Files\App\Code.exe".to_string(),
                is_minimized: true,
            },
            RunningWindowInfo {
                hwnd: 20,
                title: "Workspace B".to_string(),
                full_image_path: r"C:\Program Files\App\Code.exe".to_string(),
                is_minimized: false,
            },
        ];
        let hits = match_entry_windows(&entry, &windows);
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn identity_matching_detects_auto_updating_discord_and_store_aliases() {
        // 1. Discord pinned with stale `app-1.0.9275` working_dir, running from `phoenix-2.0`
        let mut discord = sample_entry(
            r"C:\Users\Ziad\AppData\Local\Discord\Discord.exe",
            Some(r"C:\Users\Ziad\AppData\Local\Discord\app-1.0.9275"),
            false,
        );
        discord.args = "--processStart Discord.exe".to_string();
        discord.exe_name = Some("discord.exe".to_string());
        discord.category = EntryCategory::App;

        let windows = vec![RunningWindowInfo {
            hwnd: 501,
            title: "#general | Discord".to_string(),
            full_image_path: r"C:\Users\Ziad\AppData\Local\Discord\phoenix-2.0.123\Discord.exe"
                .to_string(),
            is_minimized: false,
        }];
        let hits = match_entry_windows(&discord, &windows);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].hwnd, 501);

        // 2. Squirrel Update.exe --processStart Slack.exe
        let mut slack = sample_entry(
            r"C:\Users\Ziad\AppData\Local\slack\Update.exe",
            Some(r"C:\Users\Ziad\AppData\Local\slack\app-4.38"),
            false,
        );
        slack.args = "--processStart Slack.exe".to_string();
        slack.exe_name = Some("update.exe".to_string());
        let slack_wins = vec![RunningWindowInfo {
            hwnd: 502,
            title: "Slack".to_string(),
            full_image_path: r"D:\Relocated\Slack\Slack.exe".to_string(),
            is_minimized: false,
        }];
        assert_eq!(match_entry_windows(&slack, &slack_wins).len(), 1);

        // 3. Microsoft Store WindowsApps alias -> Program Files\WindowsApps package binary
        let mut spotify = sample_entry(
            r"C:\Users\Ziad\AppData\Local\Microsoft\WindowsApps\Spotify.exe",
            None,
            false,
        );
        spotify.exe_name = Some("spotify.exe".to_string());
        let spotify_wins = vec![RunningWindowInfo {
            hwnd: 503,
            title: "Spotify".to_string(),
            full_image_path: r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.2.40\Spotify.exe"
                .to_string(),
            is_minimized: false,
        }];
        assert_eq!(match_entry_windows(&spotify, &spotify_wins).len(), 1);
    }
}
