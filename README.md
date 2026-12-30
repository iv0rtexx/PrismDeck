<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><img src="https://img.shields.io/github/v/release/iv0rtexx/PrismDeck?style=flat-square&color=38BDF8" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/status-BETA-FACC15?style=flat-square" alt="Beta Release" />
  <a href="https://www.virustotal.com/gui/file/ea0a12f963be746c72613889d40ecacac05773f493ab1469b914cfc00caff408"><img src="https://img.shields.io/badge/VirusTotal-1%2F70%20(v1.4.0--beta.1%20attested)-22C55E?style=flat-square" alt="VirusTotal Check" /></a>
  <a href="https://rustyard.store/apps/prismdeck/"><img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard" /></a>
  <a href="https://github.com/iv0rtexx/PrismDeck/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/iv0rtexx/PrismDeck/release.yml?style=flat-square&label=Windows%20Build" alt="Build Status" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4?style=flat-square" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Rust-GLSL%20330-orange?style=flat-square" alt="Rust + GLSL 330" />
  <img src="https://img.shields.io/badge/license-MIT-22C55E?style=flat-square" alt="MIT License" />
</p>

<h1 align="center">PrismDeck</h1>

<p align="center">
  <strong>Nexus for gamers:</strong> native Rust, GLSL 330 liquid glass, <code>SW_HIDE</code> ~0% idle GPU, no skin scripting, offline by default, zero webviews.
</p>

<p align="center">
  <img src="docs/preview-demo.gif" alt="PrismDeck 9.5-second real-app demo — hover magnification, capped-pill scroll, liquid-glass menu, and Rose, Mint, Cyan, and Aurora color themes" width="82%" />
</p>

<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><strong>Download PrismDeck.exe (Beta)</strong></a> ·
  <a href="#comparison">Comparison</a> ·
  <a href="#features">Features</a> ·
  <a href="#controls">Controls</a> ·
  <a href="#display--dpi-notes">DPI &amp; Monitors</a> ·
  <a href="#security--virustotal">VirusTotal</a> ·
  <a href="#roadmap">Roadmap</a>
</p>

> **Beta (`v1.4.0-beta.1`):** Full Liquid Glass Settings & Context Menu overhaul, 5 selectable dock animations, general app/folder/file/URL pinning, ambient edge auto-hide, hold-to-reorder icons (configurable hold time), detached Collections pill (`Tab` / `Ctrl+1..9`), Playtime Dashboard & 30-day heatmap, Winstep Nexus read-only importer, hybrid offline game scanner, Xbox/PlayStation/Switch Pro/generic HID controllers, full Arabic/RTL UI, and GitHub build-provenance attestation. Please use the structured [Issue Templates](.github/ISSUE_TEMPLATE/bug_report.yml) to report PlayStation/Switch hardware, DPI, or multi-monitor edge cases.

---

## Comparison

| | **PrismDeck** | Winstep Nexus | Rainmeter | Playnite |
| --- | --- | --- | --- | --- |
| **Purpose** | Games, launchers &amp; pinned apps dock | General desktop dock | Skin/widget host | Full library manager |
| **Stack / Size** | Pure Rust + GLSL (`~6.4 MB`) | Closed native app | C++ skin runtime + plugins | .NET / WPF (heavier) |
| **Idle GPU (hidden)** | **`~0%`** (`SW_HIDE` unmaps swapchain) | Always resident | Depends on active skins | Minimized tray/window |
| **Refraction Shader** | Built-in SDF lens + 13-tap blur | Static blur/bitmap | Needs external plugins | No dock refraction |
| **General App / Folder / URL Pinning** | **Yes** (drag-drop, browse, paste path/URL) | Yes | Manual skins | Games/apps only |
| **Ambient Edge Auto-Hide** | **Yes** (10 Hz edge reveal, `~0%` idle GPU) | Yes | Skin-dependent | No |
| **Drag-to-Reorder &amp; Separators** | **Yes** (hold-to-reorder + labeled separators) | Yes | Manual edit | List sort |
| **Winstep Nexus Import** | **Built-in read-only importer** (with review picker) | Native | No | No |
| **Offline by default** | **Yes** (opt-in SteamGridDB &amp; local Discord IPC only) | Yes | Skin-dependent | Plugin-dependent |
| **Controller nav** | **Xbox, DS4, DualSense, Switch Pro, HID** | No | No | Yes (Fullscreen mode) |
| **Arabic / RTL UI** | **Built-in** (`EN` / `العربية`) | Partial | Skin-dependent | Community locale |
| **Open Source (MIT)** | **Yes** | No | Yes (GPL) | Yes (MIT) |

