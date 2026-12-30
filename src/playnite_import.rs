//! Strictly read-only Playnite library importer (zero external dependencies).
//!
//! # Supported Playnite Formats
//! - **Playnite 9 / 10 / 11 (`library\games.db`):** Reads Playnite's LiteDB BSON game documents
//!   strictly read-only without spawning Playnite or modifying the database. Supports Steam,
//!   Epic Games, Ubisoft Connect plugin UUIDs, `GameActions` (`Path`, `Arguments`, `WorkingDir`,
//!   with `{InstallDir}` expansion), `Icon` resolution inside `library\files\`, `Playtime`,
//!   `IsInstalled`, and `Hidden` filtering.
//! - **Playnite 8 / JSON (`library\games\*.json`):** Parses per-game JSON descriptors via
//!   `serde_json`.
//! - **Custom library paths:** Reads `%APPDATA%\Playnite\config.json` (`DatabasePath`) in
//!   addition to `%APPDATA%\Playnite\library` and `%LOCALAPPDATA%\Playnite\library`.
//!
//! # Safety Guarantee
//! PrismDeck opens Playnite files strictly read-only and NEVER writes to or locks Playnite's
//! database. All imported games pass through the standard Review Picker before saving.

use crate::scanner::ScannedCandidate;
use crate::storage::{clean_title, generate_id, EntryCategory, GameEntry};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Known Playnite store library plugin GUIDs (standard hyphenated lowercase).
const PLUGIN_STEAM: &str = "cb91dfc9-b977-43bf-8e70-55f46e410fab";
const PLUGIN_EPIC: &str = "00000002-dbd1-46c6-b5d0-b1ba559d10e4";
const PLUGIN_UBISOFT: &str = "c2f038e5-8b92-4877-91f1-da9094155fc5";

/// Cap reading `games.db` at 64 MB to guard against pathological/corrupt files.
const MAX_PLAYNITE_DB_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug)]
pub enum PlayniteImportOutcome {
    NotInstalled,
    UnreadableOrEmpty,
    Found(Vec<ScannedCandidate>),
}

#[derive(Debug, Default, Clone)]
pub struct PlayniteAction {
    pub is_play_action: bool,
    pub action_type: i32, // 0 = File, 1 = URL, 2 = Emulator
    pub path: String,
    pub arguments: String,
    pub working_dir: String,
}

#[derive(Debug, Default, Clone)]
pub struct PlayniteGameRecord {
    pub name: String,
    pub game_id: String,
    pub plugin_id: String,
    pub install_dir: String,
    pub is_installed: bool,
    pub hidden: bool,
    pub icon: String,
    pub playtime_secs: u64,
    pub actions: Vec<PlayniteAction>,
}

/// Locates existing Playnite `library` directories read-only from `%APPDATA%\Playnite`,
/// `%LOCALAPPDATA%\Playnite`, and `config.json` (`DatabasePath`).
pub fn discover_playnite_library_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if p.is_dir() && !dirs.iter().any(|d| d.eq_ignore_ascii_case_path(&p)) {
            dirs.push(p);
        }
    };

    for env_key in ["APPDATA", "LOCALAPPDATA"] {
        let Ok(base) = std::env::var(env_key) else {
            continue;
        };
        let root = PathBuf::from(&base).join("Playnite");
        // Check custom DatabasePath inside config.json first
        let cfg_path = root.join("config.json");
        let custom_db = fs::read_to_string(&cfg_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|val| {
                val.get("DatabasePath")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
            })
            .filter(|s| !s.is_empty());
        if let Some(trimmed) = custom_db {
            let p = PathBuf::from(&trimmed);
            if p.is_absolute() {
                push_unique(p);
            } else {
                push_unique(root.join(p));
            }
        }
        push_unique(root.join("library"));
    }

    dirs
}

trait PathEqIgnoreCase {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool;
}

