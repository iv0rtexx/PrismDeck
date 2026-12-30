//! Strictly read-only Winstep Nexus dock importer.
//!
//! # Research & Format Notes (cited from Winstep documentation / forums at winstep.net)
//! - Winstep Nexus / Nexus Ultimate / WorkShelf store dock configurations in the Windows
//!   Registry under `HKCU\Software\WinSTEP2000\NeXuS` and `HKCU\Software\WinSTEP2000\WorkSHELF\Docks`
//!   (with install binaries typically in `C:\Program Files (x86)\Winstep\Nexus.exe` and
//!   backups in `C:\Users\Public\Documents\WinStep\Backup\*.wbk`).
//! - Dock items are stored as registry string values (`Filename`, `Label`, `Icon`, `Arguments`,
//!   or delimited item strings) and, in some builds/modules, proprietary undocumented binary blobs.
//! - **Safety guarantee:** PrismDeck opens Winstep keys strictly with `KEY_READ` and NEVER
//!   writes to or modifies any Winstep registry key or file. If Nexus is not installed or its
//!   dock entries use an unreadable binary format, PrismDeck reports that plainly without
//!   corrupting anything.

use crate::scanner::ScannedCandidate;
use crate::storage::{clean_title, detect_category, generate_id, EntryCategory, GameEntry};
use crate::win_utils::{hkcu_key_exists, list_hkcu_subkeys, read_hkcu_string_values};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const NEXUS_REG_ROOTS: &[&str] = &[
    r"Software\WinSTEP2000\NeXuS\Docks",
    r"Software\WinSTEP2000\WorkSHELF\Docks",
    r"Software\WinSTEP2000\NeXuS",
];

const NEXUS_EXE_PATHS: &[&str] = &[
    r"C:\Program Files (x86)\Winstep\Nexus.exe",
    r"C:\Program Files\Winstep\Nexus.exe",
];

#[derive(Debug)]
pub enum NexusImportOutcome {
    NotInstalled,
    UnreadableOrEmpty,
    Found(Vec<ScannedCandidate>),
}

pub fn is_nexus_installed() -> bool {
    NEXUS_REG_ROOTS.iter().any(|k| hkcu_key_exists(k))
        || NEXUS_EXE_PATHS.iter().any(|p| Path::new(p).exists())
}

/// Scans Winstep Nexus registry branches read-only and returns reviewable `ScannedCandidate`s
/// deduplicated against `existing` entries.
pub fn scan_nexus_items(existing: &[GameEntry]) -> NexusImportOutcome {
    if !is_nexus_installed() {
        return NexusImportOutcome::NotInstalled;
    }

    let mut seen_targets: HashSet<String> = existing
        .iter()
        .map(|e| e.target.trim().to_ascii_lowercase())
        .collect();
    let mut out: Vec<ScannedCandidate> = Vec::new();

    for root in NEXUS_REG_ROOTS {
        if !hkcu_key_exists(root) {
            continue;
        }
        walk_nexus_reg_key(root, 0, &mut seen_targets, &mut out);
    }

    if out.is_empty() {
        NexusImportOutcome::UnreadableOrEmpty
    } else {
        NexusImportOutcome::Found(out)
    }
}

fn walk_nexus_reg_key(
    key_path: &str,
    depth: u32,
    seen_targets: &mut HashSet<String>,
    out: &mut Vec<ScannedCandidate>,
) {
    if depth > 4 {
        return;
    }
    let values = read_hkcu_string_values(key_path);
    if !values.is_empty() {
        for mut entry in parse_nexus_key_values(&values) {
            let t_key = entry.target.trim().to_ascii_lowercase();
            if t_key.is_empty() || seen_targets.contains(&t_key) {
                continue;
            }
            seen_targets.insert(t_key);
            crate::auto_categorize::categorize_new_entry(&mut entry);
            out.push(ScannedCandidate {
                entry,
                source: "Nexus",
                selected: true,
            });
        }
    }
    for sub in list_hkcu_subkeys(key_path) {
        let child = format!(r"{key_path}\{sub}");
        walk_nexus_reg_key(&child, depth + 1, seen_targets, out);
    }
}

