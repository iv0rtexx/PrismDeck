<p align="center">
  <img src="assets/prismdeck-banner.png" alt="PrismDeck — Native Liquid-Glass Game Dock for Windows" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/iv0rtexx/PrismDeck/release.yml?style=flat-square&label=Windows%20Build" alt="Build Status" /></a>
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><img src="https://img.shields.io/github/v/release/iv0rtexx/PrismDeck?style=flat-square&color=38BDF8" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/status-BETA-FACC15?style=flat-square" alt="Beta Release" />
  <a href="https://www.virustotal.com/gui/file/e702f0d5c5353551760267e5ae6ef27c5416725cb5cfde1b26f6bfbd8a390d31"><img src="https://img.shields.io/badge/VirusTotal-2%2F70%20(v1.3.0--beta.2%20MSVC)-22C55E?style=flat-square" alt="VirusTotal Check" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4?style=flat-square" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square" alt="Built with Rust" />
  <img src="https://img.shields.io/badge/GPU%20shader-GLSL%20330-A855F7?style=flat-square" alt="GLSL 330" />
  <img src="https://img.shields.io/badge/license-MIT-22C55E?style=flat-square" alt="MIT License" />
</p>

<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><strong>Download PrismDeck.exe (Beta)</strong></a> ·
  <a href="#preview">Preview</a> ·
  <a href="#highlights">Features</a> ·
  <a href="#controls">Controls</a> ·
  <a href="#security--virustotal-verification">VirusTotal</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

**PrismDeck (Beta)** is a lightweight, zero-webview native Windows 10/11 liquid-glass dock launcher written in pure Rust — dedicated strictly to **video games and game launchers**.

It combines a flicker-free transparent OpenGL overlay (`eframe`/`egui` + `glow`) with a custom **GLSL 330 core SDF liquid-glass refraction shader**, **`~0%` idle GPU/CPU** (true `SW_HIDE` when closed), single-instance protection, portable JSON storage, and deep Win32 integration.

> **Beta Notice:** PrismDeck is currently in **public beta** (`v1.3.0-beta.2`). Core launching, liquid-glass rendering, multi-store scanning, and playtime tracking are stable and actively refined — please open an issue if you spot any edge-case bugs!

---

## Preview

<p align="center">
  <img src="docs/preview-demo.gif" alt="PrismDeck 8-Second Real-App Demo — Magnetic Hover, Scroll Chevrons, Liquid-Glass Menu & Rose Tint" width="88%" />
  <br />
  <sub><em>Real 8-second capture — magnetic hover, capped-pill <code>‹</code>/<code>›</code> scrolling across 9 items, <code>BETA</code> liquid-glass menu, and live Rose color tint</em></sub>
</p>

<p align="center">
  <img src="docs/preview-bottom.png" alt="PrismDeck Bottom Horizontal Liquid-Glass Dock (Aurora Theme)" width="88%" />
  <br />
  <sub><em>Horizontal bottom dock — real GLSL 330 Aurora liquid-glass refraction over a dark studio grid</em></sub>
</p>

<table>
  <tr>
    <td align="center" width="66%">
      <img src="docs/preview-menu.png" alt="PrismDeck Liquid-Glass Right-Click Dock Menu" width="100%" />
      <br />
      <sub><em>Theme-matched right-click menu with 1-click Glass Color swatches, Edge selector & Hotkey recorder</em></sub>
    </td>
    <td align="center" width="34%">
      <img src="docs/preview-side.png" alt="PrismDeck Auto-Morphed Left Vertical Column (Violet Theme)" width="100%" />
      <br />
      <sub><em>Vertical side-column morph (Violet theme)</em></sub>
    </td>
  </tr>
</table>

---

## Highlights