> **What PrismDeck intentionally does NOT do:** desktop widgets (clocks/weather/CPU meters), custom skin scripting, or multi-dock / tabbed shelf workspaces. If you use Nexus strictly as a fast launcher dock for games, apps, folders, and links, PrismDeck gives you a native Rust liquid-glass replacement with ~0% hidden GPU.

---

## Features

- **GLSL 330 Liquid Glass & UI Overhaul (`src/liquid_glass.rs`, `src/ui/settings.rs`, `src/ui/menus.rs`):** Rounded-box SDF refraction, 13-tap Gaussian frosted blur, edge chromatic dispersion, Fresnel rim lighting, and launch ripple. Includes redesigned Liquid Glass right-click Context Menus & `Options >` submenus (vector icons, hover pills, shortcut badges), modern macOS/visionOS Liquid Glass Settings sliders (with full-spectrum HSV `Hue` gradient and live color-swatch hex inputs), smearing/clipping-free Settings backdrop with DPI-safe UV mapping, and real-time non-stale Dock backdrop invalidation (plus optional Windows 11 DWM Acrylic mode).
- **Full Appearance Customization & Selectable Dock Motion (`src/storage.rs`, `src/ui/settings.rs`, `src/ui/dock.rs`):** Live-preview controls for icon size/spacing, padding, corner radius, dock edge offset, hover magnification, glass opacity/blur/tint, Fresnel rim glow/thickness, drop shadow, primary accent, typography, hidden bottom dock scrollbar with soft edge fades, one-click **Reset to Defaults**, and 5 frame-rate-independent **Scroll & Switch Animations** (`Smooth Glide`, `Spring Bounce`, `Wave`, `Carousel`, `Instant`) that settle cleanly to `~0%` idle CPU/GPU.
- **Glass Color Themes & Presets:** `Auto`, `Aurora`, `Cyan`, `Violet`, `Rose`, `Mint`, `Gold`, `Frost`, and `Custom` hue/tint/frost sliders, plus custom saved Glass Presets.
- **`~0%` Idle GPU (`SW_HIDE`):** Unmaps the OpenGL swapchain once closed. The Win32 shell thread restores `ShowWindow(SW_SHOW)` directly on hotkey, tray click, ambient edge hover, or controller summon.
- **All-Controller Support & Remappable Combo (`src/gamepad.rs`, `src/win_utils.rs::hid_gamepad`):** Zero-dependency `xinput1_4.dll` + dynamic `hid.dll` / `setupapi.dll` backend. Auto-detects pad family and shows matching button names: **Xbox** (`LB/RB/View/A/B/Y`), **PlayStation DS4 & DualSense** (`L1/R1/Create/Cross/Circle/Triangle`), **Switch Pro** (`L/R/Minus/B/A/X`, positional), and **generic HID**. Hold-to-rebind summon combo right inside Settings (`games.json` `gamepad_summon_mask`). Sleeps `1.5s` when disconnected (~0% CPU).
- **Complete Arabic & English UI (`src/i18n.rs`):** Live `EN` / `العربية` toggle (no restart) across Settings, dock menus, submenus, entry options, scan picker, HUD strips, and tooltips. Uses Windows system font fallback (`Segoe UI`) plus pure-Rust Arabic contextual shaping and RTL reordering with zero bundled font bloat.
- **Hybrid Offline Game Scanner (`src/scanner.rs`, `assets/known_games.json`):** Installed-only store manifest scanning across Steam (`libraryfolders.vdf` + `StateFlags & 4`), Epic Games (`bIsIncompleteInstall == false`, skipping `UE_*`), Riot Games (`Metadata/*.product_settings.yaml` & Uninstall keys, excluding Riot Client), GOG Galaxy, Ubisoft Connect, EA, Battle.net, and Xbox/Game Pass — combined with an embedded offline `known_games.json` catalog (104+ popular titles) for standalone PC games. Strictly filters out non-game tools/launchers/redistributables, logs diagnostics to `%LOCALAPPDATA%\PrismDeck\scanner.log`, and always opens a review picker with clear "already pinned" feedback.
- **Configurable Local Discord Rich Presence (`src/discord_ipc.rs`):** Strictly opt-in (Off by default) 100% local Windows Named Pipe IPC (`\\.\pipe\discord-ipc-0`..`9`) with zero HTTP requests, customizable Discord Application ID in Settings (validated 17–20 digit Snowflake + **Reset to Default**), and local diagnostics in `%LOCALAPPDATA%\PrismDeck\discord_rpc.log`.
- **Opt-In SteamGridDB Cover Art (`src/cover_art.rs`):** Zero network calls unless you add your own API key (encrypted at rest via Windows **DPAPI** in `%LOCALAPPDATA%\PrismDeck\sgdb_key.dpapi`) and click **Fetch Art** on a game. Uses native `winhttp.dll`.
- **Playtime, Clean Exit & Least-Privilege Force Kill (`src/sessions.rs`, `src/win_utils.rs`):** Win32 Job Object session tracking, per-game `IAudioSessionManager2` mute in the Now Playing strip, guaranteed zero-zombie PrismDeck exit, least-privilege PID/Job-verified Force Kill (`PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION`) with elevation error reporting, generation-tokenized 15s companion launcher auto-close, `Run as Admin`, `High CPU`, and reliable `Open Install Folder`.
- **Portable Storage:** `games.json` / `.bak` stay next to `PrismDeck.exe`. The rebuildable icon cache lives under `%LOCALAPPDATA%\PrismDeck\icon_cache`.

