<p align="center">
  <img src="assets/prismdeck-logo.png" alt="PrismDeck" width="88" />
</p>

<h1 align="center">PrismDeck</h1>

<p align="center">
  <strong>Your desktop, alive with glass.</strong><br />
  A native liquid-glass game dock and dynamic notch for Windows 10/11 — built in pure Rust.
</p>

<table align="center">
  <tr>
    <td align="center" width="25%"><h3>~0%</h3>idle CPU &amp; GPU<br /><sub>sleeps when hidden</sub></td>
    <td align="center" width="25%"><h3>0 / 69</h3>VirusTotal clean<br /><sub>GitHub-attested build</sub></td>
    <td align="center" width="25%"><h3>12+</h3>themes &amp; styles<br /><sub>dark, light &amp; moving glass</sub></td>
    <td align="center" width="25%"><h3>1 .exe</h3>portable Rust app<br /><sub>no Electron, no installer</sub></td>
  </tr>
</table>

<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><img src="https://img.shields.io/badge/Download_for_Windows-1.5--beta-38BDF8?style=for-the-badge&logo=windows11&logoColor=white" alt="Download PrismDeck for Windows" /></a>
  <a href="https://rustyard.store/apps/prismdeck/"><img src="https://img.shields.io/badge/Get_it_on-Rustyard-1E293B?style=for-the-badge&logo=rust&logoColor=white" alt="Get it on Rustyard" /></a>
</p>

<p align="center">
  <a href="https://www.virustotal.com/gui/file/f743f31afac065d00f3958441c681ced262461fd5d64556c4530bef26a1e39df"><img src="https://img.shields.io/badge/VirusTotal-0%2F69_Clean-22C55E?style=flat-square" alt="VirusTotal 0/69 Clean" /></a>
  <a href="https://github.com/iv0rtexx/PrismDeck/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/iv0rtexx/PrismDeck/release.yml?style=flat-square&label=build" alt="Build Status" /></a>
  <img src="https://img.shields.io/badge/Windows-10_%7C_11-0078D4?style=flat-square" alt="Windows 10/11" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-64748B?style=flat-square" alt="GPL-3.0 License" /></a>
  <a href="https://github.com/iv0rtexx/PrismDeck/releases"><img src="https://img.shields.io/github/downloads/iv0rtexx/PrismDeck/total?style=flat-square&color=818CF8&label=downloads" alt="Downloads" /></a>
</p>

<p align="center">
  <img src="docs/preview-demo.gif" alt="PrismDeck live demo" width="88%" />
  <br /><sub>Watch full quality 1280×720 video: <a href="docs/preview-demo.mp4">preview-demo.mp4</a></sub>
</p>

---

## The Notch

An independent top-screen island that stays smooth whether the dock is open or hidden.

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-notch-aurora.png" alt="Flowing Aurora Notch and Studio" width="100%" />
      <br /><strong>Moving Glass &amp; Studio</strong><br />
      <sub>Animated color flow, custom colors, and quick style controls.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-notch-lyrics.png" alt="Music and Synced Lyrics" width="100%" />
      <br /><strong>Music &amp; Synced Lyrics</strong><br />
      <sub>Side-by-side playback controls with automatic English &amp; Arabic lyrics.</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-notch-notifs.png" alt="Notifications History" width="100%" />
      <br /><strong>Notifications</strong><br />
      <sub>Clean popups and recent history with real app icons.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-notch-call.png" alt="Discord Voice Controls" width="100%" />
      <br /><strong>Discord Voice</strong><br />
      <sub>Live channel members, speaking rings, mute, deafen, and moderation.</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-notch-pearl.png" alt="Light Glass Theme" width="100%" />
      <br /><strong>Calm Light Glass</strong><br />
      <sub>Soft frosted light themes that stay readable and easy on the eyes.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-notch-studio.png" alt="Notch Studio" width="100%" />
      <br /><strong>Made to Fit You</strong><br />
      <sub>Switch between notch, island, or bar — hover or click to open.</sub>
    </td>
  </tr>
</table>

---

## The Dock

A lightweight floating dock for games, apps, folders, and links — tucked neatly out of the way when you play.

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-bottom.png" alt="Bottom Liquid Glass Dock" width="100%" />
      <br /><strong>Liquid Glass</strong><br />
      <sub>Frosted refraction, running indicators, window previews, and system tiles.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-side.png" alt="Vertical Side Dock" width="100%" />
      <br /><strong>Dock Anywhere</strong><br />
      <sub>Snap effortlessly to the bottom, left, or right edge of your monitor.</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/preview-light.png" alt="Light Theme" width="100%" />
      <br /><strong>Themes &amp; Profiles</strong><br />
      <sub>Dark, light, and flowing palettes plus shareable theme packs.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/preview-arabic.png" alt="Arabic RTL Interface" width="100%" />
      <br /><strong>English &amp; العربية</strong><br />
      <sub>Switch languages live with full mirrored RTL layout.</sub>
    </td>
  </tr>
</table>

---

## Why PrismDeck?

