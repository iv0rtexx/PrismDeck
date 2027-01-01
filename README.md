<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><img src="https://img.shields.io/github/v/release/iv0rtexx/PrismDeck?style=flat-square&color=38BDF8" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/status-1.5--beta-FACC15?style=flat-square" alt="Beta Release" />
  <a href="https://www.virustotal.com/gui/file/f743f31afac065d00f3958441c681ced262461fd5d64556c4530bef26a1e39df"><img src="https://img.shields.io/badge/VirusTotal-1.5--beta-38BDF8?style=flat-square" alt="VirusTotal 1.5-beta" /></a>
  <a href="https://rustyard.store/apps/prismdeck/"><img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard" /></a>
  <a href="https://github.com/iv0rtexx/PrismDeck/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/iv0rtexx/PrismDeck/release.yml?style=flat-square&label=Windows%20Build" alt="Build Status" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4?style=flat-square" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Rust-Native-orange?style=flat-square" alt="Native Rust" />
  <img src="https://img.shields.io/badge/license-GPL--3.0-blue?style=flat-square" alt="GPL-3.0 License" />
</p>

<h1 align="center">PrismDeck</h1>

<p align="center">
  <strong>A fast, liquid-glass game dock and dynamic notch for Windows 10/11.</strong><br />
  Built in pure Rust with smooth animated glass, music &amp; synced lyrics, live notifications, Discord voice controls, and near-zero idle usage.
</p>

<p align="center">
  <img src="docs/preview-demo.gif" alt="PrismDeck 1.5-beta demo" width="84%" />
  <br /><sub>Full quality 1280×720 video: <a href="docs/preview-demo.mp4">docs/preview-demo.mp4</a> (2.97 MiB)</sub>
</p>

<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><strong>Download (1.5-beta)</strong></a> ·
  <a href="#showcase">Showcase</a> ·
  <a href="#features">Features</a> ·
  <a href="#comparison">Comparison</a> ·
  <a href="#controls">Controls</a> ·
  <a href="#installation">Install</a> ·
  <a href="#security--virustotal">VirusTotal</a>
</p>

> **Beta (`1.5-beta` / `v1.5.0-beta.1`):** Adds the new **Dynamic Notch** with moving liquid-glass themes, music with synced lyrics, notifications history, Discord voice controls, a redesigned Settings menu, and smoother auto-hide. Please report any bugs using our [Issue Templates](.github/ISSUE_TEMPLATE/bug_report.yml).

---

## Showcase

### Dynamic Notch (`1.5-beta`)

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-notch-aurora.png" alt="Flowing Aurora Notch and Studio" width="100%" />
      <br /><sub><strong>Aurora &amp; Notch Studio</strong> — Animated liquid glass, custom colors, and quick style controls.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-notch-lyrics.png" alt="Music and Synced Lyrics" width="100%" />
      <br /><sub><strong>Music &amp; Synced Lyrics</strong> — Side-by-side playback controls with automatic Arabic and English lyrics.</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-notch-notifs.png" alt="Notifications History" width="100%" />
      <br /><sub><strong>Notifications</strong> — Clean popups and history with real app icons.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-notch-call.png" alt="Discord Voice Controls" width="100%" />
      <br /><sub><strong>Discord Voice</strong> — See who is speaking, mute, deafen, leave, or manage members.</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-notch-pearl.png" alt="Pearl Light Glass Theme" width="100%" />
      <br /><sub><strong>Light Glass</strong> — Soft translucent light themes that stay easy on the eyes.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-notch-studio.png" alt="Notch Studio Customizer" width="100%" />
      <br /><sub><strong>Notch Studio</strong> — Switch shape, theme, glass feel, and open mode anytime.</sub>
    </td>
  </tr>
</table>

### Liquid Glass Dock

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-bottom.png" alt="Bottom Liquid Glass Dock" width="100%" />
      <br /><sub><strong>Liquid Glass Dock</strong> — Frosted glass with live previews, running indicators, and system tiles.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-side.png" alt="Vertical Side Dock" width="100%" />
      <br /><sub><strong>Dock Anywhere</strong> — Snap smoothly to the bottom, left, or right edge.</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-light.png" alt="Light Theme" width="100%" />
      <br /><sub><strong>Light &amp; Dark Themes</strong> — Curated palettes plus moving color themes and custom JSON packs.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-arabic.png" alt="Arabic RTL Interface" width="100%" />
      <br /><sub><strong>Arabic &amp; English</strong> — Live language switch with full RTL layout.</sub>
    </td>
  </tr>
</table>

---

## Features

- **Liquid Glass Dock:** Native translucent dock for games, apps, folders, and links with smooth hover animations and edge auto-hide.
- **Dynamic Notch:** Independent top-screen island with music & synced lyrics, live notifications, Discord voice controls, focus timer, to-do list, files shelf, and recent captures.
- **Moving Color Themes:** Animated flowing glass themes alongside calm dark and soft light presets, plus custom colors and shareable theme files.
- **Smart Auto-Hide:** Theme-matched edge pill with flexible reveal area, plus automatic hiding while playing games.
- **Game & App Discovery:** Scans Steam, Epic, Riot, GOG, Ubisoft, EA, Battle.net, Xbox, and installed apps, and imports existing Winstep Nexus or Playnite libraries.
- **Profiles & Stacks:** Separate dock loadouts and frosted folders to keep your desktop tidy.
- **Live Previews & Tiles:** Window hover thumbnails, running indicators, playtime tracking, and optional system tiles (Clock, CPU, RAM, GPU, Network).
- **Controller Ready:** Works with Xbox, PlayStation, Switch Pro, and generic controllers with a customizable shortcut.
- **Arabic & English:** Switch between English and Arabic instantly with full RTL support.
- **Light & Private:** Single portable Rust `.exe` with zero Electron/WebViews, near-zero idle usage when hidden, and local-first storage (lyrics and Discord features are optional).

