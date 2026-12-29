<p align="center">
  <img src="assets/prismdeck-banner.png" alt="PrismDeck — Native Liquid-Glass Game Dock for Windows" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/iv0rtexx/PrismDeck/release.yml?style=flat-square&label=Windows%20Build" alt="Build Status" /></a>
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><img src="https://img.shields.io/github/v/release/iv0rtexx/PrismDeck?style=flat-square&color=38BDF8" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4?style=flat-square" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square" alt="Built with Rust" />
  <img src="https://img.shields.io/badge/GPU%20shader-GLSL%20330-A855F7?style=flat-square" alt="GLSL 330" />
  <img src="https://img.shields.io/badge/license-MIT-22C55E?style=flat-square" alt="MIT License" />
</p>

<p align="center">
  <a href="https://github.com/iv0rtexx/PrismDeck/releases/latest"><strong>Download PrismDeck.exe</strong></a> ·
  <a href="#highlights">Features</a> ·
  <a href="#controls">Controls</a> ·
  <a href="#building-from-source">Build</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

**PrismDeck** is a lightweight, zero-webview native Windows 10/11 liquid-glass dock launcher written in pure Rust — dedicated strictly to **video games and game launchers**.

It combines a flicker-free transparent OpenGL overlay (`eframe`/`egui` + `glow`) with a custom **GLSL 330 core SDF liquid-glass refraction shader**, `~0%` idle GPU/CPU usage, single-instance protection, portable JSON storage, and deep Win32 integration.

---

## Preview

> Add captures to `docs/` — see [docs/PREVIEW_GUIDE.md](docs/PREVIEW_GUIDE.md).
>
> - `docs/preview-bottom.png` — Horizontal liquid-glass dock above the Windows taskbar
> - `docs/preview-side.png` — Auto-morphed vertical column on the Left / Right edge
> - `docs/preview-roulette.gif` — Adaptive Prism Aura + Prism Star Game Roulette

---

## Highlights

  - **Next-Gen Liquid Glass 2.1 Optics (`src/liquid_glass.rs`):** Custom GLSL 330 core rounded-box SDF shader with convex bevel lens bending, 25-tap dual-ring Gaussian frosted blur, edge-only chromatic prism dispersion, `1.44×` vibrancy boost, etched-glass micro-roughness, inner caustic lip, cursor-tilted Fresnel specular rim, and launch shockwave ripples.
  - **Live Underlying-Tab Blur:** Even with `Appear in Live Streams` (`WDA_NONE`) enabled, PrismDeck uses `PrintWindow(PW_RENDERFULLCONTENT)` on the app/tab directly behind the pill so switching browser tabs or scrolling updates the blurred glass live with zero flicker or self-mirroring. Toggle it off for continuous `30fps` `BitBlt` blur (`WDA_EXCLUDEFROMCAPTURE`).
  - **Customizable Glass Color Themes:** Right-click the dock for 1-click glowing color swatches (**`Auto`**, **`Aurora`** live iridescent shift, **`Cyan`**, **`Violet`**, **`Rose`**, **`Mint`**, **`Gold`**, **`Frost`** light glass) plus **`Glass Style & Blur...`** with a **Custom Hue** slider, **Color Tint**, and **Blur Frost** intensity.
  - **Raycast-Style Instant Type-to-Launch:** Open with `Alt + G` and just start typing — a frosted command bar filters your games in real time; hit **`Enter`** to launch the top match immediately (`Backspace` edits, `Esc` clears).
  - **Customizable Global Hotkey Recorder:** Rebind `Alt + G` to any `Ctrl`/`Alt`/`Shift` + key combo (or `F1`–`F12`) directly from the dock menu (`Hotkey: ... → Rebind`) — avoids conflicts with NVIDIA Overlay (`Alt + Z`), AMD Adrenalin (`Alt + R`), or Discord. Saved in `games.json` and re-registered live.
  - **One-Click Per-Game Audio Mute (`IAudioSessionManager2`):** Mute or unmute strictly the running game's PID from the **Now Playing** HUD strip without affecting Discord, music, or browsers.
  - **Companion Launcher Sweeper:** Optional per-game **`Auto-close Launcher...`** toggle (`Options`) that cleanly closes lingering storefront launchers (`epicgameslauncher.exe`, `eadesktop.exe`, `upc.exe`, etc.) **15 seconds** after the game exits.
  - **Expanded PC Game Scanner + Review Picker (`src/scanner.rs`):** Right-click the dock → **`Scan PC for Games...`** to asynchronously scan **Steam** (`libraryfolders.vdf` / `appmanifest_*.acf`), **Epic Games** (`.item`), **GOG Galaxy**, **Ubisoft Connect**, **Battle.net**, **Xbox / PC Game Pass** (`MicrosoftGame.Config`), **Riot Client**, Desktop/Start Menu shortcuts (`.lnk`/`.url`), and game folders across all fixed drives. **Never auto-adds blindly** — opens a filterable review panel where you check only the games you want to import.
  - **Custom Icon Override & Smooth Scroll Overflow:** Pick any `.png`, `.ico`, `.bmp`, or `.exe` in `Options → Custom Icon...` (with automatic aura color resampling and `Reset Icon`). Libraries with 20+ games scroll smoothly inside the pill with the mouse wheel.