---

## Controls

| Action | Input |
| --- | --- |
| Toggle Dock | `Alt + G` *(rebindable)* · Tray left-click · `LB + RB + View` *(rebindable, family-aware)* |
| Navigate (Controller) | D-pad / Left Stick · Confirm (`A` / `Cross` / `B`) · Back (`B` / `Circle` / `A`) · Spin (`Y` / `Triangle` / `X`) |
| Search & Launch | Type to filter → `Enter` (or `1`–`9` when search is empty) |
| Scroll Large Libraries | Mouse wheel or `‹` / `›` chevrons |
| Launch / Rename / Reorder | Left-click icon · `F2` rename · Hold left-click (`0.3–5.0s`) to drag-reorder |
| Switch Collections | `Tab` / `Shift+Tab` / `Ctrl+1`–`9` (reveals detached Liquid Glass Collections pill) |
| Add `.exe` / `.lnk` / `.url` | Drag onto dock · `+` button · Right-click → `Add Game...` |
| Reposition / Edge Morph | Right-click drag background (`Left` / `Bottom` / `Right`) |
| Language Toggle | Dock menu → `EN` / `العربية` |
| Hide / Close Menu | `Esc` or right-click same icon/background again |

---

## Static Views

<table>
  <tr>
    <td align="center" width="66%">
      <img src="docs/preview-menu.png" alt="PrismDeck liquid-glass right-click menu" width="100%" />
      <br /><sub>Right-click menu with color swatches, edge chips &amp; hotkey recorder</sub>
    </td>
    <td align="center" width="34%">
      <img src="docs/preview-side.png" alt="PrismDeck vertical side column" width="100%" />
      <br /><sub>Auto-morphed left column (Violet)</sub>
    </td>
  </tr>
