<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><img src="https://img.shields.io/github/v/release/iv0rtexx/PrismDeck?style=flat-square&color=38BDF8" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/status-BETA-FACC15?style=flat-square" alt="Beta Release" />
  <a href="https://www.virustotal.com/gui/file/e702f0d5c5353551760267e5ae6ef27c5416725cb5cfde1b26f6bfbd8a390d31"><img src="https://img.shields.io/badge/VirusTotal-2%2F70%20(v1.3.0--beta.2%20MSVC)-22C55E?style=flat-square" alt="VirusTotal Check" /></a>
  <a href="https://github.com/iv0rtexx/PrismDeck/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/iv0rtexx/PrismDeck/release.yml?style=flat-square&label=Windows%20Build" alt="Build Status" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4?style=flat-square" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Rust-GLSL%20330-orange?style=flat-square" alt="Rust + GLSL 330" />
  <img src="https://img.shields.io/badge/license-MIT-22C55E?style=flat-square" alt="MIT License" />
</p>

<h1 align="center">PrismDeck</h1>

<p align="center">
  Native Windows 10/11 game &amp; launcher dock in pure Rust. OpenGL liquid-glass shader, <code>SW_HIDE</code> ~0% idle GPU, offline by default, zero webviews.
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

> **Beta (`v1.3.0-beta.5`):** Core launching, GLSL glass rendering, multi-store scanning, XInput navigation, Arabic/RTL UI, DPAPI-encrypted SteamGridDB keys, and playtime tracking work daily. Please use the structured [Issue Templates](.github/ISSUE_TEMPLATE/bug_report.yml) to report DPI, multi-monitor, or driver edge cases.

---

## Comparison

| | **PrismDeck** | Winstep Nexus | Rainmeter | Playnite |
| --- | --- | --- | --- | --- |
| **Purpose** | Games &amp; launchers dock | General desktop dock | Skin/widget host | Full library manager |
| **Stack / Size** | Pure Rust + GLSL (`~4.7 MB`) | Closed native app | C++ skin runtime + plugins | .NET / WPF (heavier) |
| **Idle GPU (hidden)** | **`~0%`** (`SW_HIDE` unmaps swapchain) | Always resident | Depends on active skins | Minimized tray/window |
| **Refraction Shader** | Built-in SDF lens + 13-tap blur | Static blur/bitmap | Needs external plugins | No dock refraction |
| **Offline by default** | **Yes** (opt-in SteamGridDB only) | Yes | Skin-dependent | Plugin-dependent |
| **Controller nav** | **XInput** (`LB+RB+Back`, D-pad, `A`/`B`) | No | No | Yes (Fullscreen mode) |
| **Arabic / RTL UI** | **Built-in** (`EN` / `العربية`) | Partial | Skin-dependent | Community locale |
| **Open Source (MIT)** | **Yes** | No | Yes (GPL) | Yes (MIT) |

---

## Features