impl PathEqIgnoreCase for Path {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool {
        self.to_string_lossy()
            .eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

/// Scans detected Playnite libraries read-only and returns reviewable `ScannedCandidate`s
/// deduplicated against `existing`.
pub fn scan_playnite_items(existing: &[GameEntry]) -> PlayniteImportOutcome {
    let lib_dirs = discover_playnite_library_dirs();
    if lib_dirs.is_empty() {
        return PlayniteImportOutcome::NotInstalled;
    }

    let mut seen_targets: HashSet<String> = existing
        .iter()
        .map(|e| e.target.trim().to_ascii_lowercase())
        .collect();
    let mut seen_titles: HashSet<String> = existing
        .iter()
        .map(|e| e.title.trim().to_ascii_lowercase())
        .collect();
    let mut out: Vec<ScannedCandidate> = Vec::new();

    for lib_dir in &lib_dirs {
        let records = read_playnite_library_dir(lib_dir);
        let files_dir = lib_dir.join("files");
        for rec in records {
            let Some(mut entry) = build_playnite_entry(&rec, &files_dir) else {
                continue;
            };
            let t_key = entry.target.trim().to_ascii_lowercase();
            let title_key = entry.title.trim().to_ascii_lowercase();
            if t_key.is_empty()
                || seen_targets.contains(&t_key)
                || seen_titles.contains(&title_key)
            {
                continue;
            }
            seen_targets.insert(t_key);
            seen_titles.insert(title_key);
            crate::auto_categorize::categorize_new_entry(&mut entry);
            out.push(ScannedCandidate {
                entry,
                source: "Playnite",
                selected: true,
            });
        }
    }

    if out.is_empty() {
        PlayniteImportOutcome::UnreadableOrEmpty
    } else {
        PlayniteImportOutcome::Found(out)
    }
}

/// Reads game records from a Playnite `library` directory (`games.db` and/or `games/*.json`).
pub fn read_playnite_library_dir(lib_dir: &Path) -> Vec<PlayniteGameRecord> {
    let mut records = Vec::new();

    // 1. Playnite 9 / 10 / 11 LiteDB BSON (`library/games.db`)
    let db_path = lib_dir.join("games.db");
    let db_bytes = fs::metadata(&db_path)
        .ok()
        .filter(|meta| meta.is_file() && meta.len() > 0 && meta.len() <= MAX_PLAYNITE_DB_BYTES)
        .and_then(|_| fs::read(&db_path).ok());
    if let Some(bytes) = db_bytes {
        records.extend(extract_playnite_records_from_bson_blob(&bytes));
    }

    // 2. Playnite 8 / JSON files (`library/games/*.json`)
    let games_dir = lib_dir.join("games");
    if let Ok(entries) = fs::read_dir(&games_dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if !p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            if let Some(rec) = fs::read_to_string(&p)
                .ok()
                .and_then(|raw| parse_playnite_game_json(&raw))
            {
                records.push(rec);
            }
        }
    }