- **Next-Gen Liquid Glass Optics (`src/liquid_glass.rs`):** Custom GLSL 330 core rounded-box SDF shader with convex bevel lens bending, 13-tap dual-ring Gaussian frosted blur, edge-only chromatic prism dispersion, `1.44×` vibrancy boost, etched-glass micro-roughness, inner caustic lip, cursor-tilted Fresnel specular rim, and launch shockwave ripples.
- **Live Underlying-Tab Blur:** Even with **`Appear in Live Streams`** (`WDA_NONE`) enabled, PrismDeck uses `PrintWindow(PW_RENDERFULLCONTENT)` on the app/tab directly behind the pill so switching browser tabs updates the blurred glass live with zero flicker or self-mirroring. Toggle it off for cropped `4fps` `BitBlt` blur (`WDA_EXCLUDEFROMCAPTURE`).
- **Customizable Glass Color Themes & Animated Menus:** Right-click the dock for 1-click glowing swatches (**`Auto`**, **`Aurora`** live iridescent shift, **`Cyan`**, **`Violet`**, **`Rose`**, **`Mint`**, **`Gold`**, **`Frost`**) plus **`Glass Style & Blur...`** (`Custom` hue slider, tint, frost). Menus inherit your active theme with smooth slide/fade open & close animations.
- **True `~0%` Idle GPU (`SW_HIDE`):** Once faded out, PrismDeck truly calls `ShowWindow(SW_HIDE)` to unmap its transparent OpenGL swapchain from Windows DWM — and the dedicated Win32 shell thread restores `ShowWindow(SW_SHOW)` immediately on `Alt + G` or tray click.
- **Customizable Global Hotkey Recorder:** Rebind `Alt + G` to any `Ctrl`/`Alt`/`Shift` + key combo (or `F1`–`F12`) directly from the dock menu (`Hotkey: ... → Rebind`) — avoids conflicts with NVIDIA Overlay (`Alt + Z`), AMD Adrenalin (`Alt + R`), or Discord.
- **One-Click Per-Game Audio Mute (`IAudioSessionManager2`):** Mute or unmute strictly the running game's PID from the **Now Playing** HUD strip without affecting Discord, music, or browsers.
- **Companion Launcher Sweeper:** Optional per-game **`Auto-close Launcher...`** toggle (`Options`) that cleanly closes lingering storefront launchers (`epicgameslauncher.exe`, `eadesktop.exe`, `upc.exe`, etc.) **15 seconds** after the game exits — even while PrismDeck is hidden.
- **Expanded PC Game Scanner + Review Picker (`src/scanner.rs`):** Asynchronously scans **Steam**, **Epic Games**, **GOG Galaxy**, **Ubisoft Connect**, **Battle.net**, **Xbox / PC Game Pass**, **Riot Client**, Desktop/Start Menu shortcuts (`.lnk`/`.url`), and game folders across all fixed drives. **Never auto-adds blindly** — opens a filterable glass review panel where you check only the games you want.
- **Raycast-Style Instant Type-to-Launch & `1`–`9`:** Open with `Alt + G` and start typing — press **`Enter`** to launch the top match immediately, or tap `1`–`9` while search is empty.
- **Custom Icon Override & Capped-Pill Scrolling:** Pick any `.png`, `.ico`, `.bmp`, or `.exe` in `Options → Custom Icon...` (with automatic aura color resampling and `Reset Icon`). The dock stays capped at a sleek compact size (`580px` horizontal / `520px` vertical) no matter how big your library gets — scroll smoothly with the mouse wheel or clickable `‹` / `›` chevrons and a hairline progress thumb.
- **Clean Portable Folder:** Keeps `games.json` / `games.json.bak` beside `PrismDeck.exe` and stores the rebuildable icon cache cleanly under **`%LOCALAPPDATA%\PrismDeck\icon_cache`** (with automatic one-time migration).
- **Extras:** Adaptive Icon-Color Aura, Vector Prism Star Roulette (`Surprise Me`), Golden Playtime Crown, Active-Session **Now Playing** HUD with live timer & two-click **Force Kill**, Genre Tags filter bar, per-game **Run as Admin** / **High CPU** / **Save Folder**, reliable `Open Install Folder` (`raw_arg` `/select,"..."` + URI fallback), manual **`Check for Updates...`** (zero background network calls), single-instance guard, system tray icon, and **`Start with Windows`**.

---

## Controls

