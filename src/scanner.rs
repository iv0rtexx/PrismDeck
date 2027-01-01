use crate::storage::{
    app_local_data_dir, clean_title, detect_category, generate_id, now_unix, EntryCategory,
    GameEntry,
};
use crate::win_utils::{
    list_hkcu_subkeys, list_hklm_subkeys, read_hkcu_string, read_hklm_string, resolve_dropped_path,
};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

struct ScanLog {
    lines: Vec<String>,
}

impl ScanLog {
    fn new(kind: &str) -> Self {
        Self {
            lines: vec![format!("=== PrismDeck scan ({kind}) ts={} ===", now_unix())],
        }
    }

    fn push(&mut self, msg: String) {
        self.lines.push(msg);
    }

    fn flush(self) {
        let dir = app_local_data_dir();
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("scanner.log");
        if let Ok(mut f) = fs::OpenOptions::new().create(true).write(true).truncate(true).open(&path) {
            for line in &self.lines {
                let _ = writeln!(f, "{line}");
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScannedCandidate {
    pub entry: GameEntry,
    pub source: &'static str,
    pub selected: bool,
}

/// Verified game-store-only offline PC game scanner (Steam, Epic, GOG, Ubisoft, EA,
/// Xbox/Game Pass, Battle.net/Riot game installs). Never scans Start Menu, Desktop
/// shortcuts, or generic Program Files/drive folders, and never imports launchers/tools.
/// Returns candidates for user review (NEVER auto-adds anything to games.json).
#[cfg(test)]
pub fn scan_installed_games(existing: &[GameEntry]) -> Vec<ScannedCandidate> {
    scan_installed_games_with_progress(existing, |_, _| {})
}

pub fn scan_installed_games_with_progress<F>(existing: &[GameEntry], mut on_progress: F) -> Vec<ScannedCandidate>
where
    F: FnMut(u8, &str),
{
    let mut log = ScanLog::new("full");
    let mut found: Vec<(&'static str, GameEntry)> = Vec::new();
    let mut seen_targets: HashSet<String> = existing
        .iter()
        .map(|e| e.target.to_ascii_lowercase())
        .collect();
    let mut seen_titles: HashSet<String> = existing
        .iter()
        .map(|e| normalize_title(&e.title))
        .collect();

    on_progress(5, "Steam");
    scan_steam(&mut found, &mut log);
    on_progress(18, "Epic Games");
    scan_epic(&mut found, &mut log);
    on_progress(28, "GOG & Ubisoft");
    scan_gog(&mut found, &mut log);
    scan_ubisoft(&mut found, &mut log);
    on_progress(38, "EA, Battle.net & Riot");
    scan_ea_games(&mut found, &mut log);
    scan_battlenet_games(&mut found, &mut log);
    scan_riot_games(&mut found, &mut log);
    on_progress(50, "Xbox / Game Pass");
    scan_xbox_games(&mut found, &mut log);
    on_progress(62, "Known titles");
    scan_known_games_db(&mut found, &mut log);
    on_progress(72, "Drives & folders");
    scan_standalone_games_with_progress(&mut found, &mut log, |frac| {
        let pct = (72.0 + frac.clamp(0.0, 1.0) * 24.0).round() as u8;
        on_progress(pct, "Drives & folders");
    });
    on_progress(98, "Finishing...");

    log.push(format!("raw candidates total: {}", found.len()));
    let mut out = Vec::new();
    for (source, mut entry) in found {
        if entry.category != EntryCategory::Game {
            log.push(format!("skip [{source}] '{}' reason=non_game_category", entry.title));
            continue;
        }
        if is_blocked_non_game_title(&entry.title) {
            log.push(format!("skip [{source}] '{}' reason=blocklisted:title", entry.title));
            continue;
        }
        let t_key = entry.target.to_ascii_lowercase();
        let n_key = normalize_title(&entry.title);
        if n_key.is_empty() || seen_targets.contains(&t_key) || seen_titles.contains(&n_key) {
            log.push(format!("skip [{source}] '{}' reason=already_pinned", entry.title));
            continue;
        }
        seen_targets.insert(t_key);
        seen_titles.insert(n_key);
        crate::auto_categorize::categorize_new_entry(&mut entry);
        out.push(ScannedCandidate {
            entry,
            source,
            selected: false,
        });
    }
    out.sort_by(|a, b| {
        a.entry
            .title
            .to_ascii_lowercase()
            .cmp(&b.entry.title.to_ascii_lowercase())
    });
    log.push(format!("final candidates returned: {}", out.len()));
    log.flush();
    out
}

/// Returns `true` when an application shortcut title or executable looks like an
/// uninstaller, runtime, SDK, driver, documentation link, or OS administrative tool
/// rather than a user-facing desktop app.
#[cfg(test)]
pub fn is_blocked_app_shortcut(title: &str, exe_path: &str) -> bool {
    is_blocked_app_shortcut_with_args(title, exe_path, "")
}

pub fn is_blocked_app_shortcut_with_args(title: &str, exe_path: &str, args: &str) -> bool {
    let t = title.trim().to_ascii_lowercase();
    let p = exe_path.trim().to_ascii_lowercase();
    let a = args.trim().to_ascii_lowercase();
    if t.is_empty() || p.is_empty() {
        return true;
    }
    if !p.ends_with(".exe") {
        return true;
    }
    if t.contains("prismdeck") || p.ends_with("\\prismdeck.exe") {
        return true;
    }
    const BLOCKED_TITLE_SUBSTRS: &[&str] = &[
        "uninstall",
        "uninst",
        "remove ",
        "setup",
        "installer",
        "updater",
        "update ",
        "readme",
        "release notes",
        "changelog",
        "license",
        "documentation",
        "manual",
        "help",
        "website",
        "visit ",
        "register ",
        "crash report",
        "bug report",
        "redistributable",
        "visual c++",
        "runtime",
        "command prompt",
        "developer powershell",
        "developer command",
        "x64 native tools",
        "x86 native tools",
        "administrative tools",
        "windows security",
        "registry editor",
        "task scheduler",
        "event viewer",
        "component services",
        "defragment",
        "disk cleanup",
        "character map",
        "steps recorder",
        "quick assist",
        "narrator",
        "magnifier",
        "on-screen keyboard",
        "live captions",
        "speech recognition",
        "recovery drive",
        "system configuration",
        "system information",
        "resource monitor",
        "performance monitor",
        "odbc data sources",
        "iscsi initiator",
        "windows memory diagnostic",
        "safe mode",
        "repair ",
        "configure ",
    ];
    if BLOCKED_TITLE_SUBSTRS.iter().any(|b| t.contains(b)) {
        return true;
    }
    let fname = Path::new(&p)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    const BLOCKED_EXE_SUBSTRS: &[&str] = &[
        "unins",
        "uninst",
        "uninstall",
        "setup",
        "install",
        "updater",
        "update.exe",
        "crashreport",
        "crashhandler",
        "helper",
        "vc_redist",
        "dxsetup",
        "msiexec",
        "cmd.exe",
        "powershell.exe",
        "wscript.exe",
        "cscript.exe",
        "hh.exe",
        "mmc.exe",
        "rundll32.exe",
        "control.exe",
        "explorer.exe",
    ];
    if BLOCKED_EXE_SUBSTRS.iter().any(|b| {
        if *b == "update.exe" && a.contains("--processstart") {
            return false;
        }
        fname.contains(b)
    }) {
        return true;
    }
    if p.starts_with("c:\\windows\\") {
        return true;
    }
    false
}

fn collect_lnk_files_bounded(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 || out.len() >= 450 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        if out.len() >= 450 {
            break;
        }
        let p = ent.path();
        if p.is_dir() {
            let dname = p
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if matches!(
                dname.as_str(),
                "startup"
                    | "administrative tools"
                    | "windows administrative tools"
                    | "accessibility"
                    | "windows accessories"
                    | "windows system"
                    | "maintenance"
            ) {
                continue;
            }
            collect_lnk_files_bounded(&p, depth - 1, out);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            out.push(p);
        }
    }
}

/// Offline desktop app scanner reading standard Windows Start Menu shortcuts
/// (All Users + Current User, max depth 3). Filters out uninstallers, updaters,
/// runtimes, OS system tools, and entries already pinned. Never auto-adds to `games.json`.
#[cfg(test)]
pub fn scan_installed_apps(existing: &[GameEntry]) -> Vec<ScannedCandidate> {
    scan_installed_apps_with_progress(existing, |_, _| {})
}

fn push_app_candidate(
    mut entry: GameEntry,
    source: &'static str,
    seen_targets: &mut HashSet<String>,
    seen_titles: &mut HashSet<String>,
    out: &mut Vec<ScannedCandidate>,
) {
    if entry.is_uri || is_blocked_app_shortcut_with_args(&entry.title, &entry.target, &entry.args) {
        return;
    }
    let target_path = Path::new(&entry.target);
    if !target_path.is_file() {
        return;
    }
    if entry.category == EntryCategory::Game {
        return;
    }
    if entry.category != EntryCategory::Launcher {
        entry.category = EntryCategory::App;
    }
    let t_key = entry.target.to_ascii_lowercase();
    let n_key = normalize_title(&entry.title);
    if n_key.is_empty() || seen_targets.contains(&t_key) || seen_titles.contains(&n_key) {
        return;
    }
    seen_targets.insert(t_key);
    seen_titles.insert(n_key);
    out.push(ScannedCandidate {
        entry,
        source,
        selected: false,
    });
}

fn scan_uninstall_apps_registry(
    seen_targets: &mut HashSet<String>,
    seen_titles: &mut HashSet<String>,
    out: &mut Vec<ScannedCandidate>,
) {
    let mut inspect_app = |disp: String, icon: Option<String>, loc: Option<String>| {
        let title = disp.trim();
        if title.is_empty()
            || is_blocked_non_game_title(title)
            || is_blocked_app_shortcut_with_args(title, "placeholder.exe", "")
        {
            return;
        }
        let icon_exe = icon.and_then(|raw| {
            let p = raw.split(',').next().unwrap_or("").trim().trim_matches('"');
            if p.to_ascii_lowercase().ends_with(".exe") {
                let pb = PathBuf::from(p);
                pb.is_file().then_some(pb)
            } else {
                None
            }
        });
        let exe_path = icon_exe.or_else(|| {
            let base = PathBuf::from(loc?.trim().trim_matches('"'));
            if !base.is_dir() {
                return None;
            }
            let base_low = base.to_string_lossy().to_ascii_lowercase();
            if base_low.starts_with("c:\\windows") {
                return None;
            }
            let t_norm = normalize_title(title);
            fs::read_dir(&base).ok()?.flatten().find_map(|ent| {
                let p = ent.path();
                if !p.is_file() {
                    return None;
                }
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                if !ext.eq_ignore_ascii_case("exe") {
                    return None;
                }
                let stem = p
                    .file_stem()
                    .map(|n| normalize_title(&n.to_string_lossy()))
                    .unwrap_or_default();
                if stem.len() >= 3 && (t_norm.contains(&stem) || stem.contains(&t_norm)) {
                    Some(p)
                } else {
                    None
                }
            })
        });
        let Some(exe) = exe_path else {
            return;
        };
        let Some(mut entry) = resolve_dropped_path(&exe) else {
            return;
        };
        entry.title = title.to_string();
        push_app_candidate(entry, "Apps", seen_targets, seen_titles, out);
    };

    let hkcu_base = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    for sub in list_hkcu_subkeys(hkcu_base) {
        let key = format!(r"{hkcu_base}\{sub}");
        let disp = read_hkcu_string(&key, "DisplayName").unwrap_or_default();
        if disp.is_empty() {
            continue;
        }
        let icon = read_hkcu_string(&key, "DisplayIcon");
        let loc = read_hkcu_string(&key, "InstallLocation");
        inspect_app(disp, icon, loc);
    }
    for hklm_base in [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        for sub in list_hklm_subkeys(hklm_base) {
            let key = format!(r"{hklm_base}\{sub}");
            let disp = read_hklm_string(&key, "DisplayName").unwrap_or_default();
            if disp.is_empty() {
                continue;
            }
            let icon = read_hklm_string(&key, "DisplayIcon");
            let loc = read_hklm_string(&key, "InstallLocation");
            inspect_app(disp, icon, loc);
        }
    }
}

pub fn scan_installed_apps_with_progress<F>(existing: &[GameEntry], mut on_progress: F) -> Vec<ScannedCandidate>
where
    F: FnMut(u8, &str),
{
    let mut log = ScanLog::new("apps");
    let mut seen_targets: HashSet<String> = existing
        .iter()
        .map(|e| e.target.to_ascii_lowercase())
        .collect();
    let mut seen_titles: HashSet<String> = existing
        .iter()
        .map(|e| normalize_title(&e.title))
        .collect();

    let mut out: Vec<ScannedCandidate> = Vec::new();

    // 1. Start Menu shortcuts (All Users + Current User)
    on_progress(10, "Start Menu");
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(pd) = std::env::var("ProgramData") {
        roots.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    let mut lnk_files: Vec<PathBuf> = Vec::new();
    for root in &roots {
        collect_lnk_files_bounded(root, 4, &mut lnk_files);
    }
    log.push(format!("start menu shortcuts discovered: {}", lnk_files.len()));
    let total_lnk = lnk_files.len().max(1);
    for (idx, lnk) in lnk_files.into_iter().enumerate() {
        if idx % 10 == 0 {
            let pct = 10 + ((idx * 25) / total_lnk) as u8;
            on_progress(pct, "Start Menu");
        }
        if let Some(entry) = resolve_dropped_path(&lnk) {
            push_app_candidate(entry, "Apps", &mut seen_targets, &mut seen_titles, &mut out);
        }
    }

    // 2. Desktop shortcuts (User + Public)
    on_progress(38, "Desktop shortcuts");
    let mut desktop_lnks: Vec<PathBuf> = Vec::new();
    if let Ok(up) = std::env::var("USERPROFILE") {
        collect_lnk_files_bounded(&PathBuf::from(up).join("Desktop"), 2, &mut desktop_lnks);
    }
    if let Ok(pub_dir) = std::env::var("PUBLIC") {
        collect_lnk_files_bounded(&PathBuf::from(pub_dir).join("Desktop"), 2, &mut desktop_lnks);
    }
    for lnk in desktop_lnks {
        if let Some(entry) = resolve_dropped_path(&lnk) {
            push_app_candidate(entry, "Apps", &mut seen_targets, &mut seen_titles, &mut out);
        }
    }

    // 3. Per-user portable/installed apps under %LOCALAPPDATA%\Programs
    on_progress(52, "Programs folder");
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let progs = PathBuf::from(local).join("Programs");
        if let Ok(rd) = fs::read_dir(&progs) {
            for ent in rd.flatten() {
                let d = ent.path();
                if !d.is_dir() {
                    continue;
                }
                let dname = d
                    .file_name()
                    .map(|n| normalize_title(&n.to_string_lossy()))
                    .unwrap_or_default();
                if let Ok(files) = fs::read_dir(&d) {
                    for f in files.flatten() {
                        let p = f.path();
                        if !p.is_file() {
                            continue;
                        }
                        if !p
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("exe"))
                            .unwrap_or(false)
                        {
                            continue;
                        }
                        let stem = p
                            .file_stem()
                            .map(|n| normalize_title(&n.to_string_lossy()))
                            .unwrap_or_default();
                        if !stem.is_empty() && (stem == dname || dname.contains(&stem) || stem.contains(&dname)) {
                            if let Some(entry) = resolve_dropped_path(&p) {
                                push_app_candidate(entry, "Apps", &mut seen_targets, &mut seen_titles, &mut out);
                            }
                            break;
                        }
                    }
                }
            }
        }
    }

    // 4. Installed apps from HKCU / HKLM Uninstall Registry
    on_progress(68, "Installed apps");
    scan_uninstall_apps_registry(&mut seen_targets, &mut seen_titles, &mut out);

    // 5. Well-known game launchers directly from registry/default install paths
    on_progress(88, "Launchers");
    for (title, exe_path) in discover_known_launchers(&mut log) {
        let Some(mut entry) = resolve_dropped_path(&exe_path) else {
            continue;
        };
        entry.title = title;
        entry.category = EntryCategory::Launcher;
        let t_key = entry.target.to_ascii_lowercase();
        let n_key = normalize_title(&entry.title);
        let alt_ea = n_key == "eaapp" && (seen_titles.contains("ea") || seen_titles.contains("eadesktop"));
        if n_key.is_empty() || alt_ea || seen_targets.contains(&t_key) || seen_titles.contains(&n_key) {
            continue;
        }
        seen_targets.insert(t_key);
        seen_titles.insert(n_key);
        out.push(ScannedCandidate {
            entry,
            source: "Launchers",
            selected: false,
        });
    }

    on_progress(98, "Finishing...");
    out.sort_by(|a, b| {
        a.entry
            .title
            .to_ascii_lowercase()
            .cmp(&b.entry.title.to_ascii_lowercase())
    });
    log.push(format!("final app candidates returned: {}", out.len()));
    log.flush();
    out
}

/// Fast, zero-overhead manifest-only scanner (Steam `.acf`, Epic `.item`, GOG, Ubisoft,
/// EA, Battle.net, Riot, Xbox). Filters out existing entries, user-dismissed `ignored_paths`,
/// launchers, and non-game tools. Pre-tags candidates offline.
pub fn scan_fast_manifests(existing: &[GameEntry], ignored_paths: &[String]) -> Vec<ScannedCandidate> {
    let mut log = ScanLog::new("fast");
    let mut found: Vec<(&'static str, GameEntry)> = Vec::new();
    let mut seen_targets: HashSet<String> = existing
        .iter()
        .map(|e| e.target.to_ascii_lowercase())
        .collect();
    for ig in ignored_paths {
        seen_targets.insert(ig.trim().to_ascii_lowercase());
    }
    let mut seen_titles: HashSet<String> = existing
        .iter()
        .map(|e| normalize_title(&e.title))
        .collect();

    scan_steam(&mut found, &mut log);
    scan_epic(&mut found, &mut log);
    scan_gog(&mut found, &mut log);
    scan_ubisoft(&mut found, &mut log);
    scan_ea_games(&mut found, &mut log);
    scan_battlenet_games(&mut found, &mut log);
    scan_riot_games(&mut found, &mut log);
    scan_xbox_games(&mut found, &mut log);

    let mut out = Vec::new();
    for (source, mut entry) in found {
        if entry.category != EntryCategory::Game || is_blocked_non_game_title(&entry.title) {
            continue;
        }
        let t_key = entry.target.to_ascii_lowercase();
        let n_key = normalize_title(&entry.title);
        if n_key.is_empty() || seen_targets.contains(&t_key) || seen_titles.contains(&n_key) {
            continue;
        }
        seen_targets.insert(t_key);
        seen_titles.insert(n_key);
        crate::auto_categorize::categorize_new_entry(&mut entry);
        out.push(ScannedCandidate {
            entry,
            source,
            selected: true,
        });
    }
    out.sort_by(|a, b| {
        a.entry
            .title
            .to_ascii_lowercase()
            .cmp(&b.entry.title.to_ascii_lowercase())
    });
    log.push(format!("fast candidates returned: {}", out.len()));
    log.flush();
    out
}

/// Checks existing library entries for missing/uninstalled executables.
/// Also checks Steam `steam://rungameid/<id>` entries against installed `appmanifest_*.acf`.
pub fn detect_broken_entry_ids(entries: &[GameEntry]) -> HashSet<String> {
    let mut broken = HashSet::new();

    let mut installed_steam_ids: Option<HashSet<String>> = None;
    let steam_roots = [
        PathBuf::from(r"C:\Program Files (x86)\Steam"),
        PathBuf::from(r"C:\Program Files\Steam"),
    ];
    if let Some(root) = steam_roots.into_iter().find(|p| p.join("steamapps").is_dir()) {
        let mut ids = HashSet::new();
        let mut lib_dirs = vec![root.clone()];
        let vdf_path = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = fs::read_to_string(&vdf_path) {
            for line in text.lines() {
                if let Some(val) = extract_vdf_value(line.trim(), "path") {
                    let p = PathBuf::from(val.replace("\\\\", "\\"));
                    if p.join("steamapps").is_dir() && !lib_dirs.iter().any(|d| d == &p) {
                        lib_dirs.push(p);
                    }
                }
            }
        }
        for lib in lib_dirs {
            if let Ok(rd) = fs::read_dir(lib.join("steamapps")) {
                for ent in rd.flatten() {
                    let fname = ent.file_name().to_string_lossy().to_ascii_lowercase();
                    if let Some(rest) = fname.strip_prefix("appmanifest_") {
                        if let Some(id) = rest.strip_suffix(".acf") {
                            ids.insert(id.to_string());
                        }
                    }
                }
            }
        }
        installed_steam_ids = Some(ids);
    }

    for entry in entries {
        if matches!(entry.category, EntryCategory::Url | EntryCategory::Separator) {
            continue;
        }
        let target = entry.target.trim().trim_matches('"');
        if target.is_empty() {
            broken.insert(entry.id.clone());
            continue;
        }
        if entry.category == EntryCategory::Folder {
            if !Path::new(target).is_dir() {
                broken.insert(entry.id.clone());
            }
            continue;
        }
        let lower = target.to_ascii_lowercase();
        if entry.is_uri || lower.contains("://") {
            if let Some(ref steam_ids) = installed_steam_ids {
                if let Some(rest) = lower.strip_prefix("steam://rungameid/") {
                    let appid: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if !appid.is_empty() && !steam_ids.contains(&appid) {
                        broken.insert(entry.id.clone());
                    }
                }
            }
        } else if !Path::new(target).exists() {
            broken.insert(entry.id.clone());
        }
    }

    broken
}

fn normalize_title(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn discover_steam_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut push_root = |raw: String| {
        let norm = raw.trim().replace('/', "\\");
        let p = PathBuf::from(norm);
        if p.join("steamapps").is_dir()
            && !roots
                .iter()
                .any(|r| r.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy()))
        {
            roots.push(p);
        }
    };

    if let Some(sp) = read_hkcu_string(r"Software\Valve\Steam", "SteamPath") {
        push_root(sp);
    }
    if let Some(se) = read_hkcu_string(r"Software\Valve\Steam", "SteamExe") {
        let norm = se.trim().replace('/', "\\");
        if let Some(parent) = Path::new(&norm).parent() {
            push_root(parent.to_string_lossy().to_string());
        }
    }
    for key in [r"SOFTWARE\WOW6432Node\Valve\Steam", r"SOFTWARE\Valve\Steam"] {
        if let Some(ip) = read_hklm_string(key, "InstallPath") {
            push_root(ip);
        }
    }
    for def in [r"C:\Program Files (x86)\Steam", r"C:\Program Files\Steam"] {
        push_root(def.to_string());
    }
    roots
}

fn parse_library_folders_vdf(text: &str) -> Vec<PathBuf> {
    let mut libs = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        let val = extract_vdf_value(t, "path").or_else(|| {
            let (k, v) = extract_vdf_pair(t)?;
            if !k.is_empty()
                && k.bytes().all(|b| b.is_ascii_digit())
                && (v.contains(":\\") || v.contains(":/"))
            {
                Some(v)
            } else {
                None
            }
        });
        if let Some(raw) = val {
            let norm = raw.replace("\\\\", "\\").replace('/', "\\");
            let p = PathBuf::from(norm);
            if !libs
                .iter()
                .any(|d: &PathBuf| d.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy()))
            {
                libs.push(p);
            }
        }
    }
    libs
}

fn scan_steam(out: &mut Vec<(&'static str, GameEntry)>, log: &mut ScanLog) {
    let roots = discover_steam_roots();
    if roots.is_empty() {
        log.push("steam: no Steam installation found".to_string());
        return;
    }

    let steam_exe = roots[0].join("steam.exe");
    let mut lib_dirs: Vec<PathBuf> = Vec::new();
    for root in &roots {
        if !lib_dirs
            .iter()
            .any(|d| d.to_string_lossy().eq_ignore_ascii_case(&root.to_string_lossy()))
        {
            lib_dirs.push(root.clone());
        }
        let vdf_path = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = fs::read_to_string(&vdf_path) {
            for p in parse_library_folders_vdf(&text) {
                if p.join("steamapps").is_dir()
                    && !lib_dirs
                        .iter()
                        .any(|d| d.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy()))
                {
                    lib_dirs.push(p);
                }
            }
        }
    }
    log.push(format!("steam: discovered {} library folder(s): {:?}", lib_dirs.len(), lib_dirs));

    let before = out.len();
    for lib in lib_dirs {
        let steamapps = lib.join("steamapps");
        let Ok(entries) = fs::read_dir(&steamapps) else {
            continue;
        };
        for ent in entries.flatten() {
            let fname = ent.file_name().to_string_lossy().to_ascii_lowercase();
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            let Ok(acf) = fs::read_to_string(ent.path()) else {
                continue;
            };
            let manifest = match parse_installed_steam_manifest_checked(&acf, &steamapps) {
                Ok(m) => m,
                Err((label, reason)) => {
                    log.push(format!("steam: skip {fname} ({label}) reason={reason}"));
                    continue;
                }
            };
            let id = manifest.appid;
            let title = manifest.name;
            let game_dir = Some(manifest.game_dir);

            let target = format!("steam://rungameid/{id}");
            let guessed_exe = game_dir.as_deref().and_then(find_primary_game_exe);
            let exe_name = guessed_exe
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_ascii_lowercase());
            let icon_path = guessed_exe
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .or_else(|| {
                    game_dir.as_deref().and_then(|d| {
                        let tmp = GameEntry {
                            id: String::new(),
                            title: title.clone(),
                            target: target.clone(),
                            args: String::new(),
                            working_dir: Some(d.to_string_lossy().to_string()),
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
                        };
                        crate::icons::resolve_game_icon_source(&tmp)
                            .map(|p| p.to_string_lossy().to_string())
                    })
                })
                .or_else(|| Some(steam_exe.to_string_lossy().to_string()));
            let working_dir = game_dir
                .filter(|p| p.is_dir())
                .map(|p| p.to_string_lossy().to_string());

            out.push(("Steam", GameEntry {
                id: generate_id(&target),
                title,
                target,
                args: String::new(),
                working_dir,
                icon_path,
                icon_index: 0,
                category: EntryCategory::Game,
                accent_rgb: [56, 189, 248],
                is_uri: true,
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
            }));
        }
    }
    log.push(format!("steam: found {} installed game(s)", out.len() - before));
}

