//! Strictly read-only Winstep Nexus dock importer.
//!
//! # Supported Formats & Safety Guarantee
//! - Scans `HKCU\Software\WinSTEP2000\NeXuS\Docks`, `NeXuS`, `WorkSHELF\Docks`, `WorkSHELF`,
//!   and `NextSTART` strictly with `KEY_READ` (zero registry writes).
//! - Properly handles `ERROR_MORE_DATA` on large Winstep values so enumeration never aborts early.
//! - Supports:
//!   1. Structured per-item subkeys (`Filename`/`Path`/`Command`/`Target`/`Exe` + `Label`/`Icon`/`Arguments`)
//!   2. Indexed flat sibling values (`Item1Label`, `Item1Path`, `Item1Filename`, `Item1Command`, `Item1Icon`, `Item1Args`)
//!   3. Delimited (`|`, `\t`, `;`) or bare path/URI string values (`REG_SZ`, `REG_EXPAND_SZ`, `REG_MULTI_SZ`)
//!   4. Read-only fallback extraction of verified existing `.exe`/`.lnk`/`.url`/store-URI targets from
//!      `REG_BINARY` blobs (filtering Winstep assets, icons, sounds, and OS system files).
//! - Writes a local diagnostic summary to `%LOCALAPPDATA%\PrismDeck\nexus_import.log`.

use crate::scanner::ScannedCandidate;
use crate::storage::{
    app_local_data_dir, clean_title, detect_category, generate_id, now_unix, EntryCategory,
    GameEntry,
};
use crate::win_utils::{
    hkcu_key_exists, list_hkcu_subkeys, read_hkcu_values_typed, resolve_dropped_path, RawRegValue,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::Path;

const NEXUS_REG_ROOTS: &[&str] = &[
    r"Software\WinSTEP2000\NeXuS\Docks",
    r"Software\WinSTEP2000\WorkSHELF\Docks",
    r"Software\WinSTEP2000\NeXuS",
    r"Software\WinSTEP2000\WorkSHELF",
    r"Software\WinSTEP2000\NextSTART",
];

const NEXUS_EXE_PATHS: &[&str] = &[
    r"C:\Program Files (x86)\Winstep\Nexus.exe",
    r"C:\Program Files\Winstep\Nexus.exe",
];

const MAX_VALUE_BYTES: usize = 262_144;
const MAX_TOTAL_BINARY_SCAN: usize = 4 * 1024 * 1024;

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

struct ImportLog {
    lines: Vec<String>,
}

impl ImportLog {
    fn new() -> Self {
        Self {
            lines: vec![format!("=== PrismDeck Nexus import ts={} ===", now_unix())],
        }
    }

    fn push(&mut self, msg: String) {
        if self.lines.len() < 400 {
            self.lines.push(msg);
        }
    }

    fn flush(self) {
        let dir = app_local_data_dir();
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("nexus_import.log");
        if let Ok(mut f) = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&path)
        {
            for line in &self.lines {
                let _ = writeln!(f, "{line}");
            }
        }
    }
}