- **Built for speed.** One portable Rust binary — no Electron, no WebView bloat, and near-zero usage when hidden.
- **Game-ready out of the box.** Scans Steam, Epic, Riot, GOG, Ubisoft, EA, Battle.net, Xbox, and installed apps. Imports existing Winstep Nexus and Playnite libraries too.
- **Auto-hides smartly.** Folds into a matching edge pill on the desktop and gets out of the way automatically during games.
- **Profiles & stacks.** Keep separate setups for gaming, work, or study and group icons into frosted stacks.
- **Controller friendly.** Navigate with Xbox, PlayStation, Switch Pro, or generic controllers using a customizable shortcut.
- **Local-first.** Your config and library stay on your PC. Lyrics and Discord features are optional.

---

## At a Glance

| | **PrismDeck** | Winstep Nexus | Playnite | Rainmeter |
| --- | --- | --- | --- | --- |
| **Dynamic Notch** | **Built-in** | No | No | Skins |
| **Animated Glass** | **Built-in** | Static | No | Scripts |
| **Notifications & Lyrics** | **Built-in** | No | No | No |
| **Discord Voice** | **Built-in** | No | No | No |
| **Game Library Manager** | Dock + imports | Manual | **Full database** | No |
| **Custom Scripting** | Built-in tiles | Widgets | Plugins | **Full scripting** |
| **Controllers** | **Built-in** | No | Fullscreen | No |
| **Arabic / RTL** | **Built-in** | Partial | Community | Manual |
| **License** | **GPL-3.0** | Closed source | MIT | GPL |

> PrismDeck intentionally does **not** try to replace the Windows taskbar/tray, run multiple simultaneous docks, or act as a scripting engine — it stays focused, fast, and clean.

---

## Install

### Download (Recommended)
Grab **`PrismDeck.exe`** from the [latest release](https://github.com/iv0rtexx/PrismDeck/releases/latest) and run it — no installer needed.

### Rustyard
Find and update PrismDeck through [Rustyard](https://rustyard.store/apps/prismdeck/).

### Scoop
```powershell
scoop install https://raw.githubusercontent.com/iv0rtexx/PrismDeck/main/scoop/prismdeck.json
```

<details>
<summary><strong>Controls &amp; Shortcuts</strong></summary>
<br />

| Action | Input |
| --- | --- |
| Toggle Dock | `Alt + G` · Tray click · Edge hover · Controller shortcut |
| Open Notch | Hover or click (configurable in Notch Studio) |
| Toggle Notch Strip | Right-click the Notch |
| Search &amp; Launch | Type to filter → `Enter` (or `1`–`9`) |
| Focus / Reorder / Rename | Click to focus or launch · Hold to drag · `F2` to rename |
| Profiles &amp; Collections | `Ctrl+Alt+Left/Right` · `Tab` / `Ctrl+1–9` |
| Add Items | Drag `.exe`, `.lnk`, `.url`, folders, or theme files onto the dock |
| Move Dock | Right-click drag background, or Settings → Display |
| Close Menu | `Esc` or click outside |

</details>

<details>
<summary><strong>Hardware &amp; DPI Notes</strong></summary>
<br />

- **Tested directly on hardware:** Windows 11 x64 (`1080p @ 180 Hz`, `100%` scaling), bottom &amp; side layouts, Dynamic Notch, live window previews, Xbox controller, and Arabic/RTL mode.
- **Built &amp; unit-tested (feedback welcome):** PlayStation DS4/DualSense, Switch Pro, generic HID controllers, multi-monitor setups, and `125%` / `150%` mixed-DPI scaling.
- Found a quirk? Open a [Bug Report](.github/ISSUE_TEMPLATE/bug_report.yml).

</details>

<details>
<summary><strong>Build from Source</strong></summary>
<br />

```powershell
cargo build --release --locked
```

</details>

<details>
<summary><strong>Security &amp; VirusTotal History</strong></summary>
<br />

Every release binary is compiled on GitHub Actions (`windows-latest` MSVC) with provenance attestation and a published `SHA256SUMS.txt`.

| Version | Result | File Info |
| --- | --- | --- |
| **`1.5-beta` (`v1.5.0-beta.1`)** | **[`0/69` Clean](https://www.virustotal.com/gui/file/f743f31afac065d00f3958441c681ced262461fd5d64556c4530bef26a1e39df)** | Verified 2027-01-01 · `8.79 MiB` (`9,219,072` bytes) |
| **`1.4-beta` (`v1.4.0-beta.4`)** | **[`1/70` (SecureAge only)](https://www.virustotal.com/gui/file/334ff0307110cfaa645bb344e4b9a6b86c005b8389ba1fa2f99030d1b90551ba)** | Verified 2026-12-31 · `7.07 MB` |
| **`v1.4.0-beta.2`** | **[`0/70` Clean](https://www.virustotal.com/gui/file/68ea07889e11e9e247de21c0a92b8a8b98ace62e6cc29e55c238cdd7b0782f1e)** | Verified 2026-12-30 · `6.84 MB` |
| **`v1.3.0-beta.8`** | **[`0/70` Clean](https://www.virustotal.com/gui/file/a045fbd67afbebce0f97858fe3c9b78745b5f9836a2415dbae2be886d0acbaaf)** | Verified 2026-12-29 · `4.76 MB` |

Verify locally:
```powershell
Get-FileHash .\PrismDeck.exe -Algorithm SHA256
```

</details>

---

<p align="center">
  <sub>Licensed under <a href="LICENSE">GNU GPL-3.0</a> · Built by <a href="https://github.com/iv0rtexx">iv0rtexx</a></sub>
</p>