- **Event-Driven `~0%` Idle GPU:** Repaints only during active animations or pointer interaction. When closed, capture and cursor polling halt completely.
- **Toggle-Only, Zero Clutter:** Summon or dismiss cleanly with **`Alt + G`**, **`Esc`**, or a left-click on the system tray icon — no hover-to-open popups or floating ambient dots.
- **Automatic Side-Column Morphing:** Right-click drag PrismDeck near the **Left** or **Right** edge of any monitor (or pick a side in the dock menu) to morph smoothly into a vertical column pill. Tooltips, divider, and menus automatically adapt **inward**.
- **Stream-Friendly by Default:** `Appear in Live Streams` (`WDA_NONE`) is enabled by default so PrismDeck shows cleanly in OBS, Discord, Twitch, and screenshots (captures a clean desktop snapshot right before opening to avoid self-mirroring). Toggle it off for `WDA_EXCLUDEFROMCAPTURE` + continuous live backdrop capture.
- **Games | Launchers Split:** Auto-categorizes Steam, Epic Games, Riot, Battle.net, GOG Galaxy, Ubisoft Connect, EA App, Playnite, Heroic, Prism, etc., with a `1px` glass filament divider.
- **Drag-and-Drop + Native File Picker:** Add `.exe`, `.lnk` (`IShellLinkW`), or `.url` (INI) files by dragging onto the dock, clicking **`+`**, or choosing **`Add Game / Launcher...`** (`GetOpenFileNameW`).
- **Playtime & Backup-Safe Storage:** Win32 Job Objects (`CreateJobObjectW`) + optional `Tracked Process (.exe)` override (`CreateToolhelp32Snapshot`), 60s auto-save, exit flush, and atomic `games.json.bak` recovery.
- **Standout Extras:**
  - **Adaptive Icon-Color Aura:** Hovering any icon smoothly shifts the entire liquid-glass rim to that game's dominant color.
  - **Instant `1`–`9` Quick Launch:** While PrismDeck is open, tap `1`–`9` to launch the matching visible game immediately.
  - **Vector Prism Star Roulette (`Surprise Me`):** Spins through your visible games with a decelerating prism flash and shockwave ripple.
  - **Active-Session "Now Playing" HUD:** Shows live elapsed session timer (`MM:SS` / `H:MM:SS`) and a two-click **Force Kill** button for frozen games.
  - **Golden Playtime Crown:** Your #1 most-played game wears a golden diamond crest.
  - **Quick Genre Tags:** Optional per-game tags reveal a minimal filter bar only when used.
  - **Per-Game Power Options:** **Run as Admin** (`runas`), **High CPU Priority** (`HIGH_PRIORITY_CLASS`), and **Save / Config Folder** shortcut with a native Windows folder browser (`SHBrowseForFolderW`).
  - **Clean Right-Click Menus:** Flat hover-highlight rows, shortcut hints, collapsible **`Options`** section, compact library stats, **`Resume [Last Game]`**, and **right-click-again-to-close**.
  - **Manual `Check for Updates...`:** 100% offline link in both the system tray menu and dock menu that opens the latest GitHub Releases page in your browser — zero background HTTP requests.
  - **Single-Instance Guard:** Launching `PrismDeck.exe` again quietly wakes/toggles the existing instance instead of creating duplicate tray icons.
  - **Brand Icon & Startup:** Embedded custom prism logo in the window, system tray, and MSVC `.exe` resources (`build.rs`), plus **`Start with Windows`** (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\PrismDeck`).

---

## Controls

| Action | Input |
| --- | --- |
| Toggle Dock Open / Closed | `Alt + G` (global) or left-click system tray icon |
| Hide Dock / Cancel Roulette | `Esc` |
| Type-to-Launch Search | Start typing while dock is open → `Enter` to launch |
| Instant Launch Visible Game | `1` – `9` while search is empty |
| Launch Game / Launcher | Left-click icon |
| Rename Hovered Icon | `F2` or right-click → `Rename Icon...` |
| Toggle / Close Context Menu | Right-click same icon or dock background again |
| Add `.exe` / `.lnk` / `.url` | Drag onto dock, click `+`, or right-click → `Add Game / Launcher...` |
| Reposition / Morph Edge | Right-click drag pill background (Left / Bottom / Right) |
| Re-Center at Bottom | Double-click empty pill background or `Dock Edge → Bottom` |

---

## Building from Source

### Scoop (Manifest Included)
Install directly from the manifest in [`scoop/prismdeck.json`](scoop/prismdeck.json):
```powershell
scoop install https://raw.githubusercontent.com/iv0rtexx/PrismDeck/main/scoop/prismdeck.json
```

### Standard Windows (MSVC)
```powershell
cargo build --release
```
Output: `target\release\prismdeck.exe` (rename to `PrismDeck.exe`). Includes embedded `assets\prismdeck.ico` and Windows version metadata via `build.rs`.

### Windows GNU (`x86_64-pc-windows-gnu` without `as.exe`)
`Cargo.lock` pins `parking_lot = 0.12.3`, `parking_lot_core = 0.9.10`, `libloading = 0.8.6`, `arboard = 3.4.1`, and `webbrowser = 1.0.3` to avoid `raw-dylib`/`dlltool`. Supply `libshlwapi.a`:
```powershell
$env:RUSTFLAGS = "-L native=path\to\gnu-libs"
cargo build --release
```

### GitHub Releases (CI)
Push a tag like `v1.0.0` to trigger [`.github/workflows/release.yml`](.github/workflows/release.yml), which builds on `windows-latest` (MSVC), uploads the artifact, and publishes a GitHub Release with `PrismDeck.exe`.

---

## Repository Structure

```text
.
├── .github/workflows/release.yml   # Automated Windows MSVC build & release
├── assets/
│   ├── prismdeck.ico               # Multi-size Windows icon (16..256)
│   ├── prismdeck-logo.png          # 256×256 brand emblem
│   └── prismdeck-banner.png        # 1200×360 README hero banner
├── docs/PREVIEW_GUIDE.md           # Screenshot / GIF instructions
├── src/
│   ├── main.rs                     # UI, springs, edge morph, HUD, tags, search, roulette, menus
│   ├── liquid_glass.rs             # GLSL 330 core Liquid Glass 2.0 SDF refraction shader + BitBlt
│   ├── scanner.rs                  # Offline Steam VDF/ACF & Epic manifest auto-import scanner
│   ├── storage.rs                  # Portable games.json + .bak recovery & formatters
│   ├── icons.rs                    # High-res icon extraction (alpha + mask) & color sampler
│   └── win_utils.rs                # Single-instance mutex, tray, hotkey, Jobs, dialogs, registry
├── build.rs                        # Embeds prismdeck.ico & VERSIONINFO on Windows builds
├── Cargo.toml
├── CHANGELOG.md
├── LICENSE
└── README.md
```

## Security & Verification

PrismDeck is **100% local, offline, and open source** — you can audit every line of Rust or compile it yourself from source. It makes zero network requests, collects no telemetry, keeps `games.json` / `games.json.bak` beside the executable, and stores its rebuildable icon cache cleanly under `%LOCALAPPDATA%\PrismDeck\icon_cache`.

To verify a downloaded `PrismDeck.exe`:

```powershell
Get-FileHash .\PrismDeck.exe -Algorithm SHA256
```

- **Current `v1.2.0` GitHub Release (MSVC) SHA-256:** `49af11ed2a29728cd4e2aec30350e6dd7c8f626bbd1d9fa14e60da8771cc5ce1`
- **VirusTotal Lookup (MSVC release):** https://www.virustotal.com/gui/file/49af11ed2a29728cd4e2aec30350e6dd7c8f626bbd1d9fa14e60da8771cc5ce1

*(Note: Unsigned Rust binaries that register global hotkeys, capture screen backdrops for glass refraction, track child processes, and manage startup entries can occasionally trigger heuristic false positives in some AV engines. You can always audit the source and run `cargo build --release` yourself.)*

## License

[MIT](LICENSE)