- **GLSL 330 Liquid Glass (`src/liquid_glass.rs`):** Rounded-box SDF refraction, 13-tap Gaussian frosted blur, edge chromatic dispersion, Fresnel rim lighting, and launch ripple. Uses `PrintWindow(PW_RENDERFULLCONTENT)` when `Appear in Live Streams` is enabled, or cropped `4fps` `BitBlt` when disabled.
- **Glass Color Themes:** `Auto`, `Aurora`, `Cyan`, `Violet`, `Rose`, `Mint`, `Gold`, `Frost`, and `Custom` hue/tint/frost sliders. Menus inherit the active theme with slide/fade animations.
- **`~0%` Idle GPU (`SW_HIDE`):** Unmaps the OpenGL swapchain once closed. The Win32 shell thread restores `ShowWindow(SW_SHOW)` directly on hotkey, tray click, or controller summon.
- **Capped-Pill Scrolling:** Pill width stays capped (`580px` horizontal / `520px` vertical) so large libraries scroll cleanly via mouse wheel, clickable `‹`/`›` chevrons, and a hairline progress thumb.
- **Xbox / XInput Controller Support (`src/gamepad.rs`):** Lazy dynamic `xinput1_4.dll` polling (`1.5s` sleep when disconnected). Summon with `LB + RB + View`, navigate with D-pad/Left Stick, launch with `A`, close with `B`, spin roulette with `Y`.
- **Arabic & English UI (`src/i18n.rs`):** Toggle `EN` / `العربية` from the dock menu. Uses Windows system font fallback (`Segoe UI`) plus pure-Rust Arabic contextual shaping and RTL reordering with zero bundled font bloat.
- **Opt-In SteamGridDB Cover Art (`src/cover_art.rs`):** Zero network calls unless you add your own API key in **Dock Menu → SteamGridDB Key...** and click **Fetch Art** on a game. Uses native Windows `winhttp.dll` (no extra TLS crate).
- **Multi-Store PC Scanner (`src/scanner.rs`):** Scans Steam, Epic, GOG Galaxy, Ubisoft Connect, Battle.net, Xbox/Game Pass, Riot Client, shortcuts, and fixed drives. Always opens a filterable checkbox picker before adding anything.
- **Playtime, Audio Mute & Launcher Sweeper:** Win32 Job Object session tracking, per-game `IAudioSessionManager2` mute in the Now Playing strip, two-click force kill, optional 15s companion launcher auto-close, `Run as Admin`, `High CPU`, and reliable `Open Install Folder`.
- **Portable Storage:** `games.json` / `.bak` stay next to `PrismDeck.exe`. The rebuildable icon cache lives under `%LOCALAPPDATA%\PrismDeck\icon_cache`.

---

## Controls

| Action | Input |
| --- | --- |
| Toggle Dock | `Alt + G` *(rebindable)* · Tray left-click · `LB + RB + View` |
| Navigate (Controller) | D-pad / Left Stick · `A` Launch · `B` Close · `Y` Roulette |
| Search & Launch | Type to filter → `Enter` (or `1`–`9` when search is empty) |
| Scroll Large Libraries | Mouse wheel or `‹` / `›` chevrons |
| Launch / Rename | Left-click icon · `F2` or right-click → `Rename Icon...` |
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

## Display & DPI Notes

- **Tested directly:** Windows 11 x64, primary monitor, `100%` display scaling, horizontal bottom dock and vertical left/right edge morph, `Appear in Live Streams` on & off.
- **Built for (seeking beta test reports):** Multi-monitor setups (`work_area_for_point` / `monitor_bounds_for_point` per anchor) and `125%` / `150%` / mixed-DPI scaling (`ctx.pixels_per_point()` drives physical bounds and backdrop crops).
- If the glass crop, anchor position, or menu clips on your monitor/DPI combination, please open a [Bug Report](.github/ISSUE_TEMPLATE/bug_report.yml) with your exact setup.

---

## Installation