/// Scans Winstep Nexus registry branches read-only and returns reviewable `ScannedCandidate`s
/// deduplicated against `existing` entries.
pub fn scan_nexus_items(existing: &[GameEntry]) -> NexusImportOutcome {
    if !is_nexus_installed() {
        return NexusImportOutcome::NotInstalled;
    }

    let mut log = ImportLog::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut seen_targets: HashSet<String> = existing
        .iter()
        .map(|e| e.target.trim().to_ascii_lowercase())
        .collect();
    let mut out: Vec<ScannedCandidate> = Vec::new();
    let mut binary_bytes_scanned = 0usize;
    let mut binary_fallback_entries: Vec<GameEntry> = Vec::new();

    for root in NEXUS_REG_ROOTS {
        if !hkcu_key_exists(root) {
            log.push(format!("root missing: HKCU\\{root}"));
            continue;
        }
        log.push(format!("scan root: HKCU\\{root}"));
        walk_nexus_reg_key(
            root,
            0,
            &mut seen_keys,
            &mut seen_targets,
            &mut binary_bytes_scanned,
            &mut binary_fallback_entries,
            &mut out,
            &mut log,
        );
    }

    // Only use heuristic binary path extraction if structured string formats found zero items.
    if out.is_empty() && !binary_fallback_entries.is_empty() {
        log.push(format!(
            "structured items=0; trying {} verified binary fallback candidate(s)",
            binary_fallback_entries.len()
        ));
        for mut entry in binary_fallback_entries {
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

    log.push(format!("final nexus candidates returned: {}", out.len()));
    log.flush();

    if out.is_empty() {
        NexusImportOutcome::UnreadableOrEmpty
    } else {
        NexusImportOutcome::Found(out)
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_nexus_reg_key(
    key_path: &str,
    depth: u32,
    seen_keys: &mut HashSet<String>,
    seen_targets: &mut HashSet<String>,
    binary_bytes_scanned: &mut usize,
    binary_fallback_entries: &mut Vec<GameEntry>,
    out: &mut Vec<ScannedCandidate>,
    log: &mut ImportLog,
) {
    if depth > 6 {
        return;
    }
    let key_norm = key_path.to_ascii_lowercase();
    if !seen_keys.insert(key_norm) {
        return;
    }

    let raw_values = read_hkcu_values_typed(key_path, MAX_VALUE_BYTES);
    if !raw_values.is_empty() {
        let mut string_values: Vec<(String, String)> = Vec::new();
        let mut sample_names: Vec<String> = Vec::new();
        for (name, val) in raw_values {
            match val {
                RawRegValue::Text(s) => {
                    if sample_names.len() < 12 {
                        sample_names.push(format!("{name}:sz({})", s.len()));
                    }
                    string_values.push((name, s));
                }
                RawRegValue::MultiText(list) => {
                    if sample_names.len() < 12 {
                        sample_names.push(format!("{name}:msz({})", list.len()));
                    }
                    for (i, s) in list.into_iter().enumerate() {
                        string_values.push((format!("{name}[{i}]"), s));
                    }
                }
                RawRegValue::Binary(bytes) => {
                    if sample_names.len() < 12 {
                        sample_names.push(format!("{name}:bin({})", bytes.len()));
                    }
                    if *binary_bytes_scanned < MAX_TOTAL_BINARY_SCAN && bytes.len() >= 16 {
                        *binary_bytes_scanned += bytes.len();
                        let recovered = extract_verified_paths_from_binary(&bytes);
                        binary_fallback_entries.extend(recovered);
                    }
                }
            }
        }
        log.push(format!(
            "  key [d={depth}] {key_path} vals=[{}]",
            sample_names.join(", ")
        ));

        let parsed = parse_nexus_key_values(&string_values);
        for mut entry in parsed {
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
        walk_nexus_reg_key(
            &child,
            depth + 1,
            seen_keys,
            seen_targets,
            binary_bytes_scanned,
            binary_fallback_entries,
            out,
            log,
        );
    }
}

/// Parses structured (`Filename`/`Path`/`Command`/`Target`), indexed flat sibling keys
/// (`Item1Label`/`Item1Path`/`Item1Filename`/`Item1Command`/`Item1Icon`/`Item1Args`),
/// delimited strings (`Label|C:\Path\App.exe|Icon|Args`), and bare target strings.
pub fn parse_nexus_key_values(values: &[(String, String)]) -> Vec<GameEntry> {
    let mut out = Vec::new();
    let mut seen_local: HashSet<String> = HashSet::new();
    let mut push_unique = |entry: GameEntry| {
        let k = entry.target.trim().to_ascii_lowercase();
        if !k.is_empty() && seen_local.insert(k) {
            out.push(entry);
        }
    };

    let map: HashMap<String, &str> = values
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v.as_str()))
        .collect();

    // Case 1: Structured per-item subkey
    let structured_target = map
        .get("filename")
        .or_else(|| map.get("command"))
        .or_else(|| map.get("path"))
        .or_else(|| map.get("target"))
        .or_else(|| map.get("exe"))
        .copied();
    if let Some(raw_target) = structured_target {
        let label = map
            .get("label")
            .or_else(|| map.get("name"))
            .or_else(|| map.get("title"))
            .or_else(|| map.get("caption"))
            .copied();
        let icon = map
            .get("icon")
            .or_else(|| map.get("iconpath"))
            .or_else(|| map.get("iconfile"))
            .copied();
        let args = map
            .get("arguments")
            .or_else(|| map.get("args"))
            .or_else(|| map.get("parameters"))
            .copied()
            .unwrap_or("");
        if let Some(entry) = build_nexus_entry(raw_target, label, icon, args) {
            push_unique(entry);
        }
    }

    // Case 2: Indexed flat sibling values (e.g. `Item1Label` + `Item1Path` / `Item1Filename` / `Item1Command`)
    #[derive(Default)]
    struct IndexedFields<'a> {
        target: Option<&'a str>,
        label: Option<&'a str>,
        icon: Option<&'a str>,
        args: &'a str,
    }
    let mut indexed: BTreeMap<String, IndexedFields<'_>> = BTreeMap::new();
    for (k, v) in values {
        let kl = k.to_ascii_lowercase();
        for suffix in [
            "filename",
            "command",
            "target",
            "path",
            "exe",
            "label",
            "name",
            "title",
            "caption",
            "iconpath",
            "iconfile",
            "icon",
            "arguments",
            "args",
            "parameters",
        ] {
            if let Some(prefix) = kl.strip_suffix(suffix) {
                if prefix.is_empty() {
                    continue;
                }
                let has_digit = prefix.bytes().any(|b| b.is_ascii_digit());
                if !has_digit {
                    continue;
                }
                let slot = indexed.entry(prefix.to_string()).or_default();
                match suffix {
                    "filename" | "command" | "target" | "path" | "exe" => {
                        if slot.target.is_none() && looks_like_importable_target(&expand_env_vars(v)) {
                            slot.target = Some(v.as_str());
                        }
                    }
                    "label" | "name" | "title" | "caption" => {
                        if slot.label.is_none() && !v.trim().is_empty() {
                            slot.label = Some(v.as_str());
                        }
                    }
                    "icon" | "iconpath" | "iconfile" => {
                        if slot.icon.is_none() && !v.trim().is_empty() {
                            slot.icon = Some(v.as_str());
                        }
                    }
                    "arguments" | "args" | "parameters" => {
                        if slot.args.is_empty() {
                            slot.args = v.as_str();
                        }
                    }
                    _ => {}
                }
                break;
            }
        }
    }
    for fields in indexed.into_values() {
        if let Some(t) = fields.target {
            if let Some(entry) = build_nexus_entry(t, fields.label, fields.icon, fields.args) {
                push_unique(entry);
            }
        }
    }

    // Case 3: Delimited item strings or bare target/URI strings on non-asset keys
    for (k, v) in values {
        let kl = k.to_ascii_lowercase();
        if is_noise_reg_value_name(&kl) {
            continue;
        }
        if let Some(entry) = parse_delimited_nexus_item(v) {
            push_unique(entry);
        }
    }

    out
}

fn is_noise_reg_value_name(kl: &str) -> bool {
    const NOISE_SUBSTRS: &[&str] = &[
        "theme",
        "skin",
        "sound",
        "wav",
        "audio",
        "font",
        "wallpaper",
        "backup",
        "icon",
        "image",
        "bitmap",
        "picture",
        "bg",
        "background",
        "workdir",
        "startin",
        "lastdir",
        "installdir",
        "uninstall",
        "version",
        "help",
        "log",
        "cache",
        "args",
        "arguments",
        "parameters",
    ];
    NOISE_SUBSTRS.iter().any(|n| kl.contains(n))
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
    } else if trimmed.contains(';') {
        trimmed.split(';').map(str::trim).collect()
    } else {
        vec![trimmed]
    };

    let target_idx = parts
        .iter()
        .position(|p| looks_like_importable_target(&expand_env_vars(p)))?;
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

/// Read-only fallback extractor for Winstep `REG_BINARY` blobs: extracts UTF-16LE and ASCII
/// path/URI runs and keeps ONLY verified existing executables/shortcuts or store URIs.
fn extract_verified_paths_from_binary(bytes: &[u8]) -> Vec<GameEntry> {
    let mut strings: Vec<String> = Vec::new();

    // 1. ASCII printable runs (>= 8 chars)
    let mut cur = Vec::new();
    for &b in bytes {
        if (0x20..=0x7e).contains(&b) {
            cur.push(b);
        } else {
            if cur.len() >= 8 {
                strings.push(String::from_utf8_lossy(&cur).into_owned());
            }
            cur.clear();
        }
    }
    if cur.len() >= 8 {
        strings.push(String::from_utf8_lossy(&cur).into_owned());
    }

    // 2. UTF-16LE printable runs (>= 8 chars) at both even and odd alignments
    for offset in 0..2usize {
        if bytes.len() <= offset + 1 {
            continue;
        }
        let mut cur_u16 = Vec::new();
        for chunk in bytes[offset..].as_chunks::<2>().0 {
            let code = u16::from_le_bytes([chunk[0], chunk[1]]);
            if (0x20..=0x7e).contains(&code) {
                cur_u16.push(code);
            } else {
                if cur_u16.len() >= 8 {
                    strings.push(String::from_utf16_lossy(&cur_u16));
                }
                cur_u16.clear();
            }
        }
        if cur_u16.len() >= 8 {
            strings.push(String::from_utf16_lossy(&cur_u16));
        }
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for s in strings {
        for candidate in extract_candidate_targets_from_text(&s) {
            let expanded = expand_env_vars(&candidate);
            let low = expanded.to_ascii_lowercase();
            let is_store = low.starts_with("steam://rungameid/")
                || low.starts_with("com.epicgames.launcher://apps/")
                || low.starts_with("uplay://launch/");
            if !is_store {
                let p = Path::new(&expanded);
                let is_app_ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| matches!(e.to_ascii_lowercase().as_str(), "exe" | "lnk" | "url"))
                    .unwrap_or(false);
                if !is_app_ext || !p.is_file() {
                    continue;
                }
            }
            if is_winstep_or_system_noise(&low) || !seen.insert(low) {
                continue;
            }
            if let Some(entry) = build_nexus_entry(&expanded, None, None, "") {
                out.push(entry);
            }
        }
    }
    out
}

fn extract_candidate_targets_from_text(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        let rest = &s[i..];
        let low = rest.to_ascii_lowercase();
        if low.starts_with("steam://rungameid/")
            || low.starts_with("com.epicgames.launcher://apps/")
            || low.starts_with("uplay://launch/")
        {
            let end = rest
                .find(|c: char| c == '"' || c == '|' || c == '\t' || c == ';' || c.is_whitespace())
                .unwrap_or(rest.len());
            out.push(rest[..end].to_string());
            i += end.max(1);
            continue;
        }
        if bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
        {
            let prev_ok = i == 0
                || !bytes[i - 1].is_ascii_alphanumeric();
            if prev_ok {
                let ext_end = [".exe", ".EXE", ".lnk", ".LNK", ".url", ".URL"]
                    .iter()
                    .filter_map(|ext| rest.find(ext).map(|pos| pos + ext.len()))
                    .min();
                if let Some(end) = ext_end {
                    let cand = rest[..end].trim().trim_matches('"').to_string();
                    if cand.len() >= 7 && !cand.contains('|') && !cand.contains('\t') {
                        out.push(cand);
                        i += end.max(1);
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out
}

fn is_winstep_or_system_noise(low: &str) -> bool {
    const SKIP: &[&str] = &[
        "\\winstep\\",
        "nexus.exe",
        "workshelf.exe",
        "nextstart.exe",
        "winstep",
        "c:\\windows\\",
        "unins",
        "uninstall",
        "setup.exe",
        "updater.exe",
        "crashreport",
        "vc_redist",
        "prismdeck.exe",
        ".nxtheme",
        ".ico",
        ".png",
        ".bmp",
        ".jpg",
        ".wav",
        ".mp3",
        ".dll",
        ".ttf",
    ];
    SKIP.iter().any(|s| low.contains(s))
}

fn expand_env_vars(raw: &str) -> String {
    let mut s = raw.trim().trim_matches('"').to_string();
    for var in [
        "ProgramFiles(x86)",
        "ProgramFiles",
        "ProgramW6432",
        "LOCALAPPDATA",
        "APPDATA",
        "USERPROFILE",
        "ProgramData",
        "SystemRoot",
        "WINDIR",
    ] {
        let needle = format!("%{var}%");
        if s.to_ascii_lowercase().contains(&needle.to_ascii_lowercase()) {
            if let Ok(val) = std::env::var(var) {
                let mut out = String::with_capacity(s.len() + val.len());
                let sl = s.to_ascii_lowercase();
                let nl = needle.to_ascii_lowercase();
                let mut pos = 0;
                while let Some(idx) = sl[pos..].find(&nl) {
                    out.push_str(&s[pos..pos + idx]);
                    out.push_str(&val);
                    pos += idx + needle.len();
                }
                out.push_str(&s[pos..]);
                s = out;
            }
        }
    }
    s
}

fn looks_like_importable_target(s: &str) -> bool {
    let t = s.trim().trim_matches('"');
    if t.is_empty() || t.starts_with("IC:") {
        return false;
    }
    let low = t.to_ascii_lowercase();
    if is_winstep_or_system_noise(&low) {
        return false;
    }
    if low.starts_with("http://")
        || low.starts_with("https://")
        || low.starts_with("steam://")
        || low.starts_with("uplay://")
        || low.starts_with("com.epicgames.launcher://")
    {
        return true;
    }
    // Windows drive-letter path (e.g. `C:\...`), rejecting image/sound/theme assets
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
    let expanded = expand_env_vars(raw_target);
    let target = expanded.trim().trim_matches('"');
    if !looks_like_importable_target(target) {
        return None;
    }
    let low = target.to_ascii_lowercase();
    let is_web_url = low.starts_with("http://") || low.starts_with("https://");
    let is_store_uri = low.starts_with("steam://")
        || low.starts_with("uplay://")
        || low.starts_with("com.epicgames.launcher://");

    let path = Path::new(target);

    // Resolve `.lnk` / `.url` shortcuts cleanly to their underlying target & icon!
    if !is_web_url && !is_store_uri {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if (ext == "lnk" || ext == "url") && path.is_file() {
            if let Some(mut resolved) = resolve_dropped_path(path) {
                if let Some(l) = label.map(str::trim).filter(|s| !s.is_empty()) {
                    resolved.title = l.to_string();
                }
                if let Some(ic) = icon
                    .map(expand_env_vars)
                    .filter(|s| !s.is_empty() && Path::new(s).exists())
                {
                    resolved.icon_path = Some(ic);
                }
                resolved.pinned = true;
                return Some(resolved);
            }
        }
    }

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
        .map(expand_env_vars)
        .filter(|s| !s.is_empty() && Path::new(s).exists())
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

    #[test]
    fn parses_indexed_flat_nexus_item_fields() {
        let vals = vec![
            ("Item1Label".into(), "Discord".into()),
            ("Item1Path".into(), r"C:\Apps\Discord.exe".into()),
            ("Item1Args".into(), "--start-minimized".into()),
            ("Item2Label".into(), "Steam".into()),
            ("Item2Filename".into(), r"C:\Program Files (x86)\Steam\steam.exe".into()),
            ("ThemePath".into(), r"C:\Program Files (x86)\Winstep\Themes\Dark.nxtheme".into()),
        ];
        let items = parse_nexus_key_values(&vals);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Discord");
        assert_eq!(items[0].args, "--start-minimized");
        assert_eq!(items[1].title, "Steam");
        assert_eq!(items[1].category, EntryCategory::Launcher);
    }

    #[test]
    fn parses_bare_target_value_without_arg_substring_false_positive() {
        let vals = vec![
            ("Target".into(), r"C:\Apps\MyTool.exe".into()),
            ("ItemTarget".into(), r"C:\Apps\OtherTool.exe".into()),
            ("LargeIcon".into(), r"C:\Icons\big.ico".into()),
        ];
        let items = parse_nexus_key_values(&vals);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].target, r"C:\Apps\MyTool.exe");
        assert_eq!(items[1].target, r"C:\Apps\OtherTool.exe");
    }

    #[test]
    fn extracts_verified_targets_from_binary_blobs_and_skips_noise() {
        let base = std::env::temp_dir().join(format!("prismdeck_nx_bin_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("create temp dir");
        let fake_exe = base.join("CoolGame.exe");
        fs::write(&fake_exe, b"MZ").expect("write dummy exe");
        let fake_ico = base.join("icon.ico");
        fs::write(&fake_ico, b"ICO").expect("write dummy ico");

        // Build a synthetic binary blob with UTF-16LE exe path, ASCII steam URI, and ignored .ico
        let mut blob = vec![0u8, 1, 2, 0xff];
        for ch in fake_exe.to_string_lossy().encode_utf16() {
            blob.extend_from_slice(&ch.to_le_bytes());
        }
        blob.extend_from_slice(&[0, 0, 0xff]);
        blob.extend_from_slice(b"steam://rungameid/730\0");
        blob.extend_from_slice(fake_ico.to_string_lossy().as_bytes());
        blob.push(0);

        let recovered = extract_verified_paths_from_binary(&blob);
        let targets: Vec<String> = recovered.into_iter().map(|e| e.target).collect();
        assert!(targets.iter().any(|t| t.eq_ignore_ascii_case(&fake_exe.to_string_lossy())));
        assert!(targets.iter().any(|t| t == "steam://rungameid/730"));
        assert!(!targets.iter().any(|t| t.to_ascii_lowercase().ends_with(".ico")));

        let _ = fs::remove_dir_all(&base);
    }
}