    records
}

/// Parses a single Playnite 8 JSON game descriptor into a `PlayniteGameRecord`.
pub fn parse_playnite_game_json(raw: &str) -> Option<PlayniteGameRecord> {
    let clean = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let val: serde_json::Value = serde_json::from_str(clean).ok()?;
    let obj = val.as_object()?;
    let name = obj.get("Name")?.as_str()?.trim().to_string();
    if name.is_empty() {
        return None;
    }

    let is_installed = obj
        .get("IsInstalled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let hidden = obj.get("Hidden").and_then(|v| v.as_bool()).unwrap_or(false);
    let game_id = obj
        .get("GameId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let plugin_id = obj
        .get("PluginId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let install_dir = obj
        .get("InstallDirectory")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let icon = obj
        .get("Icon")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let playtime_secs = obj
        .get("Playtime")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    let mut actions = Vec::new();
    if let Some(arr) = obj.get("GameActions").and_then(|v| v.as_array()) {
        for item in arr {
            let Some(aobj) = item.as_object() else {
                continue;
            };
            let is_play = aobj
                .get("IsPlayAction")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let atype = aobj
                .get("Type")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32;
            let path = aobj
                .get("Path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let arguments = aobj
                .get("Arguments")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let working_dir = aobj
                .get("WorkingDir")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if !path.is_empty() {
                actions.push(PlayniteAction {
                    is_play_action: is_play,
                    action_type: atype,
                    path,
                    arguments,
                    working_dir,
                });
            }
        }
    }

    Some(PlayniteGameRecord {
        name,
        game_id,
        plugin_id,
        install_dir,
        is_installed,
        hidden,
        icon,
        playtime_secs,
        actions,
    })
}

/// Scans raw LiteDB (`games.db`) bytes for valid BSON Playnite game documents.
/// Every candidate document must satisfy strict BSON framing (`doc_len`, valid element types,
/// valid UTF-8 keys, and exact `0x00` terminator at `start + doc_len - 1`).
pub fn extract_playnite_records_from_bson_blob(data: &[u8]) -> Vec<PlayniteGameRecord> {
    let mut out = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut pos = 0usize;

    while pos + 16 < data.len() {
        let len = i32::from_le_bytes([
            data[pos],
            data[pos + 1],
            data[pos + 2],
            data[pos + 3],
        ]);
        if (24..=262_144).contains(&len) {
            let ulen = len as usize;
            if pos + ulen <= data.len() && data[pos + ulen - 1] == 0x00 {
                let slice = &data[pos..pos + ulen];
                let parsed = if slice.windows(6).any(|w| w == b"\x02Name\0") {
                    parse_bson_document(slice, 0).and_then(|doc| bson_doc_to_playnite_record(&doc))
                } else {
                    None
                };
                if let Some(rec) = parsed {
                    let dedup = format!(
                        "{}|{}|{}",
                        rec.name.to_ascii_lowercase(),
                        rec.plugin_id,
                        rec.game_id.to_ascii_lowercase()
                    );
                    if seen_keys.insert(dedup) {
                        out.push(rec);
                    }
                    pos += ulen;
                    continue;
                }
            }
        }
        pos += 1;
    }

    out
}

#[derive(Debug, Clone)]
enum BsonVal {
    Str(String),
    Bool(bool),
    Int32(i32),
    Int64(i64),
    Uuid(String),
    Doc(HashMap<String, BsonVal>),
    Arr(Vec<BsonVal>),
    Other,
}

fn format_dotnet_guid(bytes: &[u8]) -> Option<String> {
    if bytes.len() != 16 {
        return None;
    }
    // .NET / LiteDB UUID (subtype 0x03 or 0x04): standard little-endian Data1/Data2/Data3
    // for subtype 0x03 (C# Guid.ToByteArray()), big-endian for RFC 4122 subtype 0x04.
    let d1 = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let d2 = u16::from_le_bytes([bytes[4], bytes[5]]);
    let d3 = u16::from_le_bytes([bytes[6], bytes[7]]);
    Some(format!(
        "{d1:08x}-{d2:04x}-{d3:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    ))
}

fn format_rfc4122_uuid(bytes: &[u8]) -> Option<String> {
    if bytes.len() != 16 {
        return None;
    }
    Some(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5],
        bytes[6], bytes[7],
        bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    ))
}

fn parse_bson_document(buf: &[u8], depth: u8) -> Option<HashMap<String, BsonVal>> {
    if depth > 4 || buf.len() < 5 {
        return None;
    }
    let declared = i32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    if declared < 5 || declared as usize != buf.len() || buf[buf.len() - 1] != 0x00 {
        return None;
    }

    let mut map = HashMap::new();
    let mut i = 4usize;
    let end = buf.len() - 1;

    while i < end {
        let etype = buf[i];
        i += 1;
        // Read C-string key
        let key_start = i;
        while i < end && buf[i] != 0 {
            i += 1;
        }
        if i >= end {
            return None;
        }
        let key = std::str::from_utf8(&buf[key_start..i]).ok()?.to_string();
        if key.is_empty() || key.len() > 128 {
            return None;
        }
        i += 1; // skip null terminator

        let val = match etype {
            0x01 => {
                // Double (8 bytes)
                if i + 8 > end {
                    return None;
                }
                i += 8;
                BsonVal::Other
            }
            0x02 | 0x0D | 0x0E => {
                // UTF-8 String
                if i + 4 > end {
                    return None;
                }
                let slen = i32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
                i += 4;
                if slen < 1 || i + (slen as usize) > end {
                    return None;
                }
                let sbytes = &buf[i..i + (slen as usize) - 1];
                if buf[i + (slen as usize) - 1] != 0 {
                    return None;
                }
                let s = std::str::from_utf8(sbytes).ok()?.to_string();
                i += slen as usize;
                BsonVal::Str(s)
            }
            0x03 => {
                // Embedded document
                if i + 4 > end {
                    return None;
                }
                let dlen = i32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
                if dlen < 5 || i + (dlen as usize) > end {
                    return None;
                }
                let sub = parse_bson_document(&buf[i..i + (dlen as usize)], depth + 1)?;
                i += dlen as usize;
                BsonVal::Doc(sub)
            }
            0x04 => {
                // Embedded array (BSON document with keys "0", "1", ...)
                if i + 4 > end {
                    return None;
                }
                let alen = i32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
                if alen < 5 || i + (alen as usize) > end {
                    return None;
                }
                let sub = parse_bson_document(&buf[i..i + (alen as usize)], depth + 1)?;
                i += alen as usize;
                let mut indexed: Vec<(usize, BsonVal)> = sub
                    .into_iter()
                    .filter_map(|(k, v)| k.parse::<usize>().ok().map(|idx| (idx, v)))
                    .collect();
                indexed.sort_by_key(|(idx, _)| *idx);
                BsonVal::Arr(indexed.into_iter().map(|(_, v)| v).collect())
            }
            0x05 => {
                // Binary (4-byte len + 1-byte subtype + data)
                if i + 5 > end {
                    return None;
                }
                let blen = i32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
                let subtype = buf[i + 4];
                i += 5;
                if blen < 0 || i + (blen as usize) > end {
                    return None;
                }
                let bdata = &buf[i..i + (blen as usize)];
                i += blen as usize;
                if (subtype == 0x03 || subtype == 0x04) && bdata.len() == 16 {
                    let uuid_str = if subtype == 0x03 {
                        format_dotnet_guid(bdata)
                    } else {
                        format_rfc4122_uuid(bdata)
                    };
                    uuid_str.map(BsonVal::Uuid).unwrap_or(BsonVal::Other)
                } else {
                    BsonVal::Other
                }
            }
            0x06 | 0x0A | 0xFF | 0x7F => BsonVal::Other, // Undefined / Null / MinKey / MaxKey
            0x07 => {
                // ObjectId (12 bytes)
                if i + 12 > end {
                    return None;
                }
                i += 12;
                BsonVal::Other
            }
            0x08 => {
                // Boolean (1 byte)
                if i + 1 > end {
                    return None;
                }
                let b = buf[i];
                if b > 1 {
                    return None;
                }
                i += 1;
                BsonVal::Bool(b == 1)
            }
            0x09 | 0x11 => {
                // UTC Datetime / Timestamp (8 bytes)
                if i + 8 > end {
                    return None;
                }
                i += 8;
                BsonVal::Other
            }
            0x0B => {
                // Regex: two C-strings
                for _ in 0..2 {
                    while i < end && buf[i] != 0 {
                        i += 1;
                    }
                    if i >= end {
                        return None;
                    }
                    i += 1;
                }
                BsonVal::Other
            }
            0x10 => {
                // Int32 (4 bytes)
                if i + 4 > end {
                    return None;
                }
                let v = i32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
                i += 4;
                BsonVal::Int32(v)
            }
            0x12 => {
                // Int64 (8 bytes)
                if i + 8 > end {
                    return None;
                }
                let v = i64::from_le_bytes([
                    buf[i],
                    buf[i + 1],
                    buf[i + 2],
                    buf[i + 3],
                    buf[i + 4],
                    buf[i + 5],
                    buf[i + 6],
                    buf[i + 7],
                ]);
                i += 8;
                BsonVal::Int64(v)
            }
            0x13 => {
                // Decimal128 (16 bytes)
                if i + 16 > end {
                    return None;
                }
                i += 16;
                BsonVal::Other
            }
            _ => return None,
        };

        map.insert(key, val);
    }

    if i == end {
        Some(map)
    } else {
        None
    }
}

fn bson_str(doc: &HashMap<String, BsonVal>, key: &str) -> String {
    match doc.get(key) {
        Some(BsonVal::Str(s)) => s.trim().to_string(),
        Some(BsonVal::Uuid(u)) => u.trim().to_ascii_lowercase(),
        _ => String::new(),
    }
}

fn bson_bool(doc: &HashMap<String, BsonVal>, key: &str) -> Option<bool> {
    match doc.get(key) {
        Some(BsonVal::Bool(b)) => Some(*b),
        _ => None,
    }
}

fn bson_u64(doc: &HashMap<String, BsonVal>, key: &str) -> u64 {
    match doc.get(key) {
        Some(BsonVal::Int64(v)) if *v > 0 => *v as u64,
        Some(BsonVal::Int32(v)) if *v > 0 => *v as u64,
        _ => 0,
    }
}

fn bson_doc_to_playnite_record(doc: &HashMap<String, BsonVal>) -> Option<PlayniteGameRecord> {
    let name = bson_str(doc, "Name");
    if name.is_empty() {
        return None;
    }
    // Must look like a Playnite Game document (not a Tag/Platform/Source document)
    let has_game_shape = doc.contains_key("IsInstalled")
        || doc.contains_key("GameId")
        || doc.contains_key("InstallDirectory")
        || doc.contains_key("GameActions");
    if !has_game_shape {
        return None;
    }

    let is_installed = bson_bool(doc, "IsInstalled").unwrap_or(false);
    let hidden = bson_bool(doc, "Hidden").unwrap_or(false);
    let game_id = bson_str(doc, "GameId");
    let plugin_id = bson_str(doc, "PluginId").to_ascii_lowercase();
    let install_dir = bson_str(doc, "InstallDirectory");
    let icon = bson_str(doc, "Icon");
    let playtime_secs = bson_u64(doc, "Playtime");

    let mut actions = Vec::new();
    if let Some(BsonVal::Arr(arr)) = doc.get("GameActions") {
        for item in arr {
            let BsonVal::Doc(aobj) = item else {
                continue;
            };
            let path = bson_str(aobj, "Path");
            if path.is_empty() {
                continue;
            }
            let action_type = match aobj.get("Type") {
                Some(BsonVal::Int32(v)) => *v,
                Some(BsonVal::Int64(v)) => *v as i32,
                _ => 0,
            };
            actions.push(PlayniteAction {
                is_play_action: bson_bool(aobj, "IsPlayAction").unwrap_or(false),
                action_type,
                path,
                arguments: bson_str(aobj, "Arguments"),
                working_dir: bson_str(aobj, "WorkingDir"),
            });
        }
    }

    Some(PlayniteGameRecord {
        name,
        game_id,
        plugin_id,
        install_dir,
        is_installed,
        hidden,
        icon,
        playtime_secs,
        actions,
    })
}

fn expand_playnite_vars(raw: &str, install_dir: &str) -> String {
    let dir_clean = install_dir.trim().trim_end_matches(['\\', '/']);
    let mut out = raw.trim().trim_matches('"').to_string();
    if !dir_clean.is_empty() {
        out = out
            .replace("{InstallDir}", dir_clean)
            .replace("{installdir}", dir_clean);
    }
    out
}

/// Converts a parsed Playnite game record into a PrismDeck `GameEntry`.
/// Skips uninstalled or hidden games and resolves Play actions, store URIs, or install exes.
pub fn build_playnite_entry(rec: &PlayniteGameRecord, files_dir: &Path) -> Option<GameEntry> {
    if !rec.is_installed || rec.hidden {
        return None;
    }
    let title = clean_title(&rec.name);
    if title.is_empty() {
        return None;
    }

    // 1. Prefer an explicit File or URL Play Action from Playnite's GameActions
    let chosen_action = rec
        .actions
        .iter()
        .find(|a| a.is_play_action && (a.action_type == 0 || a.action_type == 1))
        .or_else(|| {
            rec.actions
                .iter()
                .find(|a| a.action_type == 0 || a.action_type == 1)
        });

    let (target, args, working_dir, is_uri) = if let Some(act) = chosen_action {
        let expanded = expand_playnite_vars(&act.path, &rec.install_dir);
        let low = expanded.to_ascii_lowercase();
        let act_is_uri = act.action_type == 1
            || low.starts_with("http://")
            || low.starts_with("https://")
            || low.starts_with("steam://")
            || low.starts_with("uplay://")
            || low.starts_with("com.epicgames.launcher://");
        let resolved_target = if !act_is_uri
            && !Path::new(&expanded).is_absolute()
            && !rec.install_dir.is_empty()
        {
            Path::new(&rec.install_dir)
                .join(&expanded)
                .to_string_lossy()
                .to_string()
        } else {
            expanded
        };
        let wd = if !act.working_dir.is_empty() {
            Some(expand_playnite_vars(&act.working_dir, &rec.install_dir))
        } else if !rec.install_dir.is_empty() {
            Some(rec.install_dir.clone())
        } else {
            Path::new(&resolved_target)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
        };
        let resolved_args = expand_playnite_vars(&act.arguments, &rec.install_dir);
        (resolved_target, resolved_args, wd, act_is_uri)
    } else if !rec.game_id.is_empty() && rec.plugin_id == PLUGIN_STEAM {
        (
            format!("steam://rungameid/{}", rec.game_id),
            String::new(),
            if rec.install_dir.is_empty() {
                None
            } else {
                Some(rec.install_dir.clone())
            },
            true,
        )
    } else if !rec.game_id.is_empty() && rec.plugin_id == PLUGIN_EPIC {
        (
            format!(
                "com.epicgames.launcher://apps/{}?action=launch&silent=true",
                rec.game_id
            ),
            String::new(),
            if rec.install_dir.is_empty() {
                None
            } else {
                Some(rec.install_dir.clone())
            },
            true,
        )
    } else if !rec.game_id.is_empty() && rec.plugin_id == PLUGIN_UBISOFT {
        (
            format!("uplay://launch/{}/0", rec.game_id),
            String::new(),
            if rec.install_dir.is_empty() {
                None
            } else {
                Some(rec.install_dir.clone())
            },
            true,
        )
    } else if !rec.install_dir.is_empty() {
        // Fallback: find the largest non-uninstaller .exe in the game's install directory
        let exe = find_primary_exe_in_dir(Path::new(&rec.install_dir))?;
        (
            exe.to_string_lossy().to_string(),
            String::new(),
            Some(rec.install_dir.clone()),
            false,
        )
    } else {
        return None;
    };

    if target.trim().is_empty() {
        return None;
    }

    let exe_name = if !is_uri {
        Path::new(&target)
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
    } else {
        None
    };

    // Resolve Playnite custom icon from `library\files\<Icon>` if present
    let icon_path = if !rec.icon.is_empty() {
        let candidate = Path::new(&rec.icon);
        let resolved = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            files_dir.join(&rec.icon)
        };
        if resolved.is_file() {
            Some(resolved.to_string_lossy().to_string())
        } else {
            None
        }
    } else {
        None
    };

    Some(GameEntry {
        id: generate_id(&target),
        title,
        target,
        args,
        working_dir,
        icon_path,
        icon_index: 0,
        category: EntryCategory::Game,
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
        total_play_secs: rec.playtime_secs,
        last_played_unix: None,
        launch_count: 0,
        stack_items: Vec::new(),
    })
}

fn find_primary_exe_in_dir(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut best: Option<(u64, PathBuf)> = None;
    for ent in entries.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("exe") {
            continue;
        }
        let fname = p
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if fname.contains("unins")
            || fname.contains("crash")
            || fname.contains("redist")
            || fname.contains("setup")
            || fname.contains("helper")
            || fname.contains("updater")
        {
            continue;
        }
        let sz = ent.metadata().map(|m| m.len()).unwrap_or(0);
        if best.as_ref().is_none_or(|(b, _)| sz > *b) {
            best = Some((sz, p));
        }
    }
    best.map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_bson_str(buf: &mut Vec<u8>, key: &str, val: &str) {
        buf.push(0x02);
        buf.extend_from_slice(key.as_bytes());
        buf.push(0x00);
        let len = (val.len() + 1) as i32;
        buf.extend_from_slice(&len.to_le_bytes());
        buf.extend_from_slice(val.as_bytes());
        buf.push(0x00);
    }

    fn encode_bson_bool(buf: &mut Vec<u8>, key: &str, val: bool) {
        buf.push(0x08);
        buf.extend_from_slice(key.as_bytes());
        buf.push(0x00);
        buf.push(if val { 1 } else { 0 });
    }

    fn encode_bson_i64(buf: &mut Vec<u8>, key: &str, val: i64) {
        buf.push(0x12);
        buf.extend_from_slice(key.as_bytes());
        buf.push(0x00);
        buf.extend_from_slice(&val.to_le_bytes());
    }

    fn wrap_bson_doc(body: &[u8]) -> Vec<u8> {
        let total = (4 + body.len() + 1) as i32;
        let mut out = Vec::with_capacity(total as usize);
        out.extend_from_slice(&total.to_le_bytes());
        out.extend_from_slice(body);
        out.push(0x00);
        out
    }

    #[test]
    fn parses_playnite_8_json_with_install_dir_expansion_and_skips_uninstalled() {
        let installed_json = r#"{
            "Name": "Cyberpunk 2077",
            "IsInstalled": true,
            "Hidden": false,
            "InstallDirectory": "D:\\Games\\Cyberpunk 2077",
            "Playtime": 7200,
            "GameActions": [
                {
                    "IsPlayAction": true,
                    "Type": 0,
                    "Path": "{InstallDir}\\bin\\x64\\Cyberpunk2077.exe",
                    "Arguments": "--skipStartScreen",
                    "WorkingDir": "{InstallDir}\\bin\\x64"
                }
            ]
        }"#;
        let rec = parse_playnite_game_json(installed_json).expect("valid playnite json");
        let entry = build_playnite_entry(&rec, Path::new(r"C:\Playnite\library\files"))
            .expect("installed entry builds");
        assert_eq!(entry.title, "Cyberpunk 2077");
        assert_eq!(entry.target, r"D:\Games\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe");
        assert_eq!(entry.args, "--skipStartScreen");
        assert_eq!(entry.total_play_secs, 7200);
        assert!(!entry.is_uri);

        let uninstalled_json = r#"{"Name":"Uninstalled Game","IsInstalled":false,"Hidden":false}"#;
        let urec = parse_playnite_game_json(uninstalled_json).expect("valid json");
        assert!(build_playnite_entry(&urec, Path::new(".")).is_none());
    }

    #[test]
    fn extracts_playnite_litedb_bson_games_and_maps_steam_plugin_uri() {
        let mut body = Vec::new();
        encode_bson_str(&mut body, "Name", "Hades");
        encode_bson_bool(&mut body, "IsInstalled", true);
        encode_bson_bool(&mut body, "Hidden", false);
        encode_bson_str(&mut body, "GameId", "1145360");
        encode_bson_str(&mut body, "PluginId", PLUGIN_STEAM);
        encode_bson_i64(&mut body, "Playtime", 3600);
        let doc = wrap_bson_doc(&body);

        // Surround with LiteDB-like page garbage bytes to verify resilient scanning
        let mut blob = vec![0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x11, 0x22, 0x33];
        blob.extend_from_slice(&doc);
        blob.extend_from_slice(&[0xFF, 0x00, 0x42, 0x99]);

        let records = extract_playnite_records_from_bson_blob(&blob);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].name, "Hades");
        assert_eq!(records[0].playtime_secs, 3600);

        let entry = build_playnite_entry(&records[0], Path::new(".")).expect("steam uri entry");
        assert_eq!(entry.target, "steam://rungameid/1145360");
        assert!(entry.is_uri);
    }
}