### GitHub Release (Recommended)
Download **`PrismDeck.exe`** from [Releases](https://github.com/iv0rtexx/PrismDeck/releases/latest) — compiled on `windows-latest` MSVC with embedded 9-size icon and `VERSIONINFO`.

### Scoop
```powershell
scoop install https://raw.githubusercontent.com/iv0rtexx/PrismDeck/main/scoop/prismdeck.json
```

### Winget (Manifest Ready)
A `1.6.0` portable manifest is staged in [`winget/manifests/i/iv0rtexx/PrismDeck/1.3.0-beta.5/`](winget/manifests/i/iv0rtexx/PrismDeck/1.3.0-beta.5/) for submission to `microsoft/winget-pkgs` (not yet live in the official winget index).

### Build from Source (MSVC)
```powershell
cargo build --release
```

---

## Security & VirusTotal

PrismDeck makes **zero background network requests**. The only network code in the repository is the strictly opt-in `winhttp.dll` SteamGridDB lookup (triggered only when you provide an API key and click **Fetch Art**).

| Version | Compiler | VirusTotal Result | Notes |
| --- | --- | --- | --- |
| **`v1.3.0-beta.5`** | GitHub Actions MSVC | [Pending scan (`3b78b489...`)](https://www.virustotal.com/gui/file/3b78b489bb0856186f1ae671450ebdcdb20a2a3a51bc1730b2c5d6c755dda4a0) | Fresh MSVC build (`4.70 MB`), new 9-size icon + `VERSIONINFO` verified |
| **`v1.3.0-beta.3`** | GitHub Actions MSVC | [Pending scan (`5250d390...`)](https://www.virustotal.com/gui/file/5250d39027b9d29393ec1d105eb56d1cf029080710322165359e096c8cae3e5b) | Fresh MSVC build (`4.76 MB`), icon + `VERSIONINFO` verified |
| **`v1.3.0-beta.2`** | GitHub Actions MSVC | **[`2/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/e702f0d5c5353551760267e5ae6ef27c5416725cb5cfde1b26f6bfbd8a390d31)** | Defender: Clean · CrowdStrike: Clean · Bkav Pro: Clean · Tags: `peexe`, `64bits` |
| **`v1.2.2`** | GitHub Actions MSVC | [`2/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/eafe11f3c1b89625c18972570f3f0aab66ea0e5f8d48152d22297aa13d8d3050) | Defender: Clean · CrowdStrike: Clean · Tags: `peexe`, `64bits` |

Verify locally:
```powershell
Get-FileHash .\PrismDeck.exe -Algorithm SHA256
```

*(Unsigned Rust binaries that register global hotkeys, capture window backdrops, and track child processes can trigger heuristic flags on smaller AV engines.)*

---

## Roadmap

- **Now (`v1.3.0-beta.5`):** Capped-pill scroll chevrons, XInput controller navigation, Arabic/RTL localization, opt-in SteamGridDB cover art (DPAPI-encrypted key), evolved 9-size diamond icon, unclipped liquid-glass dock menus, Winget manifest staging, structured issue templates.
- **`v1.3.0` Stable:** Verify `125%` / `150%` / mixed-DPI & multi-monitor edge cases from beta reports, polish remaining Arabic dialogs, submit Winget manifest PR to `microsoft/winget-pkgs`.
- **`v1.4.0`:** Optional Auto-Show on Desktop / Ambient Dot mode, drag-to-reorder icons directly inside the pill, per-game Windows Power Plan switching, and optional soft audio cues.

---

## Repository Structure

```text
├── .github/
│   ├── ISSUE_TEMPLATE/             # Bug report (Windows/DPI/monitor) & feature forms
│   └── workflows/release.yml       # MSVC build, icon/VERSIONINFO check & SHA-256 notes
├── assets/                         # Logo, banner, 9-size prismdeck.ico
├── docs/                           # 8s demo GIF & studio preview captures
├── scoop/prismdeck.json            # Scoop manifest
├── winget/manifests/               # WinGet 1.6.0 portable manifest (staged for PR)
└── src/
    ├── main.rs                     # UI, springs, SW_HIDE, menus, HUD, scroll
    ├── liquid_glass.rs             # GLSL 330 SDF refraction + BitBlt/PrintWindow
    ├── gamepad.rs                  # Dynamic XInput controller listener
    ├── i18n.rs                     # EN/AR translations + Arabic shaping/RTL
    ├── cover_art.rs                # Opt-in WinHTTP SteamGridDB lookup
    ├── scanner.rs                  # Multi-store offline PC game scanner
    ├── storage.rs                  # Portable games.json + %LOCALAPPDATA% cache
    ├── icons.rs                    # Icon extraction, custom override & accent sampler
    └── win_utils.rs                # Hotkey, tray, Jobs, mute, Explorer, dialogs
```

## License

[MIT](LICENSE)
