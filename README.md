<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><img src="https://img.shields.io/github/v/release/iv0rtexx/PrismDeck?style=flat-square&color=38BDF8" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/status-1.5--beta-FACC15?style=flat-square" alt="Beta Release" />
  <a href="https://www.virustotal.com/gui/file/a32439a9c2f5ca5de9cc0524025ffef5863fd72019d1d129aec18f8c4ee20e32"><img src="https://img.shields.io/badge/VirusTotal-0%2F70%20Clean-22C55E?style=flat-square" alt="VirusTotal 0/70 Clean" /></a>
  <a href="https://rustyard.store/apps/prismdeck/"><img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard" /></a>
  <a href="https://github.com/iv0rtexx/PrismDeck/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/iv0rtexx/PrismDeck/release.yml?style=flat-square&label=Windows%20Build" alt="Build Status" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4?style=flat-square" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Rust-GLSL%20330-orange?style=flat-square" alt="Rust + GLSL 330" />
  <img src="https://img.shields.io/badge/license-GPL--3.0-blue?style=flat-square" alt="GPL-3.0 License" />
</p>

<h1 align="center">PrismDeck</h1>

<p align="center">
  <strong>The zero-idle Liquid Glass Dock &amp; Native Dynamic Notch for Windows 10/11:</strong> pure Rust, GLSL 330 + DirectComposition, moving liquid-color themes, live Notifications History, Discord Voice RPC, auto-synced lyrics, and <code>0.00%</code> hidden CPU/GPU — offline by default.
</p>

<p align="center">
  <img src="docs/preview-demo.gif" alt="PrismDeck 1.5-beta live demo — Flowing Aurora Liquid Notch, Side-by-Side Lyrics, Notch Studio, Discord Voice RPC &amp; Moderation, Notifications History, Calm Smoked Pearl Glass, and Clips Shelf" width="84%" />
  <br/><sub>Watch crisp 1280×720 H.264 MP4: <a href="docs/preview-demo.mp4">docs/preview-demo.mp4</a> (2.97 MiB)</sub>
</p>

<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><strong>Download PrismDeck.exe (Beta)</strong></a> ·
  <a href="#comparison">Comparison</a> ·
  <a href="#showcase">Showcase</a> ·
  <a href="#features">Features</a> ·
  <a href="#controls">Controls</a> ·
  <a href="#display--dpi-notes">DPI &amp; Monitors</a> ·
  <a href="#security--virustotal">VirusTotal</a> ·
  <a href="#roadmap">Roadmap</a>
</p>

> **Beta (`1.5-beta` / `v1.5.0-beta.1`):** Major upgrade introducing the **independent native Direct3D 11 + Direct2D + DirectComposition Notch** (zero black box in screenshots, full 180 Hz smoothness even when the dock is hidden), **Notch Studio** with 12 themes + **Moving Liquid Color Flow (`Still | Drift | Vivid`)**, **Glass Density (`Sheer | Frosted | Solid`)**, **Open mode (`Hover | Click`)**, and custom rainbow picker; **side-by-side Music + auto-synced LRCLIB lyrics**; **5-second auto-dismiss Notifications + History panel with real app icons**; **Discord Voice RPC + speaking sonar rings + right-click moderation menu**; **flush, theme-matched Liquid Glass Ambient Edge Pill** with **`Center Only` Trigger Width slider (`80–1200 px`)** and `Show: Always | Music | On Hover`; **full A-to-Z Settings Menu remaster** with complete search cards; **calmer smoked Pearl/Frost light themes**; **5 animated flowing dock themes** (`Aurora`, `Nebula`, `Sunset`, `Ocean`, `Sakura`); and **async background Notch polling** (zero "Not Responding" stalls). Report edge cases using our [Issue Templates](.github/ISSUE_TEMPLATE/bug_report.yml).

---

## Comparison

Facts over superlatives — how PrismDeck stacks up against the most popular Windows docks and game launchers:

