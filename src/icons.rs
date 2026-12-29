use crate::storage::{icon_cache_path, EntryCategory, GameEntry};
use crate::win_utils::{list_hklm_subkeys, read_hklm_string};
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::{DynamicImage, ImageBuffer, Rgba, RgbaImage};
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO,
};

const TARGET_SIZE: u32 = 96;

pub struct ExtractedIcon {
    pub rgba: RgbaImage,
    pub accent: [u8; 3],
}

pub fn load_or_extract_icon(entry: &GameEntry) -> ExtractedIcon {
    let cache = icon_cache_path(&entry.id);
    if cache.exists() {
        if let Ok(img) = image::open(&cache) {
            let rgba = resize_square(img.to_rgba8(), TARGET_SIZE);
            let accent = dominant_accent(&rgba);
            return ExtractedIcon { rgba, accent };
        }
    }

    extract_icon_fresh(entry)
}

pub fn extract_icon_fresh(entry: &GameEntry) -> ExtractedIcon {
    let cache = icon_cache_path(&entry.id);
    let extracted = extract_icon_rgba(entry).unwrap_or_else(|| fallback_badge_for_entry(entry));
    let rgba = resize_square(extracted, TARGET_SIZE);
    let _ = rgba.save(&cache);
    let accent = dominant_accent(&rgba);
    ExtractedIcon { rgba, accent }
}

/// Clears stale launcher/helper `icon_path` (e.g. `upc.exe` or `.url` fallback),
/// re-runs the game executable / `.ico` resolver, persists the resolved `icon_path`
/// onto `entry`, and extracts a fresh icon.
pub fn refresh_entry_icon(entry: &mut GameEntry) -> ExtractedIcon {
    if let Some(best) = resolve_game_icon_source(entry) {
        entry.icon_path = Some(best.to_string_lossy().to_string());
        entry.icon_index = 0;
    } else if entry
        .icon_path
        .as_deref()
        .map(is_launcher_or_helper_exe)
        .unwrap_or(false)
    {
        entry.icon_path = None;
        entry.icon_index = 0;
    }
    extract_icon_fresh(entry)
}

pub fn apply_custom_icon(entry_id: &str, source_path: &Path) -> Option<ExtractedIcon> {
    let path_str = source_path.to_string_lossy();
    let raw = try_decode_image_file(&path_str)
        .or_else(|| extract_hicon_from_binary(&path_str, 0))
        .or_else(|| extract_via_shell_get_file_info(&path_str))?;
    let rgba = resize_square(raw, TARGET_SIZE);
    let cache = icon_cache_path(entry_id);
    let _ = rgba.save(&cache);
    let accent = dominant_accent(&rgba);
    Some(ExtractedIcon { rgba, accent })
}

pub fn apply_custom_icon_bytes(entry_id: &str, bytes: &[u8]) -> Option<ExtractedIcon> {
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = resize_square(img.to_rgba8(), TARGET_SIZE);
    let cache = icon_cache_path(entry_id);
    let _ = rgba.save(&cache);
    let accent = dominant_accent(&rgba);
    Some(ExtractedIcon { rgba, accent })
}

pub fn rgba_to_texture(ctx: &Context, id: &str, rgba: &RgbaImage) -> TextureHandle {
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    ctx.load_texture(format!("icon_{id}"), color_image, TextureOptions::LINEAR)
}

