use crate::storage::{clean_title, detect_category, generate_id, EntryCategory, GameEntry};
use crate::win_utils::{list_hklm_subkeys, read_hklm_string, resolve_dropped_path};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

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
pub fn scan_installed_games(existing: &[GameEntry]) -> Vec<ScannedCandidate> {
    let mut found: Vec<(&'static str, GameEntry)> = Vec::new();
    let mut seen_targets: HashSet<String> = existing
        .iter()
        .map(|e| e.target.to_ascii_lowercase())
        .collect();
    let mut seen_titles: HashSet<String> = existing
        .iter()
        .map(|e| normalize_title(&e.title))
        .collect();

    scan_steam(&mut found);
    scan_epic(&mut found);
    scan_gog(&mut found);
    scan_ubisoft(&mut found);
    scan_ea_games(&mut found);
    scan_xbox_games(&mut found);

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
            selected: false,
        });
    }
    out.sort_by(|a, b| {
        a.entry
            .title
            .to_ascii_lowercase()
            .cmp(&b.entry.title.to_ascii_lowercase())
    });
    out
}

/// Fast, zero-overhead manifest-only scanner (Steam `.acf`, Epic `.item`, GOG, Ubisoft,
/// EA, Xbox). Filters out existing entries, user-dismissed `ignored_paths`, launchers,
/// and non-game tools. Pre-tags candidates offline.
pub fn scan_fast_manifests(existing: &[GameEntry], ignored_paths: &[String]) -> Vec<ScannedCandidate> {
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

    scan_steam(&mut found);
    scan_epic(&mut found);
    scan_gog(&mut found);
    scan_ubisoft(&mut found);
    scan_ea_games(&mut found);
    scan_xbox_games(&mut found);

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

fn scan_steam(out: &mut Vec<(&'static str, GameEntry)>) {
    let steam_roots = [
        PathBuf::from(r"C:\Program Files (x86)\Steam"),
        PathBuf::from(r"C:\Program Files\Steam"),
    ];
    let Some(root) = steam_roots.into_iter().find(|p| p.join("steamapps").is_dir()) else {
        return;
    };

    // Keep steam_exe only as last-resort icon fallback; do NOT import Steam launcher as a game.
    let steam_exe = root.join("steam.exe");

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
            let Some(manifest) = parse_installed_steam_manifest(&acf, &steamapps) else {
                continue;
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
                            save_dir: None,
                            auto_close_launcher: None,
                            total_play_secs: 0,
                            last_played_unix: None,
                            launch_count: 0,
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
                save_dir: None,
                auto_close_launcher: None,
                total_play_secs: 0,
                last_played_unix: None,
                launch_count: 0,
            }));
        }
    }
}