/// Parses structured (`Filename` / `Label` / `Icon` / `Arguments`) or delimited item values
/// read from a Winstep Nexus registry subkey. Skips Winstep internal modules (`IC:...`, etc.)
/// and unreadable/invalid entries.
pub fn parse_nexus_key_values(values: &[(String, String)]) -> Vec<GameEntry> {
    let mut out = Vec::new();
    let map: HashMap<String, &str> = values
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v.as_str()))
        .collect();

    // Case 1: Structured per-item subkey (Filename + optional Label, Icon, Arguments, WorkDir)
    let structured_target = map
        .get("filename")
        .or_else(|| map.get("command"))
        .or_else(|| map.get("path"))
        .copied();
    if let Some(raw_target) = structured_target {
        let label = map
            .get("label")
            .or_else(|| map.get("name"))
            .or_else(|| map.get("title"))
            .copied();
        let icon = map
            .get("icon")
            .or_else(|| map.get("iconpath"))
            .or_else(|| map.get("iconfile"))
            .copied();
        let args = map
            .get("arguments")
            .or_else(|| map.get("args"))
            .copied()
            .unwrap_or("");
        if let Some(entry) = build_nexus_entry(raw_target, label, icon, args) {
            out.push(entry);
        }
    }

    // Case 2: Indexed/delimited item values (e.g. `Item0`, `Item1` -> `Label|C:\Path\App.exe|Icon|Args`)
    for (k, v) in values {
        let kl = k.to_ascii_lowercase();
        if !kl.starts_with("item") {
            continue;
        }
        if let Some(entry) = parse_delimited_nexus_item(v) {
            out.push(entry);
        }
    }

    out
}

fn parse_delimited_nexus_item(raw: &str) -> Option<GameEntry> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with("IC:") || trimmed.starts_with("SEP") {
        return None;
    }
    let parts: Vec<&str> = if trimmed.contains('|') {
        trimmed.split('|').map(str::trim).collect()
    } else if trimmed.contains('\t') {
        trimmed.split('\t').map(str::trim).collect()
    } else {
        vec![trimmed]
    };

    let target_idx = parts.iter().position(|p| looks_like_importable_target(p))?;
    let target = parts[target_idx];
    let label = if target_idx > 0 && !parts[0].is_empty() {
        Some(parts[0])
    } else {
        None
    };
    let icon = parts
        .iter()
        .enumerate()
        .find(|(i, p)| {
            *i != target_idx && {
                let pl = p.to_ascii_lowercase();
                pl.ends_with(".ico") || pl.ends_with(".png") || pl.ends_with(".bmp")
            }
        })
        .map(|(_, p)| *p);

    build_nexus_entry(target, label, icon, "")
}