/// Returns true when `path` points to a store launcher, anti-cheat, crash reporter,
/// redistributable, or uninstaller rather than the actual game executable.
pub fn is_launcher_or_helper_exe(path: &str) -> bool {
    let p = Path::new(path);
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| path.to_ascii_lowercase());
    const SKIP_EXES: &[&str] = &[
        "upc.exe",
        "ubisoftgamelauncher",
        "ubisoftconnect",
        "uplay",
        "beservice",
        "battleye",
        "easyanticheat",
        "crashreporter",
        "crashhandler",
        "unitycrash",
        "unins000",
        "uninstall",
        "redist",
        "vc_redist",
        "vcredist",
        "dxsetup",
        "ue4prereq",
        "ueprereq",
        "dotnet",
        "helper",
        "updater",
        "setup",
        "steam.exe",
        "epicgameslauncher",
        "eadesktop",
        "eadownloader",
        "origin.exe",
        "galaxyclient",
        "battle.net.exe",
        "riotclientservices",
        "riotclientux",
    ];
    SKIP_EXES.iter().any(|s| name.contains(s))
}

/// Resolves the best real game `.ico` or primary `.exe` inside a game's install directory
/// (supporting Ubisoft Connect `uplay://`, Steam `steam://`, Epic, EA, and direct installs),
/// filtering out launcher/helper/anti-cheat/crash-reporter executables.
pub fn resolve_game_icon_source(entry: &GameEntry) -> Option<PathBuf> {
    let mut candidate_dirs: Vec<PathBuf> = Vec::new();
    let push_dir = |dirs: &mut Vec<PathBuf>, p: PathBuf| {
        if p.is_dir() {
            let low = p.to_string_lossy().to_ascii_lowercase();
            if !low.ends_with("\\ubisoft game launcher")
                && !low.ends_with("\\steam")
                && !low.ends_with("\\epic games\\launcher")
                && !dirs.iter().any(|d| d.eq_ignore_ascii_case_path(&p))
            {
                dirs.push(p);
            }
        }
    };

    if let Some(wd) = entry.working_dir.as_deref() {
        if !wd.trim().is_empty() {
            push_dir(&mut candidate_dirs, PathBuf::from(wd));
        }
    }
    if !entry.is_uri {
        let tp = Path::new(&entry.target);
        if let Some(parent) = tp.parent() {
            push_dir(&mut candidate_dirs, parent.to_path_buf());
        }
    }

    let target_l = entry.target.to_ascii_lowercase();

    // Ubisoft Connect URI: uplay://launch/<id>/0
    if let Some(rest) = target_l.strip_prefix("uplay://launch/") {
        let id = rest.split('/').next().unwrap_or("").trim();
        if !id.is_empty() {
            for base in [
                r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs",
                r"SOFTWARE\Ubisoft\Launcher\Installs",
            ] {
                let key = format!(r"{base}\{id}");
                if let Some(dir) = read_hklm_string(&key, "InstallDir") {
                    push_dir(&mut candidate_dirs, PathBuf::from(dir));
                }
            }
        }
    }

    // Fallback Ubisoft registry match by game title tokens (for .url / custom shortcuts)
    if candidate_dirs.is_empty()
        && (target_l.starts_with("uplay://")
            || entry
                .icon_path
                .as_deref()
                .map(|p| p.to_ascii_lowercase().contains("ubisoft"))
                .unwrap_or(false))
    {
        let title_tokens = significant_tokens(&entry.title);
        for base in [
            r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs",
            r"SOFTWARE\Ubisoft\Launcher\Installs",
        ] {
            for sub in list_hklm_subkeys(base) {
                let key = format!(r"{base}\{sub}");
                if let Some(dir) = read_hklm_string(&key, "InstallDir") {
                    let dir_l = dir.to_ascii_lowercase();
                    if !title_tokens.is_empty()
                        && title_tokens.iter().any(|tok| dir_l.contains(tok))
                    {
                        push_dir(&mut candidate_dirs, PathBuf::from(dir));
                    }
                }
            }
        }
    }

    // Steam URI: steam://rungameid/<appid>
    if let Some(id_raw) = target_l.strip_prefix("steam://rungameid/") {
        let appid = id_raw.split(['/', '?', '&']).next().unwrap_or("").trim();
        if !appid.is_empty() {
            if let Some(dir) = resolve_steam_install_dir(appid) {
                push_dir(&mut candidate_dirs, dir);
            }
        }
    }

    if let Some(ip) = entry.icon_path.as_deref() {
        if !is_launcher_or_helper_exe(ip) {
            if let Some(parent) = Path::new(ip).parent() {
                push_dir(&mut candidate_dirs, parent.to_path_buf());
            }
        }
    }

    let title_tokens = significant_tokens(&entry.title);
    for dir in &candidate_dirs {
        if let Some(best) = find_best_icon_source_in_dir(dir, &title_tokens) {
            return Some(best);
        }
    }
    None
}