| Capability | **PrismDeck 1.5-beta** | Winstep Nexus (Free) | Playnite | Rainmeter |
| --- | --- | --- | --- | --- |
| **Dynamic Top Notch (Native DComp)** | **Yes** (Music+Lyrics, Discord RPC, Notifs History, Focus, Files, Clips) | No | No | Manual skins |
| **Moving Liquid-Color Glass** | **5 animated flowing themes (`Aurora`, `Nebula`, `Sunset`, `Ocean`, `Sakura`) + `Still/Drift/Vivid`** | Static bitmaps | No | Scripts |
| **Idle CPU / GPU (Hidden)** | **`0.00%` CPU / `0.00%` GPU** (`SW_HIDE` unmaps swapchain) | Always resident | Heavy desktop window / tray | Depends on active skins |
| **Native Stack &amp; Footprint** | **Single portable Rust `.exe`** (no Electron, no WebViews) | Legacy Win32 installer + services | .NET / WPF + plugins | C++ runtime + `.ini` scripts |
| **Glass Material** | **GLSL 330 SDF Liquid Glass + SDF-clipped Fluent Acrylic + Direct2D** | Bitmap `.nxtheme` skins | Standard XAML | External blur plugins |
| **Notifications History &amp; Real Icons** | **5s auto-dismiss toasts + 40-item history + real WinRT/Win32 app icons** | No | No | No |
| **Discord Voice Control** | **Live RPC members, speaking rings, mute/deafen/leave + moderation menu** | No | No | No |
| **Live System Tiles** | **Zero-Idle Glass Tiles** (Clock, CPU, RAM, GPU %, Net — `0%` hidden polling) | Always-on modules | No | Always-on skins |
| **Running Apps &amp; Previews** | **Process-identity bars + click-to-focus + live DWM hover thumbnails** *(incl. Discord/Squirrel &amp; Store/UWP)* | Full taskbar/tray replacement | Launch status only | Plugin-based |
| **Auto Game Mode** | **Built-in Eco Glass + Fullscreen Edge-Reveal Guard** (`>65%` GPU / 3D) | Manual pause / hide | Fullscreen mode only | Manual |
| **Ambient Edge Auto-Hide** | **Flush theme-matched Liquid Glass pill + `Center Only` Trigger Width (`80–1200 px`)** | Yes | No | Skin-dependent |
| **Workspaces &amp; Grouping** | **Dock Profiles** (hotkey/controller) + **Liquid Glass Stacks** + Separators | Multi-dock + Shelf *(paid for Shelf)* | Library filters | Multi-layout |
| **Themes &amp; Audio** | **5 curated themes + 12 Dock &amp; Notch styles + `<64 KB` `.prismtheme.json` + custom rainbow picker** | `.nxtheme` packs + `.wav` packs | Theme packages | `.rmskin` |
| **Discovery &amp; Migration** | **Offline Game + App Scanners + read-only Nexus &amp; Playnite Importers** | Native | Store plugins | Manual |
| **Controller Navigation** | **Xbox, DS4, DualSense, Switch Pro, HID** (remappable combo) | No | Yes (Fullscreen mode) | No |
| **Arabic / RTL UI** | **Built-in live toggle** (`EN` / `العربية`, pure-Rust shaping, RTL lyrics) | Partial | Community locale | Manual |
| **Offline &amp; Open Source** | **Local-first (opt-in LRCLIB / SteamGridDB) · GPL-3.0 License** | Closed source | Open source (MIT) | Open source (GPL) |

> **What PrismDeck intentionally does NOT do** (to stay fast, portable, AV-clean, and at `0.00%` hidden idle):
> 1. **Taskbar / System Tray Replacement:** Complements the Windows taskbar instead of replacing it.
> 2. **Multiple Simultaneous Docks:** Uses one clean island with instant **Dock Profiles** and **Glass Stacks** rather than multiple always-on edges.
> 3. **Weather, Email, or Always-On Desktop Widgets:** Only gamer-relevant live Glass Tiles — sampled strictly while the dock is open.
> 4. **GPU Temp / Fan RPM Sensors:** Omitted intentionally because reliable hardware thermal reads on Windows require vendor kernel drivers (Ring0/NVML) or Administrator privileges.
> 5. **Bitmap `.nxtheme` Skins or External Audio Packs:** Themes are strictly validated `<64 KB` JSON files driving the GLSL 330 shader; sound cues are synthesized in memory with zero external `.wav` assets.

