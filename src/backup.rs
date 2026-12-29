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