fn scan_epic(out: &mut Vec<(&'static str, GameEntry)>) {
    let manifests_dir = PathBuf::from(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests");
    let Ok(entries) = fs::read_dir(&manifests_dir) else {
        return;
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

/// Parses an Epic Games `.item` manifest and strictly verifies:
/// - `bIsIncompleteInstall` is not `true`
/// - `InstallLocation` exists on disk and is non-empty
/// - `DisplayName` is not a blocked non-game tool/launcher/redistributable.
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
    let catalog_ns = val.get("CatalogNamespace").and_then(|v| v.as_str())?;
    let catalog_id = val.get("CatalogItemId").and_then(|v| v.as_str())?;
    let app_name = val.get("AppName").and_then(|v| v.as_str())?;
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
        save_dir: None,
        auto_close_launcher: None,
        total_play_secs: 0,
        last_played_unix: None,
        launch_count: 0,
    })
}

fn scan_gog(out: &mut Vec<(&'static str, GameEntry)>) {
    let base = r"SOFTWARE\WOW6432Node\GOG.com\Games";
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

fn scan_ubisoft(out: &mut Vec<(&'static str, GameEntry)>) {
    let base = r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs";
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

fn scan_ea_games(out: &mut Vec<(&'static str, GameEntry)>) {
    for base in [r"SOFTWARE\WOW6432Node\EA Games", r"SOFTWARE\EA Games"] {
        for sub in list_hklm_subkeys(base) {
            let key = format!(r"{base}\{sub}");
            let Some(install_dir) = read_hklm_string(&key, "Install Dir") else {
                continue;
            };
            let dir = Path::new(&install_dir);
            if !dir.is_dir() {
                continue;
            }
            if let Some(mut entry) = detect_standalone_game_dir(dir) {
                entry.category = EntryCategory::Game;
                entry.working_dir = Some(dir.to_string_lossy().to_string());
                out.push(("EA", entry));
            }
        }
    }
}

/// Scans `X:\XboxGames` for PC Game Pass / Microsoft Store games using `MicrosoftGame.Config`.
fn scan_xbox_games(out: &mut Vec<(&'static str, GameEntry)>) {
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
                if name == "binaries" {
                    let win64 = p.join("Win64");
                    if win64.is_dir() {
                        collect_exes(&win64, &mut candidates);
                    }
                }
            } else if is_candidate_exe(&p) {
                candidates.push(p);
            }
        }
    }

    if candidates.is_empty() {
        return None;
    }

    // Require strong game signals if checking a generic folder:
    // - Unreal Binaries/Win64 executable
    // - Unity *_Data folder
    // - OR an exe >= 8 MB (or inside a known game path)
    let best = candidates
        .into_iter()
        .max_by_key(|p| {
            let sz = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            let path_l = p.to_string_lossy().to_ascii_lowercase();
            let shipping_bonus = if path_l.contains("win64-shipping") {
                200_000_000
            } else {
                0
            };
            sz.saturating_add(shipping_bonus)
        })?;

    let size = fs::metadata(&best).map(|m| m.len()).unwrap_or(0);
    let path_l = best.to_string_lossy().to_ascii_lowercase();
    let strong_signal = has_unity_data
        || path_l.contains("\\binaries\\win64\\")
        || path_l.contains("\\games\\")
        || path_l.contains("\\steamapps\\")
        || path_l.contains("\\epic games\\")
        || path_l.contains("\\riot games\\")
        || path_l.contains("\\gog")
        || path_l.contains("\\xboxgames\\")
        || path_l.contains("fitgirl")
        || path_l.contains("steamrip")
        || path_l.contains("ankergames")
        || size >= 12 * 1024 * 1024;

    if strong_signal {
        Some(best)
    } else {
        None
    }
}

fn collect_exes(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_file() && is_candidate_exe(&p) {
                out.push(p);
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
    for noise in [
        "[FitGirl Repack]",
        "SteamRIP.com",
        "-SteamRIP.com",
        "-AnkerGames",
        "AnkerGames",
        "(Win-noUAC)",
    ] {
        s = s.replace(noise, "");
    }
    let s = s.replace(['_', '.'], " ");
    let trimmed = s.trim().trim_matches(|c: char| c == '-' || c == ' ');
    if trimmed.len() >= 2 && trimmed.len() <= 38 {
        trimmed.to_string()
    } else {
        clean_title(exe.file_name().and_then(|n| n.to_str()).unwrap_or(folder))
    }
}

fn extract_vdf_value(line: &str, key: &str) -> Option<String> {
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
    if parts.len() == 2 && parts[0].eq_ignore_ascii_case(key) {
        Some(parts.remove(1))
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

/// Parses a Steam `appmanifest_<id>.acf` and strictly verifies:
/// 1. `StateFlags` has `StateFullyInstalled` bit (`4`) set (`(flags & 4) != 0`).
/// 2. `<steamapps>/common/<installdir>` actually exists on disk and is non-empty.
/// 3. Not a Steam runtime/tool/redistributable (`228980`, `431960`, Proton, Runtime, SDK, etc.).
fn parse_installed_steam_manifest(acf: &str, steamapps_dir: &Path) -> Option<SteamManifestInfo> {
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

    let id = appid?.trim().to_string();
    let title = name?.trim().to_string();
    let dir_name = installdir?.trim().to_string();
    let flags = state_flags?;

    // Steam StateFullyInstalled bit == 4; reject uninstalled, queued, or partial manifests.
    if (flags & 4) == 0 || id.is_empty() || title.is_empty() || dir_name.is_empty() {
        return None;
    }

    if matches!(id.as_str(), "228980" | "431960" | "250820" | "993090" | "365670" | "1905180" | "629520")
        || is_blocked_non_game_title(&title)
    {
        return None;
    }

    let game_dir = steamapps_dir.join("common").join(&dir_name);
    if !game_dir.is_dir() {
        return None;
    }
    let has_content = fs::read_dir(&game_dir)
        .ok()
        .and_then(|mut rd| rd.next())
        .is_some();
    if !has_content {
        return None;
    }

    Some(SteamManifestInfo {
        appid: id,
        name: title,
        game_dir,
    })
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

        let _ = fs::remove_dir_all(&base);
    }
}