---

## Showcase

### Native Liquid-Glass Notch (`1.5-beta`)

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-notch-aurora.png" alt="PrismDeck Flowing Aurora Notch + Studio" width="100%" />
      <br /><sub><strong>Flowing Aurora + Notch Studio</strong> — 3-color moving liquid glass, <code>Color Flow: Still | Drift | Vivid</code>, <code>Glass: Sheer | Frosted | Solid</code>, and <code>Open mode: Hover | Click</code></sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-notch-lyrics.png" alt="PrismDeck Side-by-Side Music and Auto-Synced Lyrics" width="100%" />
      <br /><sub><strong>Music + Auto-Synced Lyrics</strong> — Compact wide side-by-side layout, seek bar, audio source switcher, and Arabic/English lyrics</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-notch-notifs.png" alt="PrismDeck Notifications History Panel" width="100%" />
      <br /><sub><strong>Notifications History</strong> — 5s auto-dismiss toasts, unread badge, scrollable 40-item history, and real app icons</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-notch-call.png" alt="PrismDeck Discord Voice RPC Panel" width="100%" />
      <br /><sub><strong>Discord Voice RPC</strong> — Live channel members, speaking sonar rings, Mute/Deafen/Leave, and right-click moderation menu</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-notch-studio.png" alt="PrismDeck Notch Studio 12 Themes" width="100%" />
      <br /><sub><strong>12 Notch Themes &amp; Custom Picker</strong> — Dual-tone orbs mark animated flowing palettes, plus full rainbow picker</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-notch-pearl.png" alt="PrismDeck Calm Smoked Pearl Light Glass" width="100%" />
      <br /><sub><strong>Calm Smoked Pearl Glass</strong> — Toned silver-blue light theme with crisp dark ink and zero blinding glare</sub>
    </td>
  </tr>
</table>

### Liquid Glass Dock &amp; Settings

<p align="center">
  <img src="docs/preview-bottom.png" alt="PrismDeck Acrylic Frosted Glass bottom dock with Zero-Idle Glass Tiles (Clock, CPU %, RAM %)" width="88%" />
  <br /><sub><strong>Bottom Dock + Zero-Idle Glass Tiles</strong> — Clock/Date, CPU %, and RAM % update only while the dock is open (`0%` polling when hidden)</sub>
</p>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-menu.png" alt="PrismDeck organized Dark Theme Settings panel" width="100%" />
      <br /><sub><strong>Organized Settings (Dark)</strong> — Clear section hierarchy, frosted scrim over busy windows, and instant theme switching</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-light.png" alt="PrismDeck Alabaster Light Theme Settings and daylight glass dock" width="100%" />
      <br /><sub><strong>Alabaster Light Theme</strong> — High-contrast daylight glass with crisp slate ink and royal-blue active controls</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="60%">
      <img src="docs/preview-arabic.png" alt="PrismDeck Arabic RTL Settings interface" width="100%" />
      <br /><sub><strong>Full Arabic / RTL UI</strong> — Mirrored sidebar, right-aligned headers &amp; cards, pure-Rust connected Arabic shaping</sub>
    </td>
    <td align="center" width="40%">
      <img src="docs/preview-side.png" alt="PrismDeck vertical left edge morph and Liquid Glass context menu" width="100%" />
      <br /><sub><strong>Left Edge Morph + Context Menu</strong> — Violet Acrylic side column with vector-icon entry menu</sub>
    </td>
  </tr>
</table>

---

## Features