fn discover_known_launchers(log: &mut ScanLog) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    let mut push_first = |name: &str, candidates: Vec<PathBuf>| {
        if let Some(p) = candidates.into_iter().find(|p| p.is_file()) {
            log.push(format!("launcher: found {name} -> {}", p.display()));
            found.push((name.to_string(), p));
        }
    };

    // EA App (modern EA Desktop)
    let mut ea_cands = Vec::new();
    for key in [
        r"SOFTWARE\Electronic Arts\EA Desktop",
        r"SOFTWARE\WOW6432Node\Electronic Arts\EA Desktop",
    ] {
        for val in ["LauncherAppPath", "ClientPath"] {
            if let Some(p) = read_hklm_string(key, val) {
                ea_cands.push(PathBuf::from(p.trim().trim_matches('"')));
            }
        }
        if let Some(loc) = read_hklm_string(key, "InstallLocation") {
            let base = PathBuf::from(loc.trim().trim_matches('"'));
            ea_cands.push(base.join("EA Desktop").join("EALauncher.exe"));
            ea_cands.push(base.join("EA Desktop").join("EADesktop.exe"));
            ea_cands.push(base.join("EALauncher.exe"));
            ea_cands.push(base.join("EADesktop.exe"));
        }
    }
    for key_base in [
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        for sub in list_hklm_subkeys(key_base) {
            let key = format!(r"{key_base}\{sub}");
            let disp = read_hklm_string(&key, "DisplayName").unwrap_or_default();
            let low = disp.trim().to_ascii_lowercase();
            if low == "ea app" || low == "ea desktop" {
                if let Some(icon) = read_hklm_string(&key, "DisplayIcon") {
                    let clean = icon.split(',').next().unwrap_or("").trim().trim_matches('"');
                    if !clean.is_empty() {
                        ea_cands.push(PathBuf::from(clean));
                    }
                }
                if let Some(loc) = read_hklm_string(&key, "InstallLocation") {
                    let base = PathBuf::from(loc.trim().trim_matches('"'));
                    ea_cands.push(base.join("EA Desktop").join("EALauncher.exe"));
                    ea_cands.push(base.join("EA Desktop").join("EADesktop.exe"));
                }
            }
        }
    }
    ea_cands.push(PathBuf::from(r"C:\Program Files\Electronic Arts\EA Desktop\EA Desktop\EALauncher.exe"));
    ea_cands.push(PathBuf::from(r"C:\Program Files\Electronic Arts\EA Desktop\EA Desktop\EADesktop.exe"));
    push_first("EA App", ea_cands);

    // Epic Games Launcher (v1 + new v2 per-user AppData\Local install)
    let mut epic_cands = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        epic_cands.push(PathBuf::from(local).join(r"Epic Games\Launcher\EpicGamesLauncher.exe"));
    }
    for key in [
        r"SOFTWARE\WOW6432Node\Epic Games\EpicGamesLauncher",
        r"SOFTWARE\Epic Games\EpicGamesLauncher",
    ] {
        if let Some(app_data) = read_hklm_string(key, "AppDataPath") {
            let p = PathBuf::from(app_data.trim().trim_matches('"'));
            epic_cands.push(p.join("EpicGamesLauncher.exe"));
        }
    }
    epic_cands.push(PathBuf::from(r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"));
    epic_cands.push(PathBuf::from(r"C:\Program Files\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"));
    push_first("Epic Games Launcher", epic_cands);

    // Steam
    let steam_cands: Vec<PathBuf> = discover_steam_roots()
        .into_iter()
        .map(|r| r.join("steam.exe"))
        .collect();
    push_first("Steam", steam_cands);

    // Ubisoft Connect
    let mut ubi_cands = Vec::new();
    for key in [
        r"SOFTWARE\WOW6432Node\Ubisoft\Launcher",
        r"SOFTWARE\Ubisoft\Launcher",
    ] {
        if let Some(dir) = read_hklm_string(key, "InstallDir") {
            let base = PathBuf::from(dir.trim().trim_matches('"'));
            ubi_cands.push(base.join("UbisoftConnect.exe"));
            ubi_cands.push(base.join("Uplay.exe"));
        }
    }
    ubi_cands.push(PathBuf::from(r"C:\Program Files (x86)\Ubisoft\Ubisoft Game Launcher\UbisoftConnect.exe"));
    push_first("Ubisoft Connect", ubi_cands);

    // Battle.net
    push_first(
        "Battle.net",
        vec![
            PathBuf::from(r"C:\Program Files (x86)\Battle.net\Battle.net Launcher.exe"),
            PathBuf::from(r"C:\Program Files (x86)\Battle.net\Battle.net.exe"),
        ],
    );

    // GOG Galaxy
    push_first(
        "GOG Galaxy",
        vec![
            PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\GalaxyClient.exe"),
            PathBuf::from(r"C:\Program Files\GOG Galaxy\GalaxyClient.exe"),
        ],
    );

    // Riot Client
    push_first(
        "Riot Client",
        vec![PathBuf::from(r"C:\Riot Games\Riot Client\RiotClientServices.exe")],
    );

    // Rockstar Games Launcher
    push_first(
        "Rockstar Games Launcher",
        vec![
            PathBuf::from(r"C:\Program Files\Rockstar Games\Launcher\LauncherPatcher.exe"),
            PathBuf::from(r"C:\Program Files\Rockstar Games\Launcher\Launcher.exe"),
        ],
    );

    found
}

fn discover_epic_manifest_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut push_dir = |p: PathBuf| {
        if p.is_dir()
            && !dirs
                .iter()
                .any(|d: &PathBuf| d.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy()))
        {
            dirs.push(p);
        }
    };

    push_dir(PathBuf::from(
        r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests",
    ));
    for key in [
        r"SOFTWARE\WOW6432Node\Epic Games\EpicGamesLauncher",
        r"SOFTWARE\Epic Games\EpicGamesLauncher",
    ] {
        if let Some(app_data) = read_hklm_string(key, "AppDataPath") {
            let trimmed = app_data.trim().trim_matches('"');
            if !trimmed.is_empty() {
                push_dir(PathBuf::from(trimmed).join("Manifests"));
            }
        }
    }
    if let Some(app_data) = read_hkcu_string(r"SOFTWARE\Epic Games\EpicGamesLauncher", "AppDataPath") {
        let trimmed = app_data.trim().trim_matches('"');
        if !trimmed.is_empty() {
            push_dir(PathBuf::from(trimmed).join("Manifests"));
        }
    }
    dirs
}