</table>

---

## Display, Controller & DPI Notes

- **Tested directly on hardware:** Windows 11 x64 (`1080p @ 180 Hz`, `100%` scaling), Radeon RX 580, horizontal bottom dock & vertical left/right edge morph, `Appear in Live Streams` on & off, Xbox controller (`XInput`), and live `EN / العربية` RTL menus.
- **Built & unit-tested (seeking beta hardware reports):** PlayStation DS4/DualSense (USB & Bluetooth HID reports), Nintendo Switch Pro (`0x30` & `0x3F`), generic DirectInput/HID pads, multi-monitor setups (`GetDpiForMonitor` + per-anchor `work_area_for_point`), and `125%` / `150%` / mixed-DPI scaling.
- Found a quirk with your controller, monitor, or DPI? Open a [Bug Report](.github/ISSUE_TEMPLATE/bug_report.yml) with your exact setup.

---

## Installation

### GitHub Release (Recommended)
Download **`PrismDeck.exe`** from [Releases](https://github.com/iv0rtexx/PrismDeck/releases/latest) — compiled on `windows-latest` MSVC with embedded 9-size icon and `VERSIONINFO`.

### Rustyard
PrismDeck is verified and listed on [Rustyard](https://rustyard.store/apps/prismdeck/) (GitHub-attested build, `0/70` VirusTotal, checksum verification).

### Scoop
```powershell
scoop install https://raw.githubusercontent.com/iv0rtexx/PrismDeck/main/scoop/prismdeck.json
```

### Winget (Manifest Ready)
A `1.6.0` portable manifest is staged in [`winget/manifests/i/iv0rtexx/PrismDeck/1.3.0-beta.8/`](winget/manifests/i/iv0rtexx/PrismDeck/1.3.0-beta.8/) for submission to `microsoft/winget-pkgs` (held for `v1.3.0` stable).

### Build from Source (MSVC)
```powershell
cargo build --release
```

---

## Security & VirusTotal

PrismDeck makes **zero background network requests**. The only network code in the repository is the strictly opt-in `winhttp.dll` SteamGridDB lookup (triggered only when you provide an API key and click **Fetch Art**).

| Version | Compiler | VirusTotal Result | Notes |
| --- | --- | --- | --- |
| **`v1.4.0-beta.1`** | GitHub Actions MSVC (attested, `opt-level = 3`) | **[`1/70` (Verified 2026-12-30)](https://www.virustotal.com/gui/file/ea0a12f963be746c72613889d40ecacac05773f493ab1469b914cfc00caff408)** | 69 engines clean (CrowdStrike, Kaspersky, Bitdefender, ESET, SecureAge: Clean) · 1 generic ML flag (`Microsoft: Trojan:Win32/Wacatac.B!ml` on unsigned binary). `RT_MANIFEST`, System32-only `LoadLibraryExW`, zero shell spawns (`6.37 MB`) |
| **`v1.3.0-beta.8`** | GitHub Actions MSVC (attested) | **[`0/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/a045fbd67afbebce0f97858fe3c9b78745b5f9836a2415dbae2be886d0acbaaf)** | **Clean across all 70 engines!** GitHub-attested MSVC build (`4.76 MB`) |
| **`v1.3.0-beta.7`** | GitHub Actions MSVC | **[`1/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/5814a8619dc0fd6d76ad5d0bd0c770a2327c8b7b7abf3d9c4237acabfc7f1428)** | Defender, CrowdStrike, Kaspersky, Bitdefender, ESET, Bkav Pro: Clean · Only `SecureAge` (`4.75 MB`) |
| **`v1.3.0-beta.6`** | GitHub Actions MSVC | Not scanned (`95c5d9c8...`, superseded by `beta.7`) | MSVC build (`4.71 MB`), blocking Clippy `-D warnings` green |
| **`v1.3.0-beta.2`** | GitHub Actions MSVC | **[`2/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/e702f0d5c5353551760267e5ae6ef27c5416725cb5cfde1b26f6bfbd8a390d31)** | Defender: Clean · CrowdStrike: Clean · Bkav Pro: Clean · Tags: `peexe`, `64bits` |
| **`v1.2.2`** | GitHub Actions MSVC | [`2/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/eafe11f3c1b89625c18972570f3f0aab66ea0e5f8d48152d22297aa13d8d3050) | Defender: Clean · CrowdStrike: Clean · Tags: `peexe`, `64bits` |

Verify locally (`v1.4.0-beta.1` GitHub Release `PrismDeck.exe` SHA-256: `ea0a12f963be746c72613889d40ecacac05773f493ab1469b914cfc00caff408`):
```powershell
Get-FileHash .\PrismDeck.exe -Algorithm SHA256
```

*(Unsigned Rust binaries that register global hotkeys, capture window backdrops, read HID gamepads, and track child processes can trigger heuristic flags on smaller AV engines.)*

---

## Roadmap

- **Now (`v1.4.0-beta.1`):** Liquid Glass Settings & Context Menu overhaul, live geometry/blur/rim sliders, 5 selectable scroll animations, DWM Acrylic mode, general app/folder/file/URL pinning, ambient edge auto-hide, hold-to-reorder icons (configurable hold time), detached Collections pill, Playtime Dashboard & 30-day heatmap, Winstep Nexus read-only importer, hybrid offline scanner (`known_games.json`), local Discord IPC, `RT_MANIFEST`, and GitHub build-provenance attestation.
- **`v1.4.0` Stable:** Confirm real-world PS/Switch/generic HID and `125%` / `150%` mixed-DPI beta reports, restore `0/70` VirusTotal clean status on the attested MSVC binary, and submit Winget PR to `microsoft/winget-pkgs`.

---

## Repository Structure

```text
├── .github/
│   ├── ISSUE_TEMPLATE/             # Bug report (Windows/DPI/monitor) & feature forms
│   └── workflows/release.yml       # MSVC check, tests, blocking Clippy, icon check & SHA-256
├── assets/                         # Brand SVG/PNG, banner, 9-size prismdeck.ico
├── docs/                           # 9.5s demo GIF, static previews & Director reports
├── scoop/prismdeck.json            # Scoop manifest
├── scripts/                        # Reusable studio preview generator & icon embedder
├── winget/manifests/               # WinGet 1.6.0 portable manifest (staged for PR)
└── src/
    ├── main.rs                     # Entry point, DPI-aware ViewportBuilder
    ├── app.rs                      # Core state, springs, SW_HIDE, input & session loop
    ├── capture.rs                  # Background capture thread (Arc<[u8]> + throttling)
    ├── sessions.rs                 # Job Object tracking & SweepCoordinator
    ├── gamepad.rs                  # Multi-family controller engine & combo recorder
    ├── i18n.rs                     # EN/AR translations, Arabic shaping & RTL helpers
    ├── liquid_glass.rs             # GLSL 330 SDF refraction, tex_sub_image_2d & PrintWindow
    ├── cover_art.rs                # Opt-in WinHTTP SteamGridDB lookup
    ├── scanner.rs                  # Multi-store offline PC game scanner
    ├── storage.rs                  # Portable games.json, .bak recovery & DPAPI key store
    ├── icons.rs                    # Icon extraction, custom override & accent sampler
    ├── win_utils.rs                # Hotkey, tray, Jobs, mute, DPAPI & hid_gamepad FFI
    └── ui/                         # dock.rs, menus.rs, scan_picker.rs, hud.rs, helpers.rs
```

## License

[MIT](LICENSE)