- **GLSL 330 Liquid Glass &amp; SDF-Clipped Fluent Acrylic (`src/liquid_glass.rs`, `src/capture.rs`):** Rounded-box SDF refraction, 13-tap Gaussian frosted blur, edge chromatic dispersion, Fresnel rim lighting, launch ripple, and smooth Fluent Acrylic blur clipped cleanly to the rounded pill (zero rectangular OS corner bleed or edge streaking).
- **Zero-Idle Architecture (`0.00%` CPU / `0.00%` GPU Hidden):** When hidden (`SW_HIDE`), PrismDeck unmaps the swapchain and parks the UI loop completely. The Win32 shell thread wakes the dock instantly via hotkey, tray click, controller combo, or ambient screen-edge hover (`0–1500 ms` configurable reveal delay).
- **Auto Game Mode (Eco Glass + Fullscreen Edge Guard):** Automatically detects fullscreen 3D games (`SHQueryUserNotificationState`), running pinned games, or heavy GPU workloads (`>70%`), switching to a lightweight Eco Glass shader pass and optionally blocking accidental screen-edge reveals mid-match (`Alt+G` and controller summon always still work).
- **Zero-Idle Glass Tiles (`src/tiles.rs`):** Pure Win32 `Clock & Date` (on by default) plus opt-in `CPU %`, `RAM %`, `GPU %`, and `Network Up/Down` pills integrated directly into the floating Liquid Glass strip — zero sampling while hidden.
- **Universal Running Indicators, Live DWM Hover Previews &amp; Click-to-Focus (`src/dwm_preview.rs`):** 3-tier process-identity matcher tracks standard `.exe` apps, auto-updating Electron/Squirrel apps (e.g. Discord `phoenix-2.0` / `app-*`), Microsoft Store `WindowsApps` aliases, and UWP `ApplicationFrameHost` apps — displaying green running bars, live hardware-composited Windows DWM thumbnail previews on hover, and single-click window focus (with per-entry multi-instance opt-out).
- **Dock Profiles &amp; Liquid Glass Stacks (`src/storage.rs`, `src/ui/dock.rs`):** Create separate dock loadouts (`Gaming`, `Work`, `Study`) and switch instantly via Settings, `Ctrl+Alt+Left/Right`, `Ctrl+[/]`, or controller `LB/RB`. Group icons into frosted 2×2 **Glass Stacks** with floating popovers.
- **Curated Dark &amp; Light Themes + Portable Theme Packs (`src/theme_pack.rs`):** 5 built-in themes (`Obsidian Glass`, `Alabaster Light`, `Cyber Dusk`, `Nordic Slate`, `Warm Daylight`), custom hue/tint/frost/geometry sliders, and drag-and-drop `<64 KB` `.prismtheme.json` Import/Export.
- **5 Selectable Dock Animations &amp; Procedural Sound Cues (`src/ui/dock.rs`, `src/sound_cues.rs`):** Choose between `Smooth Glide`, `Spring Bounce`, `Wave Magnify`, `Carousel Focus`, and `Instant Snap` (live preview on click, zero-idle settle), plus optional in-memory synthesized Sound Cues (`Glass`, `Click`, `Chime`, off by default).
- **Offline Game &amp; App Scanners + Nexus &amp; Playnite Importers (`src/scanner.rs`, `src/nexus_import.rs`, `src/playnite_import.rs`):** Installed-only store manifest scanning (Steam, Epic, Riot, GOG, Ubisoft, EA, Battle.net, Xbox/Game Pass) + 104-title offline `known_games.json` catalog, Start Menu &amp; Uninstall **App Scanner** (filtering uninstallers/runtimes), and read-only **Winstep Nexus** &amp; **Playnite (8–11)** library importers — all routed through a clean Review Picker.
- **All-Controller Support &amp; Remappable Combo (`src/gamepad.rs`):** Zero-dependency `xinput1_4.dll` + dynamic `hid.dll`/`setupapi.dll` backend with native button labels for **Xbox**, **PlayStation DS4/DualSense**, **Switch Pro**, and generic HID pads. Sleeps `1.5s` when disconnected (`~0%` CPU).
- **Complete Arabic &amp; English UI (`src/i18n.rs`):** Live `EN` / `العربية` toggle (no restart) with mirrored RTL layout and pure-Rust contextual Arabic shaping.
- **Playtime Dashboard, Real Force Kill &amp; Opt-In Integrations (`src/sessions.rs`, `src/cover_art.rs`, `src/discord_ipc.rs`):** Job Object playtime tracking + 30-day heatmap, per-game audio mute in Now Playing, real End Task (Force Kill) across game subfolders/URI apps with clear feedback, optional local Named Pipe Discord Rich Presence (zero internet calls), and strictly opt-in DPAPI-encrypted SteamGridDB cover art.

---

## Controls