trait PathEqIgnoreCase {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool;
}
impl PathEqIgnoreCase for PathBuf {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool {
        self.to_string_lossy()
            .eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

fn significant_tokens(title: &str) -> Vec<String> {
    const STOP: &[&str] = &["the", "and", "for", "edition", "game", "tom", "clancy", "clancys"];
    title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.len() >= 3 && !STOP.contains(&s.as_str()))
        .collect()
}

fn resolve_steam_install_dir(appid: &str) -> Option<PathBuf> {
    let mut roots = vec![PathBuf::from(r"C:\Program Files (x86)\Steam")];
    if let Some(reg) = read_hklm_string(r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath") {
        let p = PathBuf::from(reg);
        if !roots.iter().any(|r| r.eq_ignore_ascii_case_path(&p)) {
            roots.push(p);
        }
    }
    let mut libraries: Vec<PathBuf> = Vec::new();
    for root in &roots {
        libraries.push(root.clone());
        let vdf = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = fs::read_to_string(&vdf) {
            for line in text.lines() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("\"path\"") {
                    if let Some(start) = rest.find('"') {
                        let tail = &rest[start + 1..];
                        if let Some(end) = tail.find('"') {
                            let p = PathBuf::from(tail[..end].replace("\\\\", "\\"));
                            if !libraries.iter().any(|r| r.eq_ignore_ascii_case_path(&p)) {
                                libraries.push(p);
                            }
                        }
                    }
                }
            }
        }
    }
    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let acf = steamapps.join(format!("appmanifest_{appid}.acf"));
        if let Ok(text) = fs::read_to_string(&acf) {
            for line in text.lines() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("\"installdir\"") {
                    if let Some(start) = rest.find('"') {
                        let tail = &rest[start + 1..];
                        if let Some(end) = tail.find('"') {
                            let dir = steamapps.join("common").join(&tail[..end]);
                            if dir.is_dir() {
                                return Some(dir);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

fn find_best_icon_source_in_dir(dir: &Path, title_tokens: &[String]) -> Option<PathBuf> {
    let mut best_ico: Option<(u64, PathBuf)> = None;
    let mut exe_candidates: Vec<PathBuf> = Vec::new();

    if let Ok(entries) = fs::read_dir(dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_file() {
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                let fname = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if ext == "ico"
                    && !fname.contains("unins")
                    && !fname.contains("setup")
                    && !fname.contains("crash")
                    && !fname.contains("upc")
                    && !fname.contains("uplay")
                    && !fname.contains("battleye")
                {
                    let mut score = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                    if title_tokens.iter().any(|tok| fname.contains(tok)) {
                        score = score.saturating_add(500_000);
                    }
                    if best_ico.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                        best_ico = Some((score, p));
                    }
                } else if ext == "exe" && !is_launcher_or_helper_exe(&fname) {
                    exe_candidates.push(p);
                }
            } else if p.is_dir() {
                let dname = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if matches!(
                    dname.as_str(),
                    "support"
                        | "redist"
                        | "_commonredist"
                        | "battleye"
                        | "easyanticheat"
                        | "directx"
                        | "vcredist"
                ) {
                    continue;
                }
                if dname == "binaries" {
                    let win64 = p.join("Win64");
                    if win64.is_dir() {
                        collect_game_exes(&win64, &mut exe_candidates);
                    }
                } else if matches!(dname.as_str(), "bin" | "x64" | "win64" | "game" | "release") {
                    collect_game_exes(&p, &mut exe_candidates);
                }
            }
        }
    }

    if let Some((_, ico_path)) = best_ico {
        if try_decode_image_file(&ico_path.to_string_lossy()).is_some() {
            return Some(ico_path);
        }
    }

    exe_candidates.sort_by_key(|p| {
        let sz = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let path_l = p.to_string_lossy().to_ascii_lowercase();
        let fname = p
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let shipping = if path_l.contains("win64-shipping") {
            200_000_000
        } else {
            0
        };
        let token_hits = title_tokens
            .iter()
            .filter(|tok| fname.contains(tok.as_str()))
            .count() as u64;
        let title_bonus = token_hits.saturating_mul(120_000_000);
        std::cmp::Reverse(sz.saturating_add(shipping).saturating_add(title_bonus))
    });

    for cand in &exe_candidates {
        let s = cand.to_string_lossy();
        if extract_hicon_from_binary(&s, 0).is_some() {
            return Some(cand.clone());
        }
    }
    exe_candidates.into_iter().next()
}

fn collect_game_exes(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.eq_ignore_ascii_case("exe"))
                    .unwrap_or(false)
            {
                let fname = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if !is_launcher_or_helper_exe(&fname) {
                    out.push(p);
                }
            }
        }
    }
}

fn extract_icon_rgba(entry: &GameEntry) -> Option<RgbaImage> {
    let icon_is_launcher = entry
        .icon_path
        .as_deref()
        .map(is_launcher_or_helper_exe)
        .unwrap_or(false);

    // 1. Direct non-launcher icon_path (custom PNG/ICO or resolved game .exe)
    if let Some(icon_path) = entry.icon_path.as_deref() {
        if !icon_path.is_empty() && !icon_is_launcher && Path::new(icon_path).exists() {
            if let Some(img) = try_decode_image_file(icon_path) {
                return Some(img);
            }
            if let Some(img) = extract_hicon_from_binary(icon_path, entry.icon_index) {
                return Some(img);
            }
        }
    }

    // 2. Improved install_dir resolver (fixes Ubisoft Connect / Steam / Epic / EA URI games)
    if let Some(resolved) = resolve_game_icon_source(entry) {
        let s = resolved.to_string_lossy();
        if let Some(img) = try_decode_image_file(&s) {
            return Some(img);
        }
        if let Some(img) = extract_hicon_from_binary(&s, 0) {
            return Some(img);
        }
        if let Some(img) = extract_via_shell_get_file_info(&s) {
            return Some(img);
        }
    }

    // 3. Non-URI target executable
    if !entry.is_uri && Path::new(&entry.target).exists() {
        if let Some(img) = try_decode_image_file(&entry.target) {
            return Some(img);
        }
        if let Some(img) = extract_hicon_from_binary(&entry.target, entry.icon_index) {
            return Some(img);
        }
        if let Some(img) = extract_via_shell_get_file_info(&entry.target) {
            return Some(img);
        }
    }

    // 4. Last resort: original icon_path even if it was a launcher exe
    if let Some(icon_path) = entry.icon_path.as_deref() {
        if !icon_path.is_empty() && Path::new(icon_path).exists() {
            if let Some(img) = extract_hicon_from_binary(icon_path, entry.icon_index) {
                return Some(img);
            }
        }
    }

    None
}

fn try_decode_image_file(path: &str) -> Option<RgbaImage> {
    let lower = path.to_ascii_lowercase();
    if !(lower.ends_with(".ico") || lower.ends_with(".png") || lower.ends_with(".bmp")) {
        return None;
    }
    let img = image::open(path).ok()?;
    Some(img.to_rgba8())
}

fn extract_hicon_from_binary(path: &str, icon_index: i32) -> Option<RgbaImage> {
    unsafe {
        let mut path_buf = [0u16; 260];
        let encoded: Vec<u16> = path.encode_utf16().collect();
        if encoded.len() >= path_buf.len() {
            return None;
        }
        path_buf[..encoded.len()].copy_from_slice(&encoded);
        let mut hicons = [HICON::default(); 1];
        let mut icon_id: u32 = 0;
        let extracted = PrivateExtractIconsW(
            &path_buf,
            icon_index.max(0),
            128,
            128,
            Some(&mut hicons),
            Some(&mut icon_id),
            0,
        );
        if extracted == 0 || hicons[0].0.is_null() {
            return None;
        }
        let img = hicon_to_rgba(hicons[0]);
        let _ = DestroyIcon(hicons[0]);
        img
    }
}

fn extract_via_shell_get_file_info(path: &str) -> Option<RgbaImage> {
    unsafe {
        let wide = HSTRING::from(path);
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || shfi.hIcon.0.is_null() {
            return None;
        }
        let img = hicon_to_rgba(shfi.hIcon);
        let _ = DestroyIcon(shfi.hIcon);
        img
    }
}

unsafe fn hicon_to_rgba(hicon: HICON) -> Option<RgbaImage> {
    let mut info = ICONINFO::default();
    if GetIconInfo(hicon, &mut info).is_err() {
        return None;
    }

    let color_bmp: HBITMAP = info.hbmColor;
    let mask_bmp: HBITMAP = info.hbmMask;

    let result = if !color_bmp.0.is_null() {
        read_bitmap_rgba(color_bmp, mask_bmp)
    } else {
        None
    };

    if !color_bmp.0.is_null() {
        let _ = DeleteObject(color_bmp);
    }
    if !mask_bmp.0.is_null() {
        let _ = DeleteObject(mask_bmp);
    }
    result
}

unsafe fn read_bitmap_rgba(color_bmp: HBITMAP, mask_bmp: HBITMAP) -> Option<RgbaImage> {
    let hdc = GetDC(None);
    if hdc.0.is_null() {
        return None;
    }

    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    if GetDIBits(hdc, color_bmp, 0, 0, None, &mut bmi, DIB_RGB_COLORS) == 0 {
        ReleaseDC(None, hdc);
        return None;
    }

    let width = bmi.bmiHeader.biWidth.unsigned_abs();
    let height = bmi.bmiHeader.biHeight.unsigned_abs();
    if width == 0 || height == 0 || width > 1024 || height > 1024 {
        ReleaseDC(None, hdc);
        return None;
    }

    bmi.bmiHeader.biHeight = -(height as i32);
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB.0;

    let mut bgra = vec![0u8; (width * height * 4) as usize];
    let lines = GetDIBits(
        hdc,
        color_bmp,
        0,
        height,
        Some(bgra.as_mut_ptr().cast()),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    if lines == 0 {
        ReleaseDC(None, hdc);
        return None;
    }

    let any_alpha = bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
    let mut mask_bgra = Vec::new();
    if !any_alpha && !mask_bmp.0.is_null() {
        mask_bgra.resize((width * height * 4) as usize, 0);
        let mut mask_bmi = BITMAPINFO::default();
        mask_bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        mask_bmi.bmiHeader.biWidth = width as i32;
        mask_bmi.bmiHeader.biHeight = -(height as i32);
        mask_bmi.bmiHeader.biPlanes = 1;
        mask_bmi.bmiHeader.biBitCount = 32;
        mask_bmi.bmiHeader.biCompression = BI_RGB.0;
        let _ = GetDIBits(
            hdc,
            mask_bmp,
            0,
            height,
            Some(mask_bgra.as_mut_ptr().cast()),
            &mut mask_bmi,
            DIB_RGB_COLORS,
        );
    }

    ReleaseDC(None, hdc);

    let mut out = RgbaImage::new(width, height);
    for (i, px) in out.pixels_mut().enumerate() {
        let base = i * 4;
        let b = bgra[base];
        let g = bgra[base + 1];
        let r = bgra[base + 2];
        let a = if any_alpha {
            bgra[base + 3]
        } else if !mask_bgra.is_empty() {
            if mask_bgra[base] > 128 {
                0
            } else {
                255
            }
        } else {
            255
        };
        *px = Rgba([r, g, b, a]);
    }
    Some(out)
}

fn resize_square(img: RgbaImage, size: u32) -> RgbaImage {
    let dyn_img = DynamicImage::ImageRgba8(img);
    if dyn_img.width() == size && dyn_img.height() == size {
        return dyn_img.to_rgba8();
    }
    dyn_img
        .resize_exact(size, size, image::imageops::FilterType::CatmullRom)
        .to_rgba8()
}

pub fn dominant_accent(img: &RgbaImage) -> [u8; 3] {
    const BINS: usize = 24;
    let mut weights = [0.0f32; BINS];
    let mut sum_r = [0.0f32; BINS];
    let mut sum_g = [0.0f32; BINS];
    let mut sum_b = [0.0f32; BINS];

    for px in img.pixels() {
        let [r, g, b, a] = px.0;
        if a < 120 {
            continue;
        }
        let rf = f32::from(r) / 255.0;
        let gf = f32::from(g) / 255.0;
        let bf = f32::from(b) / 255.0;
        let (h, s, v) = rgb_to_hsv(rf, gf, bf);
        if s < 0.22 || v < 0.22 {
            continue;
        }
        let val_weight = 1.0 - (v - 0.72).abs().min(0.6);
        let w = s.powf(1.8) * val_weight.max(0.15);
        let bin = ((h / 360.0) * BINS as f32).floor() as usize % BINS;
        weights[bin] += w;
        sum_r[bin] += rf * w;
        sum_g[bin] += gf * w;
        sum_b[bin] += bf * w;
    }

    let (best_bin, &best_w) = weights
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap_or((0, &0.0));

    if best_w <= 0.001 {
        return [56, 189, 248];
    }

    let r = sum_r[best_bin] / best_w;
    let g = sum_g[best_bin] / best_w;
    let b = sum_b[best_bin] / best_w;
    let (h, s, v) = rgb_to_hsv(r, g, b);
    let (nr, ng, nb) = hsv_to_rgb(h, s.clamp(0.62, 0.95), v.clamp(0.75, 1.0));
    [
        (nr * 255.0).round() as u8,
        (ng * 255.0).round() as u8,
        (nb * 255.0).round() as u8,
    ]
}

fn fallback_badge_for_entry(entry: &GameEntry) -> RgbaImage {
    match entry.category {
        EntryCategory::Folder => folder_badge(),
        EntryCategory::Url => url_badge(),
        EntryCategory::File => file_badge(),
        _ => fallback_badge(&entry.title),
    }
}

fn folder_badge() -> RgbaImage {
    let size = TARGET_SIZE;
    ImageBuffer::from_fn(size, size, |x, y| {
        let nx = x as f32 / size as f32;
        let ny = y as f32 / size as f32;
        let in_tab = (0.12..=0.44).contains(&nx) && (0.20..=0.33).contains(&ny);
        let in_body = (0.12..=0.88).contains(&nx) && (0.30..=0.80).contains(&ny);
        if in_body {
            let t = ((ny - 0.30) / 0.50).clamp(0.0, 1.0);
            let r = (250.0 - t * 24.0) as u8;
            let g = (196.0 - t * 44.0) as u8;
            let b = (78.0 - t * 30.0) as u8;
            Rgba([r, g, b, 255])
        } else if in_tab {
            Rgba([238, 174, 56, 255])
        } else {
            Rgba([0, 0, 0, 0])
        }
    })
}

fn url_badge() -> RgbaImage {
    let size = TARGET_SIZE;
    let center = (size as f32 - 1.0) * 0.5;
    let radius = size as f32 * 0.42;
    ImageBuffer::from_fn(size, size, |x, y| {
        let dx = x as f32 - center;
        let dy = y as f32 - center;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist > radius {
            return Rgba([0, 0, 0, 0]);
        }
        let aa = ((radius - dist).clamp(0.0, 1.5) / 1.5 * 255.0) as u8;
        let nx = dx / radius;
        let ny = dy / radius;
        // Subtle globe meridian & equator lines
        let on_line = (ny.abs() < 0.08)
            || ((ny - 0.45).abs() < 0.06)
            || ((ny + 0.45).abs() < 0.06)
            || (nx.abs() < 0.07)
            || (((nx * nx) / 0.28 + ny * ny - 1.0).abs() < 0.14);
        if on_line {
            Rgba([224, 244, 255, aa])
        } else {
            let t = ((ny + 1.0) * 0.5).clamp(0.0, 1.0);
            Rgba([
                (38.0 + t * 18.0) as u8,
                (160.0 - t * 38.0) as u8,
                (245.0 - t * 30.0) as u8,
                aa,
            ])
        }
    })
}

fn file_badge() -> RgbaImage {
    let size = TARGET_SIZE;
    ImageBuffer::from_fn(size, size, |x, y| {
        let nx = x as f32 / size as f32;
        let ny = y as f32 / size as f32;
        let in_page = (0.20..=0.80).contains(&nx) && (0.12..=0.88).contains(&ny);
        let in_fold = nx > 0.62 && ny < 0.30 && (nx - 0.62) > (ny - 0.12);
        if !in_page || in_fold {
            return Rgba([0, 0, 0, 0]);
        }
        let on_stripe = (0.30..=0.68).contains(&nx)
            && ((0.44..=0.49).contains(&ny)
                || (0.57..=0.62).contains(&ny)
                || (0.70..=0.75).contains(&ny));
        if on_stripe {
            Rgba([148, 178, 224, 255])
        } else if nx > 0.60 && ny < 0.31 {
            Rgba([196, 214, 242, 255])
        } else {
            Rgba([232, 240, 252, 255])
        }
    })
}

fn fallback_badge(title: &str) -> RgbaImage {
    let mut hash: u32 = 2166136261;
    for b in title.bytes() {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(16777619);
    }
    let hue = (hash % 360) as f32;
    let (r1, g1, b1) = hsv_to_rgb(hue, 0.65, 0.85);
    let (r2, g2, b2) = hsv_to_rgb((hue + 32.0) % 360.0, 0.78, 0.42);
    let size = TARGET_SIZE;
    let center = (size as f32 - 1.0) * 0.5;
    let radius = size as f32 * 0.44;
    ImageBuffer::from_fn(size, size, |x, y| {
        let dx = x as f32 - center;
        let dy = y as f32 - center;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist > radius {
            return Rgba([0, 0, 0, 0]);
        }
        let t = (y as f32 / size as f32).clamp(0.0, 1.0);
        let r = ((r1 * (1.0 - t) + r2 * t) * 255.0) as u8;
        let g = ((g1 * (1.0 - t) + g2 * t) * 255.0) as u8;
        let b = ((b1 * (1.0 - t) + b2 * t) * 255.0) as u8;
        let aa = ((radius - dist).clamp(0.0, 1.5) / 1.5 * 255.0) as u8;
        Rgba([r, g, b, aa])
    })
}

fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta <= 0.0001 {
        0.0
    } else if (max - r).abs() <= 0.0001 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= 0.0001 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    let s = if max <= 0.0001 { 0.0 } else { delta / max };
    (h, s, max)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let c = v * s;
    let x = c * (1.0 - (((h / 60.0).rem_euclid(2.0)) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h.rem_euclid(360.0) / 60.0).floor() as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (r + m, g + m, b + m)
}