fn discover_eglv2_installations_files() -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut push_file = |p: PathBuf| {
        if p.is_file()
            && !files
                .iter()
                .any(|d: &PathBuf| d.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy()))
        {
            files.push(p);
        }
    };

    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        push_file(PathBuf::from(local).join(r"com.epicgames.eglv2\installations.jsonl"));
    }
    if let Some(app_data) = read_hkcu_string(r"SOFTWARE\Epic Games\EpicGamesLauncher", "AppDataPath") {
        let trimmed = app_data.trim().trim_matches('"');
        if !trimmed.is_empty() {
            push_file(PathBuf::from(trimmed).join("installations.jsonl"));
        }
    }
    for key in [
        r"SOFTWARE\WOW6432Node\Epic Games\EpicGamesLauncher",
        r"SOFTWARE\Epic Games\EpicGamesLauncher",
    ] {
        if let Some(app_data) = read_hklm_string(key, "AppDataPath") {
            let trimmed = app_data.trim().trim_matches('"');
            if !trimmed.is_empty() {
                push_file(PathBuf::from(trimmed).join("installations.jsonl"));
            }
        }
    }
    files
}

fn parse_epic_launch_uri_from_uninstall(uninstall_str: &str) -> Option<String> {
    let low = uninstall_str.to_ascii_lowercase();
    let start = low.find("com.epicgames.launcher://apps/")?;
    let rest = &uninstall_str[start..];
    let end = rest
        .find(|c: char| c == '"' || c.is_whitespace())
        .unwrap_or(rest.len());
    let mut uri = rest[..end].to_string();
    if let Some(q) = uri.find('?') {
        uri.truncate(q);
    }
    if uri.len() <= "com.epicgames.launcher://apps/".len() {
        return None;
    }
    uri.push_str("?action=launch");
    Some(uri)
}

fn strip_icon_index(raw: &str) -> PathBuf {
    let s = raw.trim().trim_matches('"');
    let no_idx = match s.rsplit_once(',') {
        Some((path, idx)) if idx.trim().bytes().all(|b| b.is_ascii_digit() || b == b'-') => path,
        _ => s,
    };
    PathBuf::from(no_idx.trim().trim_matches('"'))
}

fn build_epic_game_entry(
    title: String,
    target: String,
    install_loc: PathBuf,
    hint_exe: Option<PathBuf>,
) -> Option<GameEntry> {
    if title.trim().is_empty() || is_blocked_non_game_title(&title) {
        return None;
    }
    if !install_loc.is_dir() {
        return None;
    }
    let has_content = fs::read_dir(&install_loc)
        .ok()
        .and_then(|mut rd| rd.next())
        .is_some();
    if !has_content {
        return None;
    }
    let primary_exe = find_primary_game_exe(&install_loc);
    let icon_exe = hint_exe
        .filter(|p| p.is_file() && is_candidate_exe(p))
        .or_else(|| primary_exe.clone());
    let exe_name = primary_exe
        .as_ref()
        .or(icon_exe.as_ref())
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_ascii_lowercase());
    let icon_path = icon_exe.as_ref().map(|p| p.to_string_lossy().to_string());
    let working_dir = Some(install_loc.to_string_lossy().to_string());

    Some(GameEntry {
        id: generate_id(&target),
        title,
        target,
        args: String::new(),
        working_dir,
        icon_path,
        icon_index: 0,
        category: EntryCategory::Game,
        accent_rgb: [56, 189, 248],
        is_uri: true,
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

/// Parses Epic Games Launcher v2's append-only `installations.jsonl` file.
/// Replays entries by `installationId` (latest entry wins; `"deleted": true` removes it),
/// keeping only completed Windows installs whose directories exist on disk.
fn parse_eglv2_installations_jsonl(text: &str) -> Vec<GameEntry> {
    let mut latest: std::collections::BTreeMap<String, serde_json::Value> =
        std::collections::BTreeMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        let Some(id) = val.get("installationId").and_then(|v| v.as_str()) else {
            continue;
        };
        if val.get("deleted").and_then(|v| v.as_bool()).unwrap_or(false) {
            latest.remove(id);
        } else {
            latest.insert(id.to_string(), val);
        }
    }

    let db = load_known_games_db();
    let mut out = Vec::new();
    for val in latest.into_values() {
        if !val.get("complete").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        if let Some(plat) = val.get("platform").and_then(|v| v.as_str()) {
            if !plat.eq_ignore_ascii_case("windows") {
                continue;
            }
        }
        let Some(dir_str) = val.get("dir").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(ns) = val.get("namespace").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(item_id) = val.get("itemId").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(artifact_id) = val.get("artifactId").and_then(|v| v.as_str()) else {
            continue;
        };
        if artifact_id.trim().to_ascii_uppercase().starts_with("UE_") {
            continue;
        }
        let install_loc = PathBuf::from(dir_str.replace('/', "\\"));
        let hint_exe = val
            .get("launchExecutable")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|rel| install_loc.join(rel.replace('/', "\\")));

        let friendly_title = match_known_game_in_dir(&install_loc, &db)
            .map(|(n, _)| n)
            .unwrap_or_else(|| {
                if !artifact_id.trim().is_empty() && !artifact_id.eq_ignore_ascii_case("sugar") {
                    artifact_id.trim().to_string()
                } else {
                    install_loc
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| artifact_id.to_string())
                }
            });

        let target = format!(
            "com.epicgames.launcher://apps/{ns}:{item_id}:{artifact_id}?action=launch"
        );
        if let Some(entry) = build_epic_game_entry(friendly_title, target, install_loc, hint_exe) {
            out.push(entry);
        }
    }
    out
}