| Action | Input |
| --- | --- |
| Toggle Dock | `Alt + G` *(rebindable)* · Tray left-click · Screen edge hover (`0–1500 ms`) · `LB + RB + View` *(rebindable)* |
| Navigate (Controller) | D-pad / Left Stick · Confirm (`A`/`Cross`/`B`) · Back (`B`/`Circle`/`A`) · Spin (`Y`/`Triangle`/`X`) · Profiles (`LB`/`RB`) |
| Search &amp; Launch | Type to filter → `Enter` (or `1`–`9` when search is empty) |
| Scroll Large Libraries | Mouse wheel or `‹` / `›` chevrons |
| Focus / Launch / Reorder | Left-click (focuses running window or launches) · `F2` rename · Hold left-click (`0.3–5.0s`) to drag-reorder |
| Switch Collections / Profiles | `Tab` / `Shift+Tab` / `Ctrl+1`–`9` (Collections) · `Ctrl+Alt+Left/Right` or `Ctrl+[/]` (Profiles) |
| Add Apps, Folders, Links, Themes | Drag onto dock (`.exe`, `.lnk`, `.url`, folders, `.prismtheme.json`) · Right-click → Settings → `Library` |
| Reposition / Edge Morph | Right-click drag background (`Left` / `Bottom` / `Right`) or Settings → `Display` → `Dock Position` |
| Hide / Close Menu | `Esc` or click outside |

---

## Display, Controller &amp; DPI Notes

- **Tested directly on hardware:** Windows 11 x64 (`1080p @ 180 Hz`, `100%` scaling), horizontal bottom dock &amp; vertical left/right edge morph, Fluent Acrylic, Glass Tiles, live DWM hover previews (including Discord `phoenix-2.0`), Auto Game Mode, `Appear in Live Streams`, Xbox controller (`XInput`), and live `EN / العربية` RTL UI.
- **Built &amp; unit-tested (seeking beta hardware reports):** PlayStation DS4/DualSense (USB &amp; Bluetooth HID reports), Nintendo Switch Pro (`0x30` &amp; `0x3F`), generic DirectInput/HID pads, multi-monitor setups (`GetDpiForMonitor` + per-anchor `work_area_for_point`), and `125%` / `150%` / mixed-DPI scaling.
- Found a quirk with your controller, monitor, or DPI? Open a [Bug Report](.github/ISSUE_TEMPLATE/bug_report.yml) with your exact setup.

---

## Installation