| Action | Input |
| --- | --- |
| Toggle Dock Open / Closed | `Alt + G` *(customizable)* or left-click system tray icon |
| Hide Dock / Close Menu / Cancel Roulette | `Esc` |
| Type-to-Launch Search | Start typing while dock is open → `Enter` to launch |
| Instant Launch Visible Game | `1` – `9` while search is empty |
| Scroll Large Libraries | Mouse wheel over dock or click `‹` / `›` chevrons |
| Launch Game / Launcher | Left-click icon |
| Rename Hovered Icon | `F2` or right-click → `Rename Icon...` |
| Toggle / Close Context Menu | Right-click same icon or dock background again |
| Add `.exe` / `.lnk` / `.url` | Drag onto dock, click `+`, or right-click → `Add Game / Launcher...` |
| Reposition / Morph Edge | Right-click drag pill background (Left / Bottom / Right) |
| Re-Center at Bottom | Double-click empty pill background or `Bottom` chip |

---

## Installation

### Download (Recommended)
Grab **`PrismDeck.exe`** from the [latest GitHub Release](https://github.com/iv0rtexx/PrismDeck/releases/latest) — built cleanly on `windows-latest` MSVC with embedded icon and `VERSIONINFO`.

### Scoop (Manifest Included)
```powershell
scoop install https://raw.githubusercontent.com/iv0rtexx/PrismDeck/main/scoop/prismdeck.json
```

### Build from Source (MSVC)
```powershell
cargo build --release
```
Output: `target\release\prismdeck.exe` (rename to `PrismDeck.exe`).

---

## Security & VirusTotal Verification

PrismDeck is **100% local, offline, and open source** — zero network requests, zero telemetry, zero webviews. Every release is compiled cleanly from this repository by GitHub Actions (`windows-latest` MSVC) with an automatically generated **`SHA256SUMS.txt`** and checksum embedded right in the Release notes.

| Version | Compiler | VirusTotal Result | Details |
| --- | --- | --- | --- |
| **`v1.3.0-beta.2`** | GitHub Actions MSVC | **[`2/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/e702f0d5c5353551760267e5ae6ef27c5416725cb5cfde1b26f6bfbd8a390d31)** | **Microsoft Defender: Clean** · **CrowdStrike: Clean** · **Bkav Pro: Clean** · Tags: `peexe`, `64bits` only · Native `rc.exe` 9-size icon + `VERSIONINFO` *(2 heuristics: Elastic moderate, SecureAge)* |
| **`v1.2.2`** | GitHub Actions MSVC | [`2/70` (Verified 2026-12-29)](https://www.virustotal.com/gui/file/eafe11f3c1b89625c18972570f3f0aab66ea0e5f8d48152d22297aa13d8d3050) | Microsoft Defender: Clean · CrowdStrike: Clean · Tags: `peexe`, `64bits` |

Verify any download locally in PowerShell:
```powershell
Get-FileHash .\PrismDeck.exe -Algorithm SHA256
```

*(Note: Unsigned native Windows binaries that register global hotkeys, capture screen backdrops for glass refraction, track child processes, and manage startup entries can occasionally trigger heuristic false positives on smaller AV engines. You can always inspect every line of Rust and compile it yourself.)*

---

## Repository Structure

```text
.
├── .github/workflows/release.yml   # Automated Windows MSVC build, SHA-256 & release notes
├── assets/                         # Logo, banner, multi-size Windows icon (.ico)
├── docs/                           # Real preview screenshots & capture guide
├── scoop/prismdeck.json            # Ready-to-use Scoop manifest
├── src/
│   ├── main.rs                     # UI, springs, SW_HIDE, edge morph, menus, HUD, scroll
│   ├── liquid_glass.rs             # GLSL 330 core SDF liquid-glass shader + BitBlt/PrintWindow
│   ├── scanner.rs                  # Offline Steam, Epic, GOG, Ubisoft, Battle.net, Xbox scanner
│   ├── storage.rs                  # Portable games.json + .bak & %LOCALAPPDATA% icon cache
│   ├── icons.rs                    # High-res icon extraction, custom override & color sampler
│   └── win_utils.rs                # Hotkey rebind, tray, Jobs, audio mute, dialogs, Explorer
├── build.rs                        # Embeds prismdeck.ico & VERSIONINFO on Windows builds
├── Cargo.toml
├── CHANGELOG.md
├── LICENSE
└── README.md
```

## License

[MIT](LICENSE)
