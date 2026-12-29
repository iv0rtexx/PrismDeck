# Changelog

All notable changes to **PrismDeck** are documented in this file.

## [1.1.1] - 2026-12-29

### Added
- **Live Underlying-Tab Blur (`PrintWindow`):** Even while `Appear in Live Streams` (`WDA_NONE`) is enabled, PrismDeck now renders the actual tab/window directly behind the pill via `PrintWindow(PW_RENDERFULLCONTENT)` whenever you switch tabs, Alt-Tab, or scroll — zero flicker, zero self-mirroring, and zero idle capture when closed. Opening the dock also ensures a clean hidden `BitBlt` base capture before fading in.
- **25-Tap Dual-Ring Gaussian Frosted Glass:** Replaced the 11-tap blur with a smooth 25-tap dual-ring Gaussian-weighted Vogel disc blur, stronger vibrancy (`1.44×`), and wider bezel lens refraction + chromatic prism edge split.
- **Glass Color Themes & Style Controls:** Added instant glowing color swatches in the dock right-click menu (`Auto`, `Aurora` live iridescent shift, `Cyan`, `Violet`, `Rose`, `Mint`, `Gold`, `Frost`) plus a **`Glass Style & Blur...`** submenu with a **`Custom` Hue slider (`0°–360°`)**, **Color Tint** slider, **Blur Frost** slider, and **Reset Glass**. All settings persist in `games.json`.

### Changed
- **Release Packaging Hygiene:** Set `strip = "none"` in `[profile.release]` and synchronized `build.rs` `VERSIONINFO` (`1.1.1`, `LegalCopyright`, `Comments`) so unsigned release builds retain clean symbol/metadata tables.

## [1.1.0] - 2026-12-29

### Added
- **Liquid Glass 2.0 Optics (`src/liquid_glass.rs`):** Etched-glass micro-roughness grain, inner optical caustic lip, and cursor-tilted Fresnel specular rim lighting (inspired by iOS 26 / macOS Tahoe liquid glass).
- **Raycast-Style Type-to-Launch Command Palette:** Open with `Alt + G` and type any game name to filter live; press `Enter` to launch the top match immediately (`Backspace` edits, `Esc` clears).
- **One-Click Steam & Epic Auto-Import (`src/scanner.rs`):** Pure-Rust offline scanner reading local Steam `libraryfolders.vdf` / `appmanifest_*.acf` and Epic Games `.item` manifests with deduplication, automatic `.exe` icon extraction, and playtime tracking.

## [1.0.0] - 2026-12-29

### Added
- Real-time **GLSL 330 core SDF liquid-glass refraction shader** (11-tap Vogel disc frosted blur + 2 edge-only chromatic prism dispersion taps, adaptive luminance tint, Fresnel rim lighting, cursor-following glare, launch shockwave ripple, scissor-clipped for `~0%` idle GPU).
- **Toggle-only mode** (`Alt + G` global hotkey / `Esc` / tray click) with DPI-safe physical positioning via Win32 `SetWindowPos` and `rcWork`.
- **Automatic side-column morphing** (`Bottom`, `Left`, `Right`) when right-click dragging near monitor edges, with persistent `dock_edge` and inward-opening tooltips and menus.
- **Appear in Live Streams** default enabled (`WDA_NONE`, toggleable to `WDA_EXCLUDEFROMCAPTURE` + continuous capture).
- **Games | Launchers split** with auto-detection, universal drag-and-drop (`.exe`, `.lnk` via `IShellLinkW`, `.url` INI), and native file picker (`GetOpenFileNameW`).
- **Playtime tracking** via Win32 Job Objects + manual `Tracked Process (.exe)` override (`CreateToolhelp32Snapshot`), with 60s auto-save and `games.json.bak` atomic backup recovery.
- **Creative features:** Adaptive Icon-Color Aura, vector-drawn 4-point Prism Star Game Roulette (`Surprise Me`), Golden Playtime Crown, Active-Session Now Playing HUD strip with safe two-click Force Kill, quick Genre Tags filter bar, and **`1`-`9` instant keyboard quick-launch**.
- **Per-game power options:** Run as Admin (`runas`), High CPU Priority (`HIGH_PRIORITY_CLASS`), and Save / Config Folder shortcut with native Windows folder browser (`SHBrowseForFolderW`).
- **Brand & Windows polish:** Custom PrismDeck logo, banner, multi-size `.ico`, embedded window/tray icon, `build.rs` MSVC `.exe` icon/version embedding, single-instance guard (`CreateMutexW` that wakes the running dock), system tray icon, and `Start with Windows` (`HKCU\...\Run\PrismDeck`).
- **Clean right-click menus** with flat hover rows, collapsible `Options` section, and **right-click-again-to-close** toggle behavior.
