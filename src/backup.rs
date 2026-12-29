use crate::storage::{config_path, icon_cache_dir, save_config, AppConfig};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Exports `games.json` and all cached/custom icons into a single portable `.zip` archive.
/// Returns the number of icon files included.
pub fn export_backup_zip(dest: &Path, cfg: &AppConfig) -> Result<usize, String> {
    let json = serde_json::to_string_pretty(cfg).map_err(|e| format!("Serialize failed: {e}"))?;
    let file = File::create(dest).map_err(|e| format!("Create zip failed: {e}"))?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("games.json", opts)
        .map_err(|e| format!("Zip write failed: {e}"))?;
    zip.write_all(json.as_bytes())
        .map_err(|e| format!("Zip write failed: {e}"))?;

    let mut icon_count = 0usize;
    let cache_dir = icon_cache_dir();
    if let Ok(entries) = fs::read_dir(&cache_dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if !p.is_file() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.to_ascii_lowercase().ends_with(".png") {
                continue;
            }
            if let Ok(bytes) = fs::read(&p) {
                let entry_name = format!("icon_cache/{name}");
                if zip.start_file(entry_name, opts).is_ok() && zip.write_all(&bytes).is_ok() {
                    icon_count += 1;
                }
            }
        }
    }

    zip.finish().map_err(|e| format!("Finalize zip failed: {e}"))?;
    Ok(icon_count)
}

/// Safely validates and imports a PrismDeck `.zip` backup:
/// 1. Verifies `games.json` exists inside the archive and parses as a valid `AppConfig`.
/// 2. Backs up current `games.json` to `games.json.bak` before touching anything.
/// 3. Extracts validated `.png` icon entries (rejecting any path traversal) into `icon_cache/`.
/// 4. Persists the imported config and returns `(AppConfig, imported_icon_count)`.
pub fn import_backup_zip(src: &Path) -> Result<(AppConfig, usize), String> {
    let file = File::open(src).map_err(|e| format!("Cannot open zip: {e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {e}"))?;

    // Step 1: Locate and validate `games.json`
    let parsed_cfg: AppConfig = {
        let mut json_file = archive
            .by_name("games.json")
            .map_err(|_| "Archive missing games.json".to_string())?;
        let mut text = String::new();
        json_file
            .read_to_string(&mut text)
            .map_err(|e| format!("Failed to read games.json: {e}"))?;
        serde_json::from_str::<AppConfig>(&text)
            .map_err(|e| format!("Invalid games.json format: {e}"))?
    };

    // Step 2: Backup current games.json -> games.json.bak
    let cfg_path = config_path();
    if cfg_path.exists() {
        let bak_path = cfg_path.with_extension("json.bak");
        fs::copy(&cfg_path, &bak_path).map_err(|e| format!("Failed to backup games.json: {e}"))?;
    }

    // Step 3: Safely extract icon_cache/*.png entries (strictly flat filenames, no zip-slip)
    let cache_dir = icon_cache_dir();
    let _ = fs::create_dir_all(&cache_dir);
    let mut icons_restored = 0usize;

    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry.name().replace('\\', "/");
        let Some(fname) = raw_name.strip_prefix("icon_cache/") else {
            continue;
        };
        if fname.is_empty()
            || fname.contains('/')
            || fname.contains("..")
            || !fname.to_ascii_lowercase().ends_with(".png")
        {
            continue;
        }
        let mut buf = Vec::new();
        if entry.read_to_end(&mut buf).is_ok() && !buf.is_empty() && buf.len() <= 8 * 1024 * 1024 {
            let dst = cache_dir.join(fname);
            if fs::write(&dst, &buf).is_ok() {
                icons_restored += 1;
            }
        }
    }

    // Step 4: Save imported games.json
    save_config(&parsed_cfg)?;
    Ok((parsed_cfg, icons_restored))
}

/// Directory storing per-game rolling save-game `.zip` backups:
/// `%LOCALAPPDATA%\PrismDeck\save_backups\<game_id>\`
pub fn save_backups_dir(entry_id: &str) -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .map(|b| b.join("PrismDeck").join("save_backups"))
        .unwrap_or_else(|| crate::storage::exe_dir().join("save_backups"));
    let dir = base.join(entry_id);
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Zips all files in `save_dir` into `%LOCALAPPDATA%\PrismDeck\save_backups\<entry_id>\save_<ts>.zip`
/// and prunes older backups so only the last 3 backups are retained.
pub fn backup_game_saves(entry_id: &str, save_dir: &str) -> Result<std::path::PathBuf, String> {
    let src_root = Path::new(save_dir.trim().trim_matches('"'));
    if !src_root.is_dir() {
        return Err("Save folder does not exist".to_string());
    }
    let out_dir = save_backups_dir(entry_id);
    let ts = crate::storage::now_unix();
    let dest = out_dir.join(format!("save_{ts}.zip"));

    let file = File::create(&dest).map_err(|e| format!("Create save zip failed: {e}"))?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    fn walk_zip(
        root: &Path,
        dir: &Path,
        zip: &mut ZipWriter<File>,
        opts: SimpleFileOptions,
        count: &mut usize,
    ) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_dir() {
                walk_zip(root, &p, zip, opts, count);
            } else if p.is_file() {
                let len = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                if len > 64 * 1024 * 1024 {
                    continue;
                }
                if let Ok(rel) = p.strip_prefix(root) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    if let Ok(bytes) = fs::read(&p) {
                        if zip.start_file(rel_str, opts).is_ok() && zip.write_all(&bytes).is_ok() {
                            *count += 1;
                        }
                    }
                }
            }
        }
    }

    let mut file_count = 0usize;
    walk_zip(src_root, src_root, &mut zip, opts, &mut file_count);
    zip.finish().map_err(|e| format!("Finalize save zip failed: {e}"))?;
    if file_count == 0 {
        let _ = fs::remove_file(&dest);
        return Err("Save folder is empty".to_string());
    }

    // Keep only the last 3 `.zip` backups (sorted by filename / timestamp)
    if let Ok(entries) = fs::read_dir(&out_dir) {
        let mut zips: Vec<std::path::PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.eq_ignore_ascii_case("zip"))
                        .unwrap_or(false)
            })
            .collect();
        zips.sort();
        while zips.len() > 3 {
            let oldest = zips.remove(0);
            let _ = fs::remove_file(oldest);
        }
    }

    Ok(dest)
}