### GitHub Release (Recommended)
Download **`PrismDeck.exe`** from [Releases](https://github.com/iv0rtexx/PrismDeck/releases/latest) — compiled on `windows-latest` MSVC with embedded 9-size icon, `VERSIONINFO`, and GitHub build-provenance attestation.

### Rustyard
PrismDeck is verified and listed on [Rustyard](https://rustyard.store/apps/prismdeck/) (GitHub-attested build, checksum verification).

### Scoop
```powershell
scoop install https://raw.githubusercontent.com/iv0rtexx/PrismDeck/main/scoop/prismdeck.json
```

### Winget (Manifest Ready)
A `1.6.0` portable manifest is staged in [`winget/manifests/i/iv0rtexx/PrismDeck/1.4.0-beta.4/`](winget/manifests/i/iv0rtexx/PrismDeck/1.4.0-beta.4/) for submission to `microsoft/winget-pkgs`.

### Build from Source (MSVC)
```powershell
cargo build --release
```

---

## Security &amp; VirusTotal

PrismDeck makes **zero background network requests**. The only network code in the repository is the strictly opt-in `winhttp.dll` SteamGridDB lookup (triggered only when you provide an API key and click **Fetch Art**).

| Version | Compiler | VirusTotal Result | Notes |
| --- | --- | --- | --- |
| **`1.5-beta` (`v1.5.0-beta.1`, latest)** | GitHub Actions MSVC (attested, `opt-level = 3`) | **[`0/70` (Verified 2027-01-01)](https://www.virustotal.com/gui/file/a32439a9c2f5ca5de9cc0524025ffef5863fd72019d1d129aec18f8c4ee20e32)** | **Clean across all 70 engines!** Microsoft Defender, CrowdStrike Falcon, Kaspersky, Bitdefender, ESET-NOD32, Avast &amp; SecureAge all clean (`8.79 MiB`, `9,218,560` bytes) |
| **`1.4-beta` (`v1.4.0-beta.4`, prev)** | GitHub Actions MSVC (attested, `opt-level = 3`) | **[`1/70` (Verified 2026-12-31)](https://www.virustotal.com/gui/file/334ff0307110cfaa645bb344e4b9a6b86c005b8389ba1fa2f99030d1b90551ba)** | **69/70 clean** — Microsoft Defender, CrowdStrike Falcon, Kaspersky, Bitdefender, ESET-NOD32 &amp; Avast: Clean · Only `SecureAge` (`7.07 MB`, `7,410,688` bytes) |
| **`v1.4.0-beta.2` (prev)** | GitHub Actions MSVC (attested, `opt-level = 3`) | **[`0/70` (Verified 2026-12-30)](https://www.virustotal.com/gui/file/68ea07889e11e9e247de21c0a92b8a8b98ace62e6cc29e55c238cdd7b0782f1e)** | **Clean across all 70 engines!** Microsoft Defender, CrowdStrike, Kaspersky, Bitdefender, ESET, Avast &amp; SecureAge all clean (`6.84 MB`, `7,171,584` bytes) |
| **`v1.4.0-beta.2` (prev)** | GitHub Actions MSVC (attested, `opt-level = 3`) | **[`1/70` (Verified 2026-12-30)](https://www.virustotal.com/gui/file/c36b6ac2c2a4e959ca792b100a99fc31dda032d3ee8eae194f89305cd6247c7f)** | **69/70 clean** — Microsoft Defender, CrowdStrike, Kaspersky, Bitdefender, ESET, Avast: Clean · Only `SecureAge` (`6.84 MB`, `7,170,560` bytes) |
| **`v1.4.0-beta.2` (prev)** | GitHub Actions MSVC (attested, `opt-level = 3`) | **[`2/69` (Verified 2026-12-30)](https://www.virustotal.com/gui/file/d5a8b9ea6c1e204860900326e83b39399440e337f7f0fce6235a22e034a91ed2)** | 67 engines clean (CrowdStrike, Kaspersky, Bitdefender, ESET, Avast, Bkav Pro: Clean) · 2 generic unsigned-binary ML flags (`Microsoft: Wacatac.B!ml`, `SecureAge`). `RT_MANIFEST`, System32-only `LoadLibraryExW`, zero shell spawns (`6.83 MB`) |
| **`v1.4.0-beta.1`** | GitHub Actions MSVC (attested, `opt-level = 3`) | **[`1/70` (Verified 2026-12-30)](https://www.virustotal.com/gui/file/ea0a12f963be746c72613889d40ecacac05773f493ab1469b914cfc00caff408)** | 69 engines clean (CrowdStrike, Kaspersky, Bitdefender, ESET, SecureAge: Clean) · 1 generic ML flag (`Microsoft: Trojan:Win32/Wacatac.B!ml` on unsigned binary). `RT_MANIFEST`, System32-only `LoadLibraryExW`, zero shell spawns (`6.37 MB`) |
| **`v1.3.0-beta.8`** | GitHub Actions MSVC (attested) | **[`0/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/a045fbd67afbebce0f97858fe3c9b78745b5f9836a2415dbae2be886d0acbaaf)** | **Clean across all 70 engines!** GitHub-attested MSVC build (`4.76 MB`) |
| **`v1.3.0-beta.7`** | GitHub Actions MSVC | **[`1/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/5814a8619dc0fd6d76ad5d0bd0c770a2327c8b7b7abf3d9c4237acabfc7f1428)** | Defender, CrowdStrike, Kaspersky, Bitdefender, ESET, Bkav Pro: Clean · Only `SecureAge` (`4.75 MB`) |
| **`v1.3.0-beta.2`** | GitHub Actions MSVC | **[`2/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/e702f0d5c5353551760267e5ae6ef27c5416725cb5cfde1b26f6bfbd8a390d31)** | Defender, CrowdStrike, Bkav Pro: Clean (`peexe`, `64bits`) |

Verify locally (`v1.5.0-beta.1` GitHub Release `PrismDeck.exe` SHA-256: `a32439a9c2f5ca5de9cc0524025ffef5863fd72019d1d129aec18f8c4ee20e32`):
```powershell
Get-FileHash .\PrismDeck.exe -Algorithm SHA256
```

*(Unsigned Rust binaries that register global hotkeys, capture window backdrops, read HID gamepads, and track child processes can trigger heuristic flags on smaller AV engines.)*

---

## Roadmap

- **Now (`v1.4.0-beta.2`):** Reorganized Settings hierarchy &amp; high-contrast frosted readability, SDF-clipped Fluent Acrylic, Zero-Idle Glass Tiles, Universal Running App Indicators + Live DWM Hover Previews, Auto Game Mode (Eco Glass + Fullscreen Edge Guard), Dock Profiles &amp; Glass Stacks, 5 Curated Dark/Light Themes + `.prismtheme.json`, procedural Sound Cues, Offline App Scanner, configurable Edge Reveal Delay (`ms`), and reliable End Task.
- **`v1.4.0` Stable:** Confirm real-world PS/Switch/generic HID and `125%` / `150%` mixed-DPI beta reports, verify clean VirusTotal status on the attested MSVC binary, and submit Winget PR to `microsoft/winget-pkgs`.

---

## Repository Structure

```text
├── .github/
│   ├── ISSUE_TEMPLATE/             # Bug report (Windows/DPI/monitor) & feature forms
│   └── workflows/release.yml       # MSVC check, tests, blocking Clippy, icon check & SHA-256
├── assets/                         # Brand SVG/PNG, banner, 9-size prismdeck.ico, known_games.json
├── docs/                           # Evergreen live demo GIF & Dark/Light/Arabic/Side previews
├── scoop/prismdeck.json            # Scoop manifest
├── scripts/                        # Reusable studio preview generator & icon embedder
├── winget/manifests/               # WinGet 1.6.0 portable manifest (staged for PR)
└── src/
    ├── main.rs                     # Entry point, CLI flags & DPI-aware ViewportBuilder
    ├── app.rs                      # Core state, springs, SW_HIDE zero-idle park, Auto Game Mode
    ├── capture.rs                  # Background capture thread (Arc<[u8]> + DWM shadow crop)
    ├── liquid_glass.rs             # GLSL 330 SDF refraction, Fluent Acrylic & Eco Glass shader
    ├── dwm_preview.rs              # 3-tier universal running-window matcher & live DWM thumbnails
    ├── tiles.rs                    # Zero-idle Win32 Glass Tiles (Clock, CPU, RAM, GPU %, Net)
    ├── theme_pack.rs               # 5 curated Dark/Light themes & validated .prismtheme.json I/O
    ├── sound_cues.rs               # Procedural in-memory WAV sound cues (Glass, Click, Chime)
    ├── sessions.rs                 # Job Object tracking, SweepCoordinator & playtime stats
    ├── gamepad.rs                  # Multi-family controller engine & combo recorder
    ├── i18n.rs                     # EN/AR translations, Arabic shaping & RTL helpers
    ├── scanner.rs                  # Multi-store offline PC game & installed app scanners
    ├── nexus_import.rs             # Read-only Winstep Nexus dock importer
    ├── playnite_import.rs          # Read-only Playnite 8-11 library importer (BSON + JSON)
    ├── cover_art.rs                # Opt-in WinHTTP SteamGridDB lookup
    ├── discord_ipc.rs              # Opt-in local Named Pipe Discord Rich Presence
    ├── auto_categorize.rs          # Offline game genre/launcher auto-tagger
    ├── storage.rs                  # Portable games.json, profiles, .bak recovery & DPAPI store
    ├── icons.rs                    # Icon extraction, custom override & accent sampler
    ├── win_utils.rs                # Hotkey, tray, Jobs, mute, End Task, DPAPI & HID FFI
    └── ui/                         # dock.rs, settings.rs, menus.rs, scan_picker.rs, stats.rs, hud.rs, helpers.rs
```

## License

[GNU GPL-3.0](LICENSE) — modified versions distributed to others must remain open source under GPL-3.0.