fn looks_like_importable_target(s: &str) -> bool {
    let t = s.trim().trim_matches('"');
    if t.is_empty() || t.starts_with("IC:") {
        return false;
    }
    let low = t.to_ascii_lowercase();
    if low.starts_with("http://")
        || low.starts_with("https://")
        || low.starts_with("steam://")
        || low.starts_with("uplay://")
        || low.starts_with("com.epicgames.launcher://")
    {
        return true;
    }
    // Windows drive-letter path (e.g. `C:\...`)
    let bytes = t.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

fn build_nexus_entry(
    raw_target: &str,
    label: Option<&str>,
    icon: Option<&str>,
    args: &str,
) -> Option<GameEntry> {
    let target = raw_target.trim().trim_matches('"');
    if !looks_like_importable_target(target) {
        return None;
    }
    let low = target.to_ascii_lowercase();
    let is_web_url = low.starts_with("http://") || low.starts_with("https://");
    let is_store_uri = low.starts_with("steam://")
        || low.starts_with("uplay://")
        || low.starts_with("com.epicgames.launcher://");

    let path = Path::new(target);
    let is_dir = !is_web_url && !is_store_uri && path.is_dir();
    let is_exe = !is_web_url
        && !is_store_uri
        && path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.eq_ignore_ascii_case("exe"))
            .unwrap_or(false);

    let default_title = if is_web_url {
        target
            .split("://")
            .nth(1)
            .unwrap_or(target)
            .split('/')
            .next()
            .unwrap_or("Web Link")
            .trim_start_matches("www.")
            .to_string()
    } else {
        path.file_name()
            .and_then(|n| n.to_str())
            .map(clean_title)
            .unwrap_or_else(|| target.to_string())
    };
    let title = label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(default_title);

    let category = if is_web_url {
        EntryCategory::Url
    } else if is_store_uri {
        EntryCategory::Game
    } else if is_dir {
        EntryCategory::Folder
    } else if is_exe {
        let detected = detect_category(&title, target);
        if detected == EntryCategory::Launcher {
            EntryCategory::Launcher
        } else if low.contains("\\games\\")
            || low.contains("\\steamapps\\")
            || low.contains("\\epic games\\")
            || low.contains("\\riot games\\")
            || low.contains("\\ubisoft\\")
        {
            EntryCategory::Game
        } else {
            EntryCategory::App
        }
    } else {
        EntryCategory::File
    };

    let icon_path = icon
        .map(|s| s.trim().trim_matches('"'))
        .filter(|s| !s.is_empty() && Path::new(s).exists())
        .map(str::to_string)
        .or_else(|| {
            if !is_web_url && !is_store_uri {
                Some(target.to_string())
            } else {
                None
            }
        });

    let working_dir = if !is_web_url && !is_store_uri {
        if is_dir {
            Some(target.to_string())
        } else {
            path.parent().map(|p| p.to_string_lossy().to_string())
        }
    } else {
        None
    };

    let exe_name = if is_exe {
        path.file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
    } else {
        None
    };

    Some(GameEntry {
        id: generate_id(&format!("nexus:{target}")),
        title,
        target: target.to_string(),
        args: args.trim().to_string(),
        working_dir,
        icon_path,
        icon_index: 0,
        category,
        accent_rgb: [56, 189, 248],
        is_uri: is_web_url || is_store_uri,
        exe_name,
        tracked_process: None,
        tag: None,
        tags: Vec::new(),
        manual_tags: false,
        pinned: true,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_structured_nexus_registry_values_without_modifying_source() {
        let vals = vec![
            ("Label".into(), "Visual Studio Code".into()),
            ("Filename".into(), r"C:\Apps\Code.exe".into()),
            ("Arguments".into(), "--new-window".into()),
        ];
        let items = parse_nexus_key_values(&vals);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Visual Studio Code");
        assert_eq!(items[0].target, r"C:\Apps\Code.exe");
        assert_eq!(items[0].args, "--new-window");
        assert_eq!(items[0].category, EntryCategory::App);
        assert!(items[0].pinned);
    }

    #[test]
    fn parses_delimited_items_and_skips_winstep_internal_modules() {
        let vals = vec![
            ("Item0".into(), "IC:Clock|Clock".into()),
            ("Item1".into(), "SEP".into()),
            ("Item2".into(), "Rustyard|https://rustyard.store/apps/prismdeck/".into()),
            ("Item3".into(), r"CS2|steam://rungameid/730".into()),
        ];
        let items = parse_nexus_key_values(&vals);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Rustyard");
        assert_eq!(items[0].category, EntryCategory::Url);
        assert!(items[0].is_uri);
        assert_eq!(items[1].title, "CS2");
        assert_eq!(items[1].category, EntryCategory::Game);
        assert!(items[1].is_uri);
    }
}