---

## Comparison

| Feature | **PrismDeck 1.5-beta** | Winstep Nexus | Playnite | Rainmeter |
| --- | --- | --- | --- | --- |
| **Dynamic Notch** | **Built-in** | No | No | Manual skins |
| **Animated Liquid Glass** | **Built-in** | Static skins | No | Scripts |
| **Hidden Idle Usage** | **~0% CPU / GPU** | Always active | Tray / window | Depends on skins |
| **Notifications & Lyrics** | **Built-in** | No | No | No |
| **Discord Voice Controls** | **Built-in** | No | No | No |
| **Game Library Management** | Fast dock + imports | Manual | **Full database** | No |
| **System Widgets / Scripting** | Built-in tiles | Built-in widgets | Plugins | **Full scripting** |
| **Controllers** | **Built-in** | No | Fullscreen mode | No |
| **Arabic / RTL** | **Built-in** | Partial | Community | Manual |
| **Format & License** | Single Rust `.exe` · GPL-3.0 | Closed source | .NET · MIT | C++ · GPL |

> **What PrismDeck intentionally skips:** replacing the Windows taskbar/tray, multiple simultaneous docks, kernel-driver temperature sensors, and heavy scripting ecosystems — keeping it small, portable, and fast.

---

## Controls

| Action | Input |
| --- | --- |
| Toggle Dock | `Alt + G` · Tray click · Edge hover · Controller shortcut |
| Open Notch | Hover or click (switchable in Notch Studio) |
| Toggle Notch Strip | Right-click the Notch |
| Search & Launch | Type to filter → `Enter` (or `1`–`9`) |
| Focus / Launch / Reorder | Click to focus or launch · Hold to drag-reorder · `F2` to rename |
| Profiles & Collections | `Ctrl+Alt+Left/Right` (Profiles) · `Tab` / `Ctrl+1–9` (Collections) |
| Add Items | Drag `.exe`, `.lnk`, `.url`, folders, or theme files onto the dock |
| Move Dock | Right-click drag background, or Settings → Display |
| Close Menu | `Esc` or click outside |

---

## Display, Controller & DPI Notes

- **Tested directly on hardware:** Windows 11 x64 (`1080p @ 180 Hz`, `100%` scaling), bottom and side dock layouts, Dynamic Notch, live window previews, Xbox controller, and Arabic/RTL mode.
- **Built & unit-tested (seeking beta feedback):** PlayStation DS4/DualSense, Nintendo Switch Pro, generic HID controllers, multi-monitor setups, and `125%` / `150%` mixed-DPI scaling.

---

## Installation

### GitHub Release (Recommended)
Download **`PrismDeck.exe`** from [Releases](https://github.com/iv0rtexx/PrismDeck/releases/latest) — built on GitHub Actions MSVC with build-provenance attestation.

### Rustyard
Listed on [Rustyard](https://rustyard.store/apps/prismdeck/).

### Scoop
```powershell
scoop install https://raw.githubusercontent.com/iv0rtexx/PrismDeck/main/scoop/prismdeck.json
```

### Build from Source
```powershell
cargo build --release --locked
```

---

## Security & VirusTotal

Every release binary is compiled cleanly on GitHub Actions (`windows-latest` MSVC) with provenance attestation and a published `SHA256SUMS.txt`.

| Version | Compiler | VirusTotal Result | Notes |
| --- | --- | --- | --- |
| **1.5-beta (1.5.0-beta.1, latest)** | GitHub Actions MSVC (attested) | **[Scan / View on VirusTotal](https://www.virustotal.com/gui/file/f743f31afac065d00f3958441c681ced262461fd5d64556c4530bef26a1e39df)** | Rebuilt after Notch hang fix (8.79 MiB, 9,219,072 bytes) · Previous build 32439a9 was  /70 clean |
| **`1.4-beta` (`v1.4.0-beta.4`, prev)** | GitHub Actions MSVC (attested) | **[`1/70` (Verified 2026-12-31)](https://www.virustotal.com/gui/file/334ff0307110cfaa645bb344e4b9a6b86c005b8389ba1fa2f99030d1b90551ba)** | 69/70 clean — only `SecureAge` (`7.07 MB`) |
| **`v1.4.0-beta.2`** | GitHub Actions MSVC (attested) | **[`0/70` (Verified 2026-12-30)](https://www.virustotal.com/gui/file/68ea07889e11e9e247de21c0a92b8a8b98ace62e6cc29e55c238cdd7b0782f1e)** | Clean across all 70 engines (`6.84 MB`) |
| **`v1.3.0-beta.8`** | GitHub Actions MSVC (attested) | **[`0/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/a045fbd67afbebce0f97858fe3c9b78745b5f9836a2415dbae2be886d0acbaaf)** | Clean across all 70 engines (`4.76 MB`) |

Verify locally:
```powershell
Get-FileHash .\PrismDeck.exe -Algorithm SHA256
```

---

## Roadmap

- **Now (`1.5-beta`):** Dynamic Notch, moving liquid-glass themes, music & synced lyrics, notifications history, Discord voice controls, redesigned Settings menu, and improved auto-hide.
- **Next (`1.5.0` Stable):** Stability fixes from beta testing, broader controller & mixed-DPI verification, and RustyFiles add-on submission.

## License

[GNU GPL-3.0](LICENSE) — modified versions distributed to others must remain open source under GPL-3.0.