fn scan_epic_uninstall_registry(out: &mut Vec<(&'static str, GameEntry)>, log: &mut ScanLog) {
    let before = out.len();
    let mut inspect_entry = |disp: String, install_loc: String, uninstall: String, display_icon: Option<String>| {
        let Some(target) = parse_epic_launch_uri_from_uninstall(&uninstall) else {
            return;
        };
        let title = disp.trim().to_string();
        let dir = PathBuf::from(install_loc.trim().trim_matches('"'));
        let hint_exe = display_icon.as_deref().map(strip_icon_index);
        if let Some(entry) = build_epic_game_entry(title, target, dir, hint_exe) {
            out.push(("Epic", entry));
        }
    };

    let hkcu_base = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    for sub in list_hkcu_subkeys(hkcu_base) {
        let key = format!(r"{hkcu_base}\{sub}");
        let Some(uninst) = read_hkcu_string(&key, "UninstallString") else {
            continue;
        };
        if !uninst.to_ascii_lowercase().contains("com.epicgames.launcher://apps/") {
            continue;
        }
        let disp = read_hkcu_string(&key, "DisplayName").unwrap_or_default();
        let loc = read_hkcu_string(&key, "InstallLocation").unwrap_or_default();
        let icon = read_hkcu_string(&key, "DisplayIcon");
        inspect_entry(disp, loc, uninst, icon);
    }

    for hklm_base in [
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        for sub in list_hklm_subkeys(hklm_base) {
            let key = format!(r"{hklm_base}\{sub}");
            let Some(uninst) = read_hklm_string(&key, "UninstallString") else {
                continue;
            };
            if !uninst.to_ascii_lowercase().contains("com.epicgames.launcher://apps/") {
                continue;
            }
            let disp = read_hklm_string(&key, "DisplayName").unwrap_or_default();
            let loc = read_hklm_string(&key, "InstallLocation").unwrap_or_default();
            let icon = read_hklm_string(&key, "DisplayIcon");
            inspect_entry(disp, loc, uninst, icon);
        }
    }
    log.push(format!("epic(uninstall): found {} installed game(s)", out.len() - before));
}

fn scan_epic(out: &mut Vec<(&'static str, GameEntry)>, log: &mut ScanLog) {
    // 1. Uninstall registry entries first (exact official DisplayName for both Epic v1 & v2)
    scan_epic_uninstall_registry(out, log);

    // 2. Classic Epic v1 `.item` manifests
    let manifest_dirs = discover_epic_manifest_dirs();
    if !manifest_dirs.is_empty() {
        log.push(format!("epic(v1): scanning manifest dir(s): {:?}", manifest_dirs));
        let before = out.len();
        for manifests_dir in manifest_dirs {
            let Ok(entries) = fs::read_dir(&manifests_dir) else {
                continue;
            };
            for ent in entries.flatten() {
                let path = ent.path();
                if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| !s.eq_ignore_ascii_case("item"))
                    .unwrap_or(true)
                {
                    continue;
                }
                let Ok(text) = fs::read_to_string(&path) else {
                    continue;
                };
                if let Some(entry) = parse_installed_epic_manifest(&text) {
                    out.push(("Epic", entry));
                }
            }
        }
        log.push(format!("epic(v1): found {} installed game(s)", out.len() - before));
    } else {
        log.push("epic(v1): no classic .item manifest directory found".to_string());
    }

    // 3. New Epic Games Launcher v2 (`com.epicgames.eglv2\installations.jsonl`)
    let jsonl_files = discover_eglv2_installations_files();
    if !jsonl_files.is_empty() {
        let before = out.len();
        for jf in jsonl_files {
            log.push(format!("epic(v2): scanning {}", jf.display()));
            if let Ok(text) = fs::read_to_string(&jf) {
                for entry in parse_eglv2_installations_jsonl(&text) {
                    out.push(("Epic", entry));
                }
            }
        }
        log.push(format!("epic(v2): found {} installed game(s)", out.len() - before));
    }
}

/// Parses an Epic Games `.item` manifest and strictly verifies:
/// - `bIsIncompleteInstall` is not `true`
/// - `AppName` / `DisplayName` is not Unreal Engine (`UE_*`) or a blocked non-game tool
/// - `InstallLocation` exists on disk and is non-empty.
fn parse_installed_epic_manifest(text: &str) -> Option<GameEntry> {
    let val = serde_json::from_str::<serde_json::Value>(text).ok()?;
    if val
        .get("bIsIncompleteInstall")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return None;
    }
    let title = val.get("DisplayName").and_then(|v| v.as_str())?.trim();
    if title.is_empty() || is_blocked_non_game_title(title) {
        return None;
    }
    let title_upper = title.to_ascii_uppercase();
    if title_upper.starts_with("UE_") || title_upper.starts_with("UNREAL ENGINE") {
        return None;
    }
    let catalog_ns = val.get("CatalogNamespace").and_then(|v| v.as_str())?;
    let catalog_id = val.get("CatalogItemId").and_then(|v| v.as_str())?;
    let app_name = val.get("AppName").and_then(|v| v.as_str())?;
    if app_name.trim().to_ascii_uppercase().starts_with("UE_") {
        return None;
    }
    let install_loc = val
        .get("InstallLocation")
        .and_then(|v| v.as_str())
        .map(PathBuf::from)?;
    if !install_loc.is_dir() {
        return None;
    }
    let has_content = fs::read_dir(&install_loc)
        .ok()
        .and_then(|mut rd| rd.next())
        .is_some();
    if !has_content {
        return None;
    }
    let launch_exe = val
        .get("LaunchExecutable")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty());

    let target = format!(
        "com.epicgames.launcher://apps/{catalog_ns}:{catalog_id}:{app_name}?action=launch"
    );
    let full_exe = launch_exe
        .map(|rel| install_loc.join(rel))
        .filter(|p| p.exists() && is_candidate_exe(p))
        .or_else(|| find_primary_game_exe(&install_loc));
    let exe_name = full_exe
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_ascii_lowercase());
    let icon_path = full_exe.as_ref().map(|p| p.to_string_lossy().to_string());
    let working_dir = Some(install_loc.to_string_lossy().to_string());

    Some(GameEntry {
        id: generate_id(&target),
        title: title.to_string(),
        target,
        args: String::new(),
        working_dir,
        icon_path,
        icon_index: 0,
        category: EntryCategory::Game,
        accent_rgb: [56, 189, 248],
        is_uri: true,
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

fn scan_gog(out: &mut Vec<(&'static str, GameEntry)>, log: &mut ScanLog) {
    let before = out.len();
    for base in [r"SOFTWARE\WOW6432Node\GOG.com\Games", r"SOFTWARE\GOG.com\Games"] {
        for sub in list_hklm_subkeys(base) {
            let key = format!(r"{base}\{sub}");
            let Some(exe) = read_hklm_string(&key, "exe") else {
                continue;
            };
            let p = Path::new(&exe);
            if !p.exists() || !is_candidate_exe(p) {
                continue;
            }
            if let Some(mut entry) = resolve_dropped_path(p) {
                if let Some(name) = read_hklm_string(&key, "gameName") {
                    if !name.trim().is_empty() {
                        entry.title = name.trim().to_string();
                    }
                }
                entry.category = EntryCategory::Game;
                out.push(("GOG", entry));
            }
        }
    }
    log.push(format!("gog: found {} installed game(s)", out.len() - before));
}

fn scan_ubisoft(out: &mut Vec<(&'static str, GameEntry)>, log: &mut ScanLog) {
    let before = out.len();
    for base in [
        r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs",
        r"SOFTWARE\Ubisoft\Launcher\Installs",
    ] {
        for sub in list_hklm_subkeys(base) {
            let key = format!(r"{base}\{sub}");
            let Some(install_dir) = read_hklm_string(&key, "InstallDir") else {
                continue;
            };
            let dir = Path::new(&install_dir);
            if !dir.is_dir() {
                continue;
            }
            if let Some(mut entry) = detect_standalone_game_dir(dir) {
                entry.category = EntryCategory::Game;
                entry.working_dir = Some(dir.to_string_lossy().to_string());
                if let Some(best_icon) = crate::icons::resolve_game_icon_source(&entry) {
                    entry.icon_path = Some(best_icon.to_string_lossy().to_string());
                    entry.icon_index = 0;
                }
                out.push(("Ubisoft", entry));
            }
        }
    }
    log.push(format!("ubisoft: found {} installed game(s)", out.len() - before));
}

fn scan_ea_games(out: &mut Vec<(&'static str, GameEntry)>, log: &mut ScanLog) {
    let before = out.len();
    let mut try_ea_dir = |dir_raw: &str, title_hint: Option<&str>| {
        let dir = Path::new(dir_raw.trim().trim_matches('"'));
        let low = dir.to_string_lossy().to_ascii_lowercase();
        if !dir.is_dir() || low.contains("ea desktop") || low.ends_with("\\origin") {
            return;
        }
        if let Some(mut entry) = detect_standalone_game_dir(dir) {
            if let Some(t) = title_hint.filter(|s| !s.trim().is_empty()) {
                if !is_blocked_non_game_title(t) {
                    entry.title = t.trim().to_string();
                }
            }
            entry.category = EntryCategory::Game;
            entry.working_dir = Some(dir.to_string_lossy().to_string());
            out.push(("EA", entry));
        }
    };

    for base in [r"SOFTWARE\WOW6432Node\EA Games", r"SOFTWARE\EA Games"] {
        for sub in list_hklm_subkeys(base) {
            let key = format!(r"{base}\{sub}");
            if let Some(install_dir) = read_hklm_string(&key, "Install Dir") {
                try_ea_dir(&install_dir, Some(&sub));
            }
        }
    }
    for base in [
        r"SOFTWARE\WOW6432Node\Electronic Arts",
        r"SOFTWARE\Electronic Arts",
    ] {
        for sub in list_hklm_subkeys(base) {
            let sub_low = sub.to_ascii_lowercase();
            if sub_low.contains("ea desktop") || sub_low.contains("ea core") || sub_low == "origin" {
                continue;
            }
            let key = format!(r"{base}\{sub}");
            if let Some(install_dir) = read_hklm_string(&key, "Install Dir")
                .or_else(|| read_hklm_string(&key, "InstallLocation"))
            {
                try_ea_dir(&install_dir, Some(&sub));
            }
        }
    }
    for base in [
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        for sub in list_hklm_subkeys(base) {
            let key = format!(r"{base}\{sub}");
            let pub_name = read_hklm_string(&key, "Publisher").unwrap_or_default();
            if !pub_name.to_ascii_lowercase().contains("electronic arts") {
                continue;
            }
            let disp = read_hklm_string(&key, "DisplayName").unwrap_or_default();
            if disp.trim().is_empty() || is_blocked_non_game_title(&disp) {
                continue;
            }
            if let Some(loc) = read_hklm_string(&key, "InstallLocation") {
                try_ea_dir(&loc, Some(&disp));
            }
        }
    }
    for drive in b'C'..=b'Z' {
        for rel in ["EA Games", r"Program Files\EA Games"] {
            let root = PathBuf::from(format!("{}:\\{}", drive as char, rel));
            let Ok(entries) = fs::read_dir(&root) else {
                continue;
            };
            for ent in entries.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    try_ea_dir(&p.to_string_lossy(), Some(&name));
                }
            }
        }
    }
    log.push(format!("ea: found {} installed game(s)", out.len() - before));
}

fn scan_battlenet_games(out: &mut Vec<(&'static str, GameEntry)>, log: &mut ScanLog) {
    let before = out.len();
    let base = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    for sub in list_hklm_subkeys(base) {
        let key = format!(r"{base}\{sub}");
        let pub_name = read_hklm_string(&key, "Publisher").unwrap_or_default();
        if !pub_name.to_ascii_lowercase().contains("blizzard") {
            continue;
        }
        let disp = read_hklm_string(&key, "DisplayName").unwrap_or_default();
        if disp.trim().is_empty() || is_blocked_non_game_title(&disp) {
            continue;
        }
        let Some(install_loc) = read_hklm_string(&key, "InstallLocation") else {
            continue;
        };
        let dir = Path::new(install_loc.trim().trim_matches('"'));
        if !dir.is_dir() {
            continue;
        }
        if let Some(mut entry) = detect_standalone_game_dir(dir) {
            entry.title = disp.trim().to_string();
            entry.category = EntryCategory::Game;
            entry.working_dir = Some(dir.to_string_lossy().to_string());
            out.push(("Battle.net", entry));
        }
    }
    log.push(format!("battlenet: found {} installed game(s)", out.len() - before));
}

/// Extracts `product_install_full_path` (or `product_install_root`) from a Riot
/// `*.product_settings.yaml` metadata file, rejecting Riot Client itself.
pub(crate) fn parse_riot_product_yaml(yaml: &str) -> Option<PathBuf> {
    let mut full_path: Option<String> = None;
    let mut root_path: Option<String> = None;
    for line in yaml.lines() {
        let trimmed = line.trim();
        for (key, slot) in [
            ("product_install_full_path:", &mut full_path),
            ("product_install_root:", &mut root_path),
        ] {
            if let Some(rest) = trimmed.strip_prefix(key) {
                let cleaned = rest
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .replace('/', "\\");
                if !cleaned.is_empty() {
                    *slot = Some(cleaned);
                }
            }
        }
    }
    let chosen = full_path.or(root_path)?;
    let low = chosen.to_ascii_lowercase();
    if low.contains("riot client") || low.ends_with("riotclient") {
        return None;
    }
    Some(PathBuf::from(chosen))
}

fn friendly_riot_title(dir: &Path, fallback_id: &str) -> String {
    let id_l = fallback_id.to_ascii_lowercase();
    let dir_l = dir.to_string_lossy().to_ascii_lowercase();
    if id_l.contains("valorant") || dir_l.contains("valorant") {
        "VALORANT".to_string()
    } else if id_l.contains("league_of_legends") || dir_l.contains("league of legends") {
        "League of Legends".to_string()
    } else if id_l.contains("bacon") || dir_l.contains("runeterra") {
        "Legends of Runeterra".to_string()
    } else if id_l.contains("lion") || dir_l.contains("2xko") {
        "2XKO".to_string()
    } else {
        dir.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|s| !s.eq_ignore_ascii_case("live"))
            .or_else(|| {
                dir.parent()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string())
            })
            .unwrap_or_else(|| fallback_id.to_string())
    }
}

fn try_add_riot_game_dir(
    dir: &Path,
    title_hint: &str,
    db: &[KnownGameSpec],
    out: &mut Vec<(&'static str, GameEntry)>,
) {
    if !dir.is_dir() || is_blocked_non_game_title(title_hint) {
        return;
    }
    let live_dir = dir.join("live");
    let scan_dir = if live_dir.is_dir() {
        live_dir
    } else {
        dir.to_path_buf()
    };
    if let Some((known_name, exe)) = match_known_game_in_dir(&scan_dir, db) {
        if let Some(mut entry) = resolve_dropped_path(&exe) {
            entry.title = if title_hint.is_empty() {
                known_name
            } else {
                title_hint.to_string()
            };
            entry.category = EntryCategory::Game;
            entry.working_dir = Some(scan_dir.to_string_lossy().to_string());
            out.push(("Riot", entry));
            return;
        }
    }
    if let Some(mut entry) = detect_standalone_game_dir(&scan_dir) {
        if !title_hint.is_empty() {
            entry.title = title_hint.to_string();
        }
        entry.category = EntryCategory::Game;
        entry.working_dir = Some(scan_dir.to_string_lossy().to_string());
        out.push(("Riot", entry));
    }
}

fn scan_riot_games(out: &mut Vec<(&'static str, GameEntry)>, log: &mut ScanLog) {
    let before = out.len();
    let db = load_known_games_db();

    // 1. Check RiotClientInstalls.json presence for diagnostics (never add Riot Client itself)
    let installs_json = Path::new(r"C:\ProgramData\Riot Games\RiotClientInstalls.json");
    if installs_json.is_file() {
        log.push("riot: found RiotClientInstalls.json".to_string());
    }

    // 2. Scan C:\ProgramData\Riot Games\Metadata\*\*.product_settings.yaml
    let meta_root = Path::new(r"C:\ProgramData\Riot Games\Metadata");
    if let Ok(entries) = fs::read_dir(meta_root) {
        for ent in entries.flatten() {
            let sub = ent.path();
            if !sub.is_dir() {
                continue;
            }
            let prod_id = sub
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if prod_id.to_ascii_lowercase().contains("riot_client") {
                continue;
            }
            if let Ok(files) = fs::read_dir(&sub) {
                for f in files.flatten() {
                    let fp = f.path();
                    let fname = fp
                        .file_name()
                        .map(|n| n.to_string_lossy().to_ascii_lowercase())
                        .unwrap_or_default();
                    if !fname.ends_with(".product_settings.yaml") {
                        continue;
                    }
                    if let Ok(yaml) = fs::read_to_string(&fp) {
                        if let Some(install_dir) = parse_riot_product_yaml(&yaml) {
                            let title = friendly_riot_title(&install_dir, &prod_id);
                            try_add_riot_game_dir(&install_dir, &title, &db, out);
                        }
                    }
                }
            }
        }
    }

    // 3. Scan Riot Uninstall registry entries (HKCU & HKLM WOW6432Node)
    let uninstall_hkcu = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    for sub in list_hkcu_subkeys(uninstall_hkcu) {
        if !sub.to_ascii_lowercase().starts_with("riot game ") {
            continue;
        }
        let key = format!(r"{uninstall_hkcu}\{sub}");
        let disp = read_hkcu_string(&key, "DisplayName").unwrap_or_default();
        if disp.trim().is_empty() || is_blocked_non_game_title(&disp) {
            continue;
        }
        if let Some(loc) = read_hkcu_string(&key, "InstallLocation") {
            let dir = PathBuf::from(loc.trim().trim_matches('"'));
            try_add_riot_game_dir(&dir, disp.trim(), &db, out);
        }
    }
    let uninstall_hklm = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    for sub in list_hklm_subkeys(uninstall_hklm) {
        if !sub.to_ascii_lowercase().starts_with("riot game ") {
            continue;
        }
        let key = format!(r"{uninstall_hklm}\{sub}");
        let disp = read_hklm_string(&key, "DisplayName").unwrap_or_default();
        if disp.trim().is_empty() || is_blocked_non_game_title(&disp) {
            continue;
        }
        if let Some(loc) = read_hklm_string(&key, "InstallLocation") {
            let dir = PathBuf::from(loc.trim().trim_matches('"'));
            try_add_riot_game_dir(&dir, disp.trim(), &db, out);
        }
    }

    // 4. Fallback: scan X:\Riot Games\<Game>
    for drive in b'C'..=b'Z' {
        let root_str = format!("{}:\\Riot Games", drive as char);
        let root = Path::new(&root_str);
        if !root.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for ent in entries.flatten() {
            let dir = ent.path();
            if !dir.is_dir() {
                continue;
            }
            let dname = dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            try_add_riot_game_dir(&dir, &dname, &db, out);
        }
    }
    log.push(format!("riot: found {} installed game(s)", out.len() - before));
}

/// Scans `X:\XboxGames` for PC Game Pass / Microsoft Store games using `MicrosoftGame.Config`.
fn scan_xbox_games(out: &mut Vec<(&'static str, GameEntry)>, log: &mut ScanLog) {
    let before = out.len();
    for drive in b'C'..=b'Z' {
        let root_str = format!("{}:\\XboxGames", drive as char);
        let root = Path::new(&root_str);
        if !root.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for ent in entries.flatten() {
            let dir = ent.path();
            if !dir.is_dir() {
                continue;
            }
            let content_dir = dir.join("Content");
            let base = if content_dir.is_dir() {
                content_dir
            } else {
                dir.clone()
            };
            let cfg_path = base.join("MicrosoftGame.Config");
            if let Ok(xml) = fs::read_to_string(&cfg_path) {
                let title = extract_xml_attr(&xml, "DefaultDisplayName")
                    .or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()));
                let exe_rel = extract_xml_attr(&xml, "Name")
                    .filter(|s| s.to_ascii_lowercase().ends_with(".exe"));
                let exe_path = exe_rel
                    .map(|rel| base.join(rel))
                    .filter(|p| p.exists())
                    .or_else(|| find_primary_game_exe(&base));
                if let (Some(t), Some(ep)) = (title, exe_path) {
                    if !is_blocked_non_game_title(&t) && is_candidate_exe(&ep) {
                        if let Some(mut entry) = resolve_dropped_path(&ep) {
                            entry.title = t;
                            entry.category = EntryCategory::Game;
                            out.push(("Xbox", entry));
                        }
                    }
                }
            }
        }
    }
    log.push(format!("xbox: found {} installed game(s)", out.len() - before));
}

const KNOWN_GAMES_JSON: &str = include_str!("../assets/known_games.json");

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct KnownGameSpec {
    pub name: String,
    pub executables: Vec<String>,
    #[serde(default)]
    pub folder_hints: Vec<String>,
}

pub(crate) fn load_known_games_db() -> Vec<KnownGameSpec> {
    serde_json::from_str::<Vec<KnownGameSpec>>(KNOWN_GAMES_JSON).unwrap_or_default()
}

/// Searches `dir` (up to depth 3) for an executable matching an entry in the
/// embedded `known_games.json` database. Never matches unknown apps or utilities.
pub(crate) fn match_known_game_in_dir(
    dir: &Path,
    db: &[KnownGameSpec],
) -> Option<(String, PathBuf)> {
    let mut exes = Vec::new();
    collect_exes_recursive(dir, 0, &mut exes);
    if exes.is_empty() {
        return None;
    }
    let dir_lower = dir.to_string_lossy().to_ascii_lowercase();
    let mut best: Option<(u8, String, PathBuf)> = None;
    for exe in exes {
        let Some(fname) = exe.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        for spec in db {
            if spec
                .executables
                .iter()
                .any(|known| known.eq_ignore_ascii_case(fname))
            {
                let hint_match = spec
                    .folder_hints
                    .iter()
                    .any(|h| !h.is_empty() && dir_lower.contains(&h.to_ascii_lowercase()));
                let score = if hint_match { 2 } else { 1 };
                if best.as_ref().map(|(s, _, _)| score > *s).unwrap_or(true) {
                    best = Some((score, spec.name.clone(), exe.clone()));
                }
            }
        }
    }
    best.map(|(_, name, exe)| (name, exe))
}

/// Scans common standalone game directories and non-system drive top-level folders,
/// strictly accepting ONLY games matched in the embedded `known_games.json` database.
fn scan_known_games_db(out: &mut Vec<(&'static str, GameEntry)>, log: &mut ScanLog) {
    let db = load_known_games_db();
    let before = out.len();
    let mut candidate_dirs: Vec<PathBuf> = Vec::new();

    // 1. Dedicated game container roots across drives C..=Z
    const GAME_CONTAINERS: &[&str] = &[
        "Games",
        "My Games",
        "PC Games",
        "Installed Games",
        "Standalone Games",
        "Epic Games",
        "EA Games",
        r"Program Files\Games",
        r"Program Files\Epic Games",
        r"Program Files\EA Games",
        r"Program Files (x86)\Games",
        r"Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games",
        "FitGirl",
        "SteamRIP",
        "AnkerGames",
    ];
    for drive in b'C'..=b'Z' {
        for container in GAME_CONTAINERS {
            let root = PathBuf::from(format!("{}:\\{}", drive as char, container));
            if let Ok(entries) = fs::read_dir(&root) {
                for ent in entries.flatten() {
                    let p = ent.path();
                    if p.is_dir() {
                        candidate_dirs.push(p);
                    }
                }
            }
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let user_games = PathBuf::from(profile).join("Games");
        if let Ok(entries) = fs::read_dir(&user_games) {
            for ent in entries.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    candidate_dirs.push(p);
                }
            }
        }
    }

    // 2. Top-level folders on non-system drives (D..=Z), skipping OS/store/dev folders
    const SKIP_DRIVE_ROOTS: &[&str] = &[
        "$recycle.bin",
        "system volume information",
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
        "users",
        "temp",
        "tmp",
        "recovery",
        "perflogs",
        "msocache",
        "config.msi",
        "steam",
        "steamlibrary",
        "epic games",
        "riot games",
        "xboxgames",
        "games",
        "my games",
        "pc games",
        "installed games",
        "standalone games",
    ];
    for drive in b'D'..=b'Z' {
        let root = PathBuf::from(format!("{}:\\", drive as char));
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for ent in entries.flatten() {
            let p = ent.path();
            if !p.is_dir() {
                continue;
            }
            let dname = p
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if dname.starts_with('.') || SKIP_DRIVE_ROOTS.contains(&dname.as_str()) {
                continue;
            }
            candidate_dirs.push(p);
        }
    }

    for dir in candidate_dirs {
        let dlow = dir
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if is_skipped_standalone_name(&dlow) {
            continue;
        }
        if let Some((game_name, exe)) = match_known_game_in_dir(&dir, &db) {
            if let Some(mut entry) = resolve_dropped_path(&exe) {
                entry.title = game_name;
                entry.category = EntryCategory::Game;
                entry.working_dir = Some(dir.to_string_lossy().to_string());
                out.push(("KnownDB", entry));
            }
        }
    }

    log.push(format!(
        "known_db: loaded {} specs, found {} standalone game(s)",
        db.len(),
        out.len() - before
    ));
}

fn is_skipped_standalone_name(name_low: &str) -> bool {
    const EXACT: &[&str] = &[
        "$recycle.bin",
        "system volume information",
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
        "users",
        "temp",
        "tmp",
        "recovery",
        "perflogs",
        "msocache",
        "config.msi",
        "steam",
        "steamlibrary",
        "steamcmd",
        "epic games",
        "riot games",
        "battle.net",
        "xboxgames",
        "games",
        "my games",
        "pc games",
        "installed games",
        "standalone games",
        "old games",
        "amg games",
        "ankergames",
        "fitgirl",
        "steamrip",
        "saved games",
        "playnite",
        "bitlab",
        "rust",
        "downloads",
        "documents",
        "music",
        "videos",
        "movies",
        "pictures",
        "photos",
        "backups",
        "backup",
        "lost",
        "win10",
        "win11",
        "source",
        "dev",
        "tools",
        "redist",
        "_redist",
        "_commonredist",
        "common redist",
        "~common redist",
    ];
    if name_low.starts_with('.') || EXACT.contains(&name_low) {
        return true;
    }
    const SUBSTR: &[&str] = &[
        "graphics mod",
        "tfc installer",
        "latestinstaller",
        "gamesavemanager",
        "mumuplayer",
        "txgameassistant",
        "xboxchecker",
        "questxbox",
        "wonderful moment",
        "netmarble",
        "steamcmd",
        "redist",
        "fsr3",
        "backup_",
        "backup ",
        "lost partition",
        "tportable",
        "lmstudio",
        "lm studio",
        "webtoon",
    ];
    SUBSTR.iter().any(|s| name_low.contains(s))
}

fn has_release_game_tag(name_low: &str) -> bool {
    const TAGS: &[&str] = &[
        "-ankergames",
        "-steamrip",
        "steamrip.com",
        "-ofme",
        "-fitgirl",
        "[fitgirl",
        "-dodi",
        "-elamigos",
        "-codex",
        "-rune",
        "-tenoke",
        "-razor1911",
        "-plaza",
        "-skidrow",
        "-flt",
        "the complete edition",
        "goty edition",
        "wifi4games",
    ];
    TAGS.iter().any(|t| name_low.contains(t))
}

fn has_game_engine_marker(dir: &Path, depth: u32, budget: &mut usize) -> bool {
    if depth > 3 || *budget == 0 {
        return false;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return false;
    };
    for ent in rd.flatten() {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        let p = ent.path();
        let name = ent.file_name().to_string_lossy().to_ascii_lowercase();
        if p.is_dir() {
            if matches!(
                name.as_str(),
                "redist"
                    | "_redist"
                    | "_commonredist"
                    | "common redist"
                    | "~common redist"
                    | "directx"
                    | "vcredist"
                    | "md5"
                    | "support"
                    | "mods"
                    | "mod"
                    | "backup"
                    | "backup crack"
                    | "downloads"
                    | "node_modules"
            ) || name.contains("downgrade")
            {
                continue;
            }
            if name.ends_with("_data") && name.len() > 6 {
                return true;
            }
            if name == "win64" || name == "win32" {
                let parent = dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if parent == "binaries" {
                    return true;
                }
            }
            if has_game_engine_marker(&p, depth + 1, budget) {
                return true;
            }
        } else if matches!(
            name.as_str(),
            "steam_api64.dll"
                | "steam_api.dll"
                | "steam_emu.ini"
                | "onlinefix64.dll"
                | "onlinefix.ini"
                | "eossdk-win64-shipping.dll"
                | "galaxy64.dll"
        ) {
            return true;
        }
    }
    false
}

/// Broad, zero-false-positive standalone game scanner covering games NOT in `known_games.json`
/// (e.g. portable/repack/indie folders across drives `D..=Z` and dedicated game containers).
fn scan_standalone_games_with_progress<F>(
    out: &mut Vec<(&'static str, GameEntry)>,
    log: &mut ScanLog,
    mut on_frac: F,
) where
    F: FnMut(f32),
{
    let before = out.len();
    let mut dirs: Vec<(PathBuf, bool)> = Vec::new(); // (path, is_dedicated_game_container)
    let mut seen_dirs: HashSet<String> = HashSet::new();

    let mut push_dir = |p: PathBuf, in_container: bool| {
        if !p.is_dir() {
            return;
        }
        let dname = p
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if is_skipped_standalone_name(&dname) {
            return;
        }
        let key = p.to_string_lossy().to_ascii_lowercase();
        if seen_dirs.insert(key) {
            dirs.push((p, in_container));
        }
    };

    const CONTAINERS: &[&str] = &[
        "Games",
        "My Games",
        "PC Games",
        "Installed Games",
        "Standalone Games",
        "Old games",
        "amg games",
        "FitGirl",
        "SteamRIP",
        r"AnkerGames\Games",
        r"AnkerGames\AnkerGames\Games",
    ];
    for drive in b'C'..=b'Z' {
        for c in CONTAINERS {
            let root = PathBuf::from(format!("{}:\\{}", drive as char, c));
            if let Ok(rd) = fs::read_dir(&root) {
                for ent in rd.flatten() {
                    push_dir(ent.path(), true);
                }
            }
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let user_games = PathBuf::from(profile).join("Games");
        if let Ok(rd) = fs::read_dir(&user_games) {
            for ent in rd.flatten() {
                push_dir(ent.path(), true);
            }
        }
    }

    // Top-level folders on non-system drives (D..=Z)
    for drive in b'D'..=b'Z' {
        let root = PathBuf::from(format!("{}:\\", drive as char));
        if let Ok(rd) = fs::read_dir(&root) {
            for ent in rd.flatten() {
                push_dir(ent.path(), false);
            }
        }
    }

    let total_dirs = dirs.len().max(1);
    for (idx, (dir, in_container)) in dirs.into_iter().enumerate() {
        on_frac(idx as f32 / total_dirs as f32);
        let name_low = dir
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let strong_game = in_container
            || has_release_game_tag(&name_low)
            || {
                let mut budget = 350usize;
                has_game_engine_marker(&dir, 0, &mut budget)
            };
        if !strong_game {
            continue;
        }
        let Some(mut entry) = detect_standalone_game_dir(&dir) else {
            continue;
        };
        entry.category = EntryCategory::Game;
        entry.working_dir = Some(dir.to_string_lossy().to_string());
        if !is_blocked_non_game_title(&entry.title) {
            out.push(("Standalone", entry));
        }
    }
    on_frac(1.0);

    log.push(format!(
        "standalone: found {} game(s)",
        out.len() - before
    ));
}

fn extract_xml_attr(xml: &str, attr_name: &str) -> Option<String> {
    let needle = format!("{attr_name}=\"");
    let start = xml.find(&needle)? + needle.len();
    let end = xml[start..].find('"')?;
    let val = xml[start..start + end].trim();
    if val.is_empty() || val.starts_with("ms-resource:") {
        None
    } else {
        Some(val.to_string())
    }
}

/// Checks a candidate directory (or 1 nested same-name folder) for a real game executable.
fn detect_standalone_game_dir(dir: &Path) -> Option<GameEntry> {
    let exe = find_primary_game_exe(dir).or_else(|| {
        // Handle nested game folders like `GameName [Repack]\GameName\Game.exe`
        fs::read_dir(dir).ok()?.flatten().find_map(|sub| {
            let sp = sub.path();
            if sp.is_dir() {
                let sname = sp
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if sname == "md5" || sname == "redist" || sname == "_commonredist" {
                    return None;
                }
                find_primary_game_exe(&sp)
            } else {
                None
            }
        })
    })?;

    // Derive clean display title from the outer folder name (usually cleaner than `Shipping.exe`)
    let raw_folder = dir.file_name()?.to_string_lossy().to_string();
    let title = clean_game_folder_title(&raw_folder, &exe);
    let mut entry = resolve_dropped_path(&exe)?;
    entry.title = title;
    entry.category = detect_category(&entry.title, &entry.target);
    Some(entry)
}

/// Locates the primary game executable inside a directory (supports top-level,
/// Unreal `Binaries\Win64\*.exe`, and Unity `*_Data` layouts).
fn find_primary_game_exe(dir: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut has_unity_data = false;

    if let Ok(entries) = fs::read_dir(dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_dir() {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if name.ends_with("_data") {
                    has_unity_data = true;
                }
                if !matches!(
                    name.as_str(),
                    "support"
                        | "redist"
                        | "_redist"
                        | "_commonredist"
                        | "common redist"
                        | "~common redist"
                        | "battleye"
                        | "easyanticheat"
                        | "directx"
                        | "vcredist"
                        | "md5"
                        | "tld_dlc"
                        | "bonus"
                        | "soundtrack"
                        | "artbook"
                        | "extras"
                        | "backup crack"
                        | "crack"
                ) && !name.contains("redist")
                    && !name.contains("downgrade")
                {
                    collect_exes_recursive(&p, 1, &mut candidates);
                }
            } else if is_candidate_exe(&p) {
                candidates.push(p);
            }
        }
    }

    if candidates.is_empty() {
        return None;
    }

    let dir_norm = normalize_title(
        dir.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default(),
    );
    let best = candidates
        .into_iter()
        .max_by_key(|p| {
            let sz = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            let path_l = p.to_string_lossy().to_ascii_lowercase();
            let stem_l = p
                .file_stem()
                .map(|n| normalize_title(&n.to_string_lossy()))
                .unwrap_or_default();
            let mut score: i64 = sz.min(180_000_000) as i64;
            if path_l.contains("win64-shipping") {
                score += 220_000_000;
            } else if path_l.contains("\\binaries\\win64\\") {
                score += 90_000_000;
            } else if path_l.contains("\\binaries\\win32\\") {
                score += 80_000_000;
            }
            if !stem_l.is_empty() && stem_l.len() >= 3 && dir_norm.contains(&stem_l) {
                score += 75_000_000;
            }
            if stem_l == "launcher" || stem_l.ends_with("launcher") {
                score -= 40_000_000;
            }
            if stem_l.contains("probe") || stem_l.contains("config") {
                score -= 100_000_000;
            }
            if stem_l.ends_with("trial") {
                score -= 50_000_000;
            }
            score
        })?;

    let size = fs::metadata(&best).map(|m| m.len()).unwrap_or(0);
    let path_l = best.to_string_lossy().to_ascii_lowercase();
    let strong_signal = has_unity_data
        || path_l.contains("\\binaries\\win64\\")
        || path_l.contains("\\binaries\\win32\\")
        || path_l.contains("\\games\\")
        || path_l.contains("\\old games\\")
        || path_l.contains("\\steamapps\\")
        || path_l.contains("\\epic games\\")
        || path_l.contains("\\riot games\\")
        || path_l.contains("\\gog")
        || path_l.contains("\\xboxgames\\")
        || path_l.contains("fitgirl")
        || path_l.contains("steamrip")
        || path_l.contains("ankergames")
        || path_l.contains("-ofme")
        || size >= 8 * 1024 * 1024;

    if strong_signal {
        Some(best)
    } else {
        None
    }
}

fn collect_exes_recursive(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if depth > 4 {
        return;
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_file() && is_candidate_exe(&p) {
                out.push(p);
            } else if p.is_dir() {
                let dname = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if matches!(
                    dname.as_str(),
                    "support"
                        | "redist"
                        | "_redist"
                        | "_commonredist"
                        | "common redist"
                        | "~common redist"
                        | "battleye"
                        | "easyanticheat"
                        | "directx"
                        | "vcredist"
                        | "md5"
                        | "tld_dlc"
                        | "bonus"
                        | "soundtrack"
                        | "artbook"
                        | "extras"
                        | "prereq"
                        | "backup crack"
                        | "crack"
                ) || dname.contains("redist")
                    || dname.contains("downgrade")
                {
                    continue;
                }
                collect_exes_recursive(&p, depth + 1, out);
            }
        }
    }
}

fn is_candidate_exe(p: &Path) -> bool {
    if !p
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("exe"))
        .unwrap_or(false)
    {
        return false;
    }
    let n = p
        .file_name()
        .map(|x| x.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    const SKIP: &[&str] = &[
        "upc.exe",
        "ubisoftgamelauncher",
        "ubisoftconnect",
        "uplay",
        "beservice",
        "unins000",
        "unins",
        "crashreporter",
        "crash",
        "redist",
        "vc_redist",
        "setup",
        "helper",
        "ue4prereq",
        "ueprereq",
        "dxsetup",
        "vcredist",
        "dotnet",
        "unitycrash",
        "easyanticheat",
        "battleye",
        "vanguard",
        "vgtray",
        "epicgameslauncher",
        "eadesktop",
        "galaxyclient",
        "riotclient",
        "battle.net",
        "rockstar",
        "losslessscaling",
        "blender",
        "obs64",
        "obs32",
        "soundpad",
        "wallpaper32",
        "wallpaper64",
        "updater",
        "uninstall",
        "quicksfv",
        "ue3redist",
        "physx",
        "dxwebsetup",
        "directx",
        "epicwebhelper",
        "crashreportclient",
        "gow3-probe",
        "ndp48",
        "ndp47",
        "ndp46",
        "localsend",
        "imagemagick",
        "telegram",
        "lm studio",
        "lmstudio",
        "code sorter",
        "tokenseg",
        "qbittorrent",
        "storemi",
        "vpn",
        "discord",
        "losslesscut",
        "streamtube",
        "redragon",
        "rewasd",
        "code_copier",
        "auto_register",
        "python",
        "node.exe",
        "ffmpeg",
        "cargo",
        "rustc",
        "rustup",
        "prismdeck",
        "game-island",
        "code.exe",
        "7z",
        "winrar",
    ];
    !SKIP.iter().any(|s| n.contains(s))
}

/// Strict blocklist for non-game apps, store launchers, Steam tools, anti-cheat,
/// and UWP/Xbox utility apps.
pub(crate) fn is_blocked_non_game_title(title: &str) -> bool {
    let low = title.trim().to_ascii_lowercase();
    if low.is_empty() {
        return true;
    }
    const EXACT_BLOCK: &[&str] = &[
        "steam",
        "epic games launcher",
        "ubisoft connect",
        "ea app",
        "origin",
        "battle.net",
        "riot client",
        "gog galaxy",
        "rockstar games launcher",
        "xbox",
        "microsoft store",
        "feedback hub",
        "gaming services",
        "blender",
        "soundpad",
        "obs studio",
        "lossless scaling",
        "wallpaper engine",
    ];
    if EXACT_BLOCK.iter().any(|&b| low == b) {
        return true;
    }
    const SUBSTR_BLOCK: &[&str] = &[
        "redistributable",
        "steamworks common",
        "steam linux runtime",
        "proton ",
        "proton-",
        "steamvr",
        "wallpaper engine",
        "lossless scaling",
        "obs studio",
        "soundpad",
        "dedicated server",
        "easyanticheat",
        "battleye",
        "vanguard",
        "crash reporter",
        "crashreport",
        "uninstall",
        "gaming services",
        "feedback hub",
        "microsoft store",
        "companion app",
        "xbox console companion",
    ];
    SUBSTR_BLOCK.iter().any(|s| low.contains(s))
        || low.ends_with(" soundtrack")
        || low.ends_with(" sdk")
        || low == "proton"
}

fn clean_game_folder_title(folder: &str, exe: &Path) -> String {
    let mut s = folder.to_string();
    // Strip common scene/repack/host suffixes case-insensitively
    for noise in [
        "[fitgirl repack]",
        "-steamrip.com",
        "steamrip.com",
        "-steamrip",
        "-ankergames",
        "ankergames",
        "-ofme",
        "-fitgirl",
        "-dodi",
        "-elamigos",
        "-codex",
        "-rune",
        "-tenoke",
        "-razor1911",
        "-plaza",
        "-skidrow",
        "-flt",
        "(win-nouac)",
        "[www.wifi4games.com]",
        " - the complete edition",
        " - goty edition",
        "_win_en_v136-full",
        "_win_en_full-rip",
    ] {
        let low = s.to_ascii_lowercase();
        if let Some(pos) = low.find(noise) {
            let end = pos + noise.len();
            s.replace_range(pos..end, "");
        }
    }
    // Strip trailing `.v313` / `-v1.2` version tokens
    let mut s = s.replace(['_', '.'], " ");
    if !s.contains(" - ") {
        s = s.replace('-', " ");
    }
    let mut words: Vec<&str> = s
        .split_whitespace()
        .filter(|w| {
            let wl = w.to_ascii_lowercase();
            !(wl.starts_with('v') && wl.len() >= 2 && wl[1..].bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    // Strip trailing version / site-ID numbers (e.g. `Outbound-3335`, `We Were Here Forever-339`, `Hollow Knight v1.5.78.11833`, `Doki Doki-220`)
    if words.len() >= 2 {
        while words.len() >= 2 {
            let last = words[words.len() - 1];
            let prev = words[words.len() - 2];
            let last_digits = last.bytes().all(|b| b.is_ascii_digit());
            if last_digits && (last.len() >= 3 || (words.len() >= 3 && prev.bytes().all(|b| b.is_ascii_digit()))) {
                words.pop();
            } else {
                break;
            }
        }
        // Also remove lone trailing `1` left over from `v1.5.78.11833` after stripping `5 78 11833`
        if words.len() >= 3 && words[words.len() - 1].bytes().all(|b| b.is_ascii_digit()) {
            let orig_l = folder.to_ascii_lowercase();
            if orig_l.contains(" v1.") || orig_l.contains(" v2.") || orig_l.contains("-v1.") || orig_l.contains(".v1.") {
                words.pop();
            }
        }
    }
    let trimmed = words
        .join(" ")
        .trim()
        .trim_matches(|c: char| c == '-' || c == ' ')
        .to_string();
    if trimmed.len() >= 2 && trimmed.len() <= 48 {
        trimmed
    } else {
        clean_title(exe.file_name().and_then(|n| n.to_str()).unwrap_or(folder))
    }
}

fn extract_vdf_pair(line: &str) -> Option<(String, String)> {
    let mut parts = Vec::with_capacity(2);
    let mut in_quote = false;
    let mut cur = String::new();
    for ch in line.chars() {
        if ch == '"' {
            if in_quote {
                parts.push(std::mem::take(&mut cur));
                if parts.len() == 2 {
                    break;
                }
            }
            in_quote = !in_quote;
        } else if in_quote {
            cur.push(ch);
        }
    }
    if parts.len() == 2 {
        let val = parts.remove(1);
        let key = parts.remove(0);
        Some((key, val))
    } else {
        None
    }
}

fn extract_vdf_value(line: &str, key: &str) -> Option<String> {
    let (k, v) = extract_vdf_pair(line)?;
    if k.eq_ignore_ascii_case(key) {
        Some(v)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SteamManifestInfo {
    appid: String,
    name: String,
    game_dir: PathBuf,
}

fn parse_installed_steam_manifest_checked(
    acf: &str,
    steamapps_dir: &Path,
) -> Result<SteamManifestInfo, (String, &'static str)> {
    let mut appid: Option<String> = None;
    let mut name: Option<String> = None;
    let mut installdir: Option<String> = None;
    let mut state_flags: Option<u32> = None;

    for line in acf.lines() {
        let t = line.trim();
        if appid.is_none() {
            appid = extract_vdf_value(t, "appid");
        }
        if name.is_none() {
            name = extract_vdf_value(t, "name");
        }
        if installdir.is_none() {
            installdir = extract_vdf_value(t, "installdir");
        }
        if state_flags.is_none() {
            if let Some(raw) = extract_vdf_value(t, "StateFlags") {
                state_flags = raw.trim().parse::<u32>().ok();
            }
        }
    }

    let id = appid.unwrap_or_default().trim().to_string();
    let title = name.unwrap_or_default().trim().to_string();
    let dir_name = installdir.unwrap_or_default().trim().to_string();
    let label = if !title.is_empty() { title.clone() } else { id.clone() };
    let Some(flags) = state_flags else {
        return Err((label, "missing_state_flags"));
    };

    if (flags & 4) == 0 || id.is_empty() || title.is_empty() || dir_name.is_empty() {
        return Err((label, "not_installed"));
    }

    if matches!(id.as_str(), "228980" | "431960" | "250820" | "993090" | "365670" | "1905180" | "629520")
        || is_blocked_non_game_title(&title)
    {
        return Err((label, "blocklisted:steam_tool"));
    }

    let game_dir = steamapps_dir.join("common").join(&dir_name);
    if !game_dir.is_dir() {
        return Err((label, "missing_dir"));
    }
    let has_content = fs::read_dir(&game_dir)
        .ok()
        .and_then(|mut rd| rd.next())
        .is_some();
    if !has_content {
        return Err((label, "missing_dir"));
    }

    Ok(SteamManifestInfo {
        appid: id,
        name: title,
        game_dir,
    })
}

#[cfg(test)]
fn parse_installed_steam_manifest(acf: &str, steamapps_dir: &Path) -> Option<SteamManifestInfo> {
    parse_installed_steam_manifest_checked(acf, steamapps_dir).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_manifest_parser_accepts_only_fully_installed_existing_games() {
        let base = std::env::temp_dir().join(format!(
            "prismdeck_steam_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let common = base.join("common");
        let installed_dir = common.join("Counter-Strike Global Offensive");
        fs::create_dir_all(&installed_dir).expect("create game dir");
        fs::write(installed_dir.join("cs2.exe"), b"MZ").expect("create dummy exe");

        // 1. Fully installed (StateFlags = 4) + existing non-empty dir -> accepted
        let ok_acf = r#""AppState"
{
    "appid" "730"
    "name" "Counter-Strike 2"
    "StateFlags" "4"
    "installdir" "Counter-Strike Global Offensive"
}"#;
        let parsed = parse_installed_steam_manifest(ok_acf, &base).expect("installed game");
        assert_eq!(parsed.appid, "730");
        assert_eq!(parsed.name, "Counter-Strike 2");
        assert_eq!(parsed.game_dir, installed_dir);

        // 1b. Installed game with combined StateFlags = 516 (512 + 4) + nested Binaries\Win64 exe
        let nested_dir = common.join("UnrealGame");
        let win64_dir = nested_dir.join("Engine").join("Binaries").join("Win64");
        fs::create_dir_all(&win64_dir).expect("create nested win64 dir");
        fs::write(win64_dir.join("UnrealGame-Win64-Shipping.exe"), b"MZ").expect("create shipping exe");
        let flags_516_acf = r#""AppState"
{
    "appid" "12345"
    "name" "Unreal Adventure"
    "StateFlags" "516"
    "installdir" "UnrealGame"
}"#;
        let parsed_516 = parse_installed_steam_manifest(flags_516_acf, &base)
            .expect("StateFlags=516 must pass (516 & 4 != 0)");
        assert_eq!(parsed_516.appid, "12345");
        let found_exe = find_primary_game_exe(&nested_dir).expect("should find nested Win64 exe");
        assert!(found_exe.to_string_lossy().contains("Win64-Shipping.exe"));

        // 1c. libraryfolders.vdf parser handles escaped \\ paths and legacy numeric entries
        let vdf = r#""libraryfolders"
{
    "0"
    {
        "path" "C:\\Program Files (x86)\\Steam"
    }
    "1"
    {
        "path" "D:\\SteamLibrary"
    }
    "2" "E:\\LegacySteam"
}"#;
        let libs = parse_library_folders_vdf(vdf);
        assert_eq!(libs.len(), 3);
        assert_eq!(libs[0], PathBuf::from(r"C:\Program Files (x86)\Steam"));
        assert_eq!(libs[1], PathBuf::from(r"D:\SteamLibrary"));
        assert_eq!(libs[2], PathBuf::from(r"E:\LegacySteam"));

        // 2. Uninstalled / updating (StateFlags = 2 or 1024) -> rejected
        let uninstalled_acf = ok_acf.replace("\"4\"", "\"2\"");
        assert!(parse_installed_steam_manifest(&uninstalled_acf, &base).is_none());
        let queued_acf = ok_acf.replace("\"4\"", "\"1024\"");
        assert!(parse_installed_steam_manifest(&queued_acf, &base).is_none());

        // 3. Missing installdir on disk -> rejected
        let missing_dir_acf = r#""AppState"
{
    "appid" "570"
    "name" "Dota 2"
    "StateFlags" "4"
    "installdir" "dota 2 beta"
}"#;
        assert!(parse_installed_steam_manifest(missing_dir_acf, &base).is_none());

        // 4. Empty installdir on disk -> rejected
        let empty_dir = common.join("EmptyGame");
        fs::create_dir_all(&empty_dir).expect("create empty dir");
        let empty_acf = r#""AppState"
{
    "appid" "999"
    "name" "Empty Game"
    "StateFlags" "4"
    "installdir" "EmptyGame"
}"#;
        assert!(parse_installed_steam_manifest(empty_acf, &base).is_none());

        // 5. Steamworks Common Redistributables (228980) -> rejected even if StateFlags = 4
        let redist_dir = common.join("Steamworks Shared");
        fs::create_dir_all(&redist_dir).expect("create redist dir");
        fs::write(redist_dir.join("dummy.txt"), b"x").expect("dummy");
        let redist_acf = r#""AppState"
{
    "appid" "228980"
    "name" "Steamworks Common Redistributables"
    "StateFlags" "4"
    "installdir" "Steamworks Shared"
}"#;
        assert!(parse_installed_steam_manifest(redist_acf, &base).is_none());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scanner_filters_launchers_tools_anticheat_and_incomplete_epic_manifests() {
        // Launchers & non-game apps blocked
        for blocked in [
            "Steam",
            "Epic Games Launcher",
            "Ubisoft Connect",
            "EA App",
            "Battle.net",
            "Riot Client",
            "GOG Galaxy",
            "Rockstar Games Launcher",
            "Wallpaper Engine",
            "Lossless Scaling",
            "Blender",
            "OBS Studio",
            "Soundpad",
            "Gaming Services",
            "Microsoft Store",
            "Feedback Hub",
            "Steamworks Common Redistributables",
            "Proton Experimental",
        ] {
            assert!(
                is_blocked_non_game_title(blocked),
                "{blocked} should be blocked by scanner"
            );
        }
        // Real games pass
        for game in ["Counter-Strike 2", "Elden Ring", "Cyberpunk 2077", "Rocket League"] {
            assert!(
                !is_blocked_non_game_title(game),
                "{game} should pass scanner title filter"
            );
        }
        // Helper / anti-cheat / uninstaller / launcher executables rejected
        for exe in [
            "C:\\Games\\unins000.exe",
            "C:\\Games\\CrashReporter.exe",
            "C:\\Games\\EasyAntiCheat_EOS.exe",
            "C:\\Games\\BEService.exe",
            "C:\\Games\\vc_redist.x64.exe",
            "C:\\Games\\vanguard.exe",
            "C:\\Steam\\upc.exe",
        ] {
            assert!(!is_candidate_exe(Path::new(exe)), "{exe} should be rejected");
        }
        assert!(is_candidate_exe(Path::new(r"C:\Games\EldenRing\eldenring.exe")));

        // Epic manifest filtering: incomplete install rejected, installed game accepted
        let base = std::env::temp_dir().join(format!(
            "prismdeck_epic_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let game_dir = base.join("RocketLeague");
        fs::create_dir_all(&game_dir).expect("create epic game dir");
        fs::write(game_dir.join("RocketLeague.exe"), b"MZ").expect("create dummy exe");
        let dir_json = game_dir.to_string_lossy().replace('\\', "\\\\");

        let incomplete_json = format!(
            r#"{{
                "DisplayName": "Rocket League",
                "CatalogNamespace": "9773aa1aa54f4f7b80e44bef04986cea",
                "CatalogItemId": "abc",
                "AppName": "Sugar",
                "InstallLocation": "{dir_json}",
                "LaunchExecutable": "RocketLeague.exe",
                "bIsIncompleteInstall": true
            }}"#
        );
        assert!(parse_installed_epic_manifest(&incomplete_json).is_none());

        let installed_json = incomplete_json.replace("true", "false");
        let parsed = parse_installed_epic_manifest(&installed_json).expect("installed epic game");
        assert_eq!(parsed.title, "Rocket League");
        assert_eq!(parsed.category, EntryCategory::Game);

        // Unreal Engine dev tool (UE_*) must be skipped
        let ue_json = format!(
            r#"{{
                "DisplayName": "Unreal Engine 5.4",
                "CatalogNamespace": "ue",
                "CatalogItemId": "ue54",
                "AppName": "UE_5.4",
                "InstallLocation": "{dir_json}",
                "bIsIncompleteInstall": false
            }}"#
        );
        assert!(
            parse_installed_epic_manifest(&ue_json).is_none(),
            "Unreal Engine (UE_*) dev tools must be excluded"
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn known_games_db_parses_and_matches_standalone_games_only() {
        let db = load_known_games_db();
        assert!(
            db.len() >= 80,
            "embedded known_games.json should contain a rich offline catalog (got {})",
            db.len()
        );

        let base = std::env::temp_dir().join(format!(
            "prismdeck_knowndb_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);

        // Standalone known game matches cleanly (nested dir supported)
        let gta_dir = base.join("Grand Theft Auto V");
        fs::create_dir_all(&gta_dir).expect("create gta dir");
        fs::write(gta_dir.join("GTA5.exe"), b"MZ").expect("create dummy gta exe");
        let matched = match_known_game_in_dir(&gta_dir, &db).expect("GTA5.exe must match");
        assert_eq!(matched.0, "Grand Theft Auto V");
        assert_eq!(matched.1, gta_dir.join("GTA5.exe"));

        // Recompiled standalone game matches cleanly
        let spidey_dir = base.join("EdgeOfTimeRecomp");
        fs::create_dir_all(&spidey_dir).expect("create spidey dir");
        fs::write(spidey_dir.join("EdgeOfTimeRecomp.exe"), b"MZ").expect("create dummy exe");
        let matched2 = match_known_game_in_dir(&spidey_dir, &db).expect("EdgeOfTimeRecomp must match");
        assert_eq!(matched2.0, "Spider-Man: Edge of Time");

        // Regular desktop app / unknown utility must NEVER match
        let app_dir = base.join("RandomUtility");
        fs::create_dir_all(&app_dir).expect("create app dir");
        fs::write(app_dir.join("MyUtilityApp.exe"), b"MZ").expect("create dummy utility");
        assert!(
            match_known_game_in_dir(&app_dir, &db).is_none(),
            "regular desktop apps must never match known_games.json"
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn riot_product_settings_yaml_parses_games_and_skips_riot_client() {
        let val_yaml = r#"
product_install_full_path: "D:/Riot Games/VALORANT/live"
product_install_root: "D:/Riot Games/VALORANT"
"#;
        let parsed = parse_riot_product_yaml(val_yaml).expect("VALORANT yaml should parse");
        assert_eq!(parsed, PathBuf::from(r"D:\Riot Games\VALORANT\live"));

        let client_yaml = r#"
product_install_full_path: "C:/Riot Games/Riot Client"
"#;
        assert!(
            parse_riot_product_yaml(client_yaml).is_none(),
            "Riot Client must be excluded"
        );
    }

    #[test]
    fn app_scanner_filters_uninstallers_and_runtimes_while_keeping_real_apps() {
        assert!(!is_blocked_app_shortcut("Discord", r"C:\Users\Ziad\AppData\Local\Discord\app-1.0\Discord.exe"));
        assert!(!is_blocked_app_shortcut("Visual Studio Code", r"C:\Users\Ziad\AppData\Local\Programs\Microsoft VS Code\Code.exe"));
        assert!(!is_blocked_app_shortcut("Spotify", r"C:\Users\Ziad\AppData\Roaming\Spotify\Spotify.exe"));
        assert!(!is_blocked_app_shortcut("OBS Studio", r"C:\Program Files\obs-studio\bin\64bit\obs64.exe"));

        assert!(is_blocked_app_shortcut("Uninstall Discord", r"C:\Users\Ziad\AppData\Local\Discord\Update.exe"));
        assert!(is_blocked_app_shortcut("MyApp", r"C:\Program Files\MyApp\unins000.exe"));
        assert!(is_blocked_app_shortcut("Registry Editor", r"C:\Windows\regedit.exe"));
        assert!(is_blocked_app_shortcut("PrismDeck", r"F:\BitLab\PrismDeck.exe"));
        assert!(is_blocked_app_shortcut("Documentation", r"C:\Program Files\App\readme.html"));
        // Squirrel shortcuts like Discord use Update.exe --processStart Discord.exe
        assert!(!is_blocked_app_shortcut_with_args(
            "Discord",
            r"C:\Users\Ziad\AppData\Local\Discord\Update.exe",
            "--processStart Discord.exe"
        ));
    }

    #[test]
    fn epic_eglv2_jsonl_and_uninstall_uri_parse_fortnite_and_skip_deleted_incomplete() {
        assert_eq!(
            parse_epic_launch_uri_from_uninstall(
                r#""C:\Users\Ziad\AppData\Local\Epic Games\Launcher\EpicGamesLauncher.exe" "com.epicgames.launcher://apps/fn:4fe75bbc5a674f4f9b356b5c90567da5:Fortnite?action=uninstall""#
            ).as_deref(),
            Some("com.epicgames.launcher://apps/fn:4fe75bbc5a674f4f9b356b5c90567da5:Fortnite?action=launch")
        );
        assert_eq!(
            strip_icon_index(r"F:\Fortnite\FortniteGame\Binaries\Win64\FortniteBootstrapper.exe,0"),
            PathBuf::from(r"F:\Fortnite\FortniteGame\Binaries\Win64\FortniteBootstrapper.exe")
        );

        let base = std::env::temp_dir().join(format!(
            "prismdeck_eglv2_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let fn_dir = base.join("Fortnite");
        let fn_bin = fn_dir.join("FortniteGame").join("Binaries").join("Win64");
        fs::create_dir_all(&fn_bin).expect("create fn bin");
        fs::write(fn_bin.join("FortniteBootstrapper.exe"), b"MZ").expect("boot");
        fs::write(fn_bin.join("FortniteClient-Win64-Shipping.exe"), b"MZ").expect("ship");
        let dir_json = fn_dir.to_string_lossy().replace('\\', "\\\\");

        let jsonl = format!(
            "{{\"version\":1,\"entries\":0}}\n\
             {{\"installationId\":\"ID_DEL\",\"complete\":true,\"dir\":\"{dir_json}\",\"platform\":\"Windows\",\"namespace\":\"fn\",\"itemId\":\"a\",\"artifactId\":\"Old\"}}\n\
             {{\"installationId\":\"ID_DEL\",\"deleted\":true}}\n\
             {{\"installationId\":\"ID_INC\",\"complete\":false,\"dir\":\"{dir_json}\",\"platform\":\"Windows\",\"namespace\":\"fn\",\"itemId\":\"b\",\"artifactId\":\"Incomplete\"}}\n\
             {{\"installationId\":\"ID_FN\",\"complete\":false,\"dir\":\"{dir_json}\",\"platform\":\"Windows\",\"namespace\":\"fn\",\"itemId\":\"4fe75bbc\",\"artifactId\":\"Fortnite\"}}\n\
             {{\"installationId\":\"ID_FN\",\"complete\":true,\"dir\":\"{dir_json}\",\"platform\":\"Windows\",\"namespace\":\"fn\",\"itemId\":\"4fe75bbc\",\"artifactId\":\"Fortnite\",\"launchExecutable\":\"FortniteGame/Binaries/Win64/FortniteBootstrapper.exe\"}}\n"
        );
        let parsed = parse_eglv2_installations_jsonl(&jsonl);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].title, "Fortnite");
        assert_eq!(
            parsed[0].target,
            "com.epicgames.launcher://apps/fn:4fe75bbc:Fortnite?action=launch"
        );
        assert_eq!(
            parsed[0].exe_name.as_deref(),
            Some("fortniteclient-win64-shipping.exe")
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn ea_launcher_category_detected_for_ealauncher_and_eadesktop() {
        assert_eq!(
            detect_category("EA", r"C:\Program Files\Electronic Arts\EA Desktop\EA Desktop\EALauncher.exe"),
            EntryCategory::Launcher
        );
        assert_eq!(
            detect_category("EA App", r"C:\Program Files\Electronic Arts\EA Desktop\EA Desktop\EADesktop.exe"),
            EntryCategory::Launcher
        );
    }

    #[test]
    #[ignore]
    fn live_scan_smoke_check() {
        let games = scan_installed_games(&[]);
        println!("=== LIVE GAMES ({}) ===", games.len());
        for g in &games {
            println!("  [{}] {} -> {} (exe={:?})", g.source, g.entry.title, g.entry.target, g.entry.exe_name);
        }
        let apps = scan_installed_apps(&[]);
        println!("=== LIVE APPS/LAUNCHERS ({}) ===", apps.len());
        for a in &apps {
            println!("  [{}] {:?} {} -> {}", a.source, a.entry.category, a.entry.title, a.entry.target);
        }
    }
}
