# Changelog

All notable changes to **PrismDeck** are documented in this file.

## [Unreleased]

## [1.5.0-beta.1] - 2027-01-01 (`1.5-beta`)

### Added
- **Independent Native Win32 + DirectComposition Notch (`src/notch_native/`):** Dedicated OS thread running Direct3D 11 + Direct2D + DirectWrite + DirectComposition — zero black box in screenshots (`Win+Shift+S`, OBS, ShareX), full 180 Hz smoothness even when the dock is hidden, and automatic hide during games.
- **Notch Studio & Moving Liquid Colors (`src/notch_native/render.rs`, `src/storage.rs`):** 12 themes (`Prism`, `Carbon`, `Emerald`, `Rose`, `Amber`, `Violet`, `Pearl`, `Aurora`, `Ocean`, `Sakura`, `Cyber`, `Custom` rainbow picker), dual-tone flowing swatches, **`Color Flow: Still | Drift | Vivid`**, **`Glass: Sheer | Frosted | Solid`**, **`Open mode: Hover | Click`**, and right-click toggle to a sleek liquid-glass thin strip.
- **Side-by-Side Music + Auto-Synced Lyrics & Audio Switcher (`src/notch_native/`, `src/hub_engine.rs`):** Compact wide layout with album art, seek bar, multi-session audio switcher (`< 1/2 >`), Lyrics toggle, and smooth monotonic LRCLIB sync supporting Arabic RTL & English.
- **5-Second Auto-Dismiss Notifications + History Panel + Real App Icons (`src/notch_native/notifications.rs`):** Strict 5.0s toast countdown bar tucked cleanly inside the rounded glass edge, unread badge bell button, scrollable 40-item history panel, click-to-open source app, and async WinRT/Win32 real app icon extraction.
- **Live Discord Voice RPC & Moderation Menu (`src/discord_voice.rs`, `src/notch_native/`):** Channel members with dual sonar speaking rings, Mute/Deafen/Leave controls, last-joined channel rejoin, and right-click moderation menu (Local Mute, Server Mute/Deafen, Move, Disconnect, Kick with optional bot token).
- **Flush Theme-Matched Liquid Glass Ambient Edge Pill (`src/ui/dock.rs`, `src/capture.rs`, `src/app.rs`):** Real GLSL 330 SDF liquid glass shader matching your active dock theme, **`Flush` (`0px` edge gap) | `Floating`**, **`Show: Always | Music | On Hover`**, **`Reveal: Center Only | Full Edge`**, and adjustable **`Trigger Width` slider (`80–1200 px`, default `184 px`)**.
- **5 Animated Flowing Dock Glass Themes (`src/liquid_glass.rs`, `src/ui/settings.rs`):** Added **Nebula**, **Sunset**, **Ocean**, and **Sakura** alongside **Aurora** under **`Moving Flow (Animated)`** (automatically clearing stale static hex overrides so moving colors appear immediately).
- **Complete Settings Menu Remaster & Search Cards (`src/ui/settings.rs`, `src/ui/menus.rs`):** Calm obsidian surfaces, uniform icons, animated toggles/sidebar indicators, full Settings cards directly in Search results, toned smoked silver-blue light themes (`Frost`, `Cloud`, `Daylight`, Notch `Pearl`), and automatic Windows Run-key startup path sync (`sync_autostart_path_if_enabled`).

### Fixed
- Eliminated Windows "Not Responding" ghost stalls by offloading `poll_call_status`, `read_clipboard_preview` (`450ms` throttled), `scan_local_clips`, `lookup_app_icon_pbgra` (with negative cache), and mic/output toggles off the Notch Win32 message-pump thread.
- Fixed async toast/history `icon_key` freezing to `0` before background icon extraction completed.
- Fixed Settings `egui` `RwLock` self-deadlock (`has_focus()` moved outside `data_mut`).
- Fixed pixelated dock rounded end caps (removed `CornerRadius::ZERO` overflow bands, feathered outer specular rim with `fwidth(d)` AA) and tightened scroll clip padding with frosted floating chevron capsules.
- Fixed `opacity` spring snapping early at `0.15` (`spring_step_norm` with `0.004` epsilon) and added smooth fade-in/fade-out on the Ambient Edge Pill.
- Fixed `FullyHidden` mode falling back to full-screen bottom edge trigger when `Center Only` was selected.
- Zero compiler warnings (`-D warnings` clean across all 43 source files).

## [1.4.0-beta.4] - 2026-12-30

### Added
- **Beat Light Color Picker (`src/storage.rs`, `src/liquid_glass.rs`, `src/ui/dock.rs`, `src/ui/settings.rs`):** Choose between **Prism**, **Cyber**, **Sunset**, **Emerald**, **Ice**, or **Custom** (`#RRGGBB` + live swatch) for Music-Reactive Light on both the main dock and Ambient Edge Pill (EN + AR).
- **Beat Sensitivity Slider & Upgraded Onset/Flux Detector (`src/audio_react.rs`, `src/storage.rs`, `src/ui/settings.rs`):** Added **Beat Sensitivity** (`30%–300%`, default `125%`) and raised **Reactive Intensity** headroom (`20%–250%`, default `100%`). Replaced the static threshold with a dual-window envelope + positive flux detector so quiet tracks and compressed streaming music trigger crisp beats.
- **Always-On Game & Heavy-GPU Auto-Hide for Ambient Edge Pill (`src/win_utils.rs`, `src/capture.rs`, `src/app.rs`):** Ambient Edge Pill now automatically drops to literal `SW_HIDE` (`0.00%` GPU / `0.00%` CPU) during exclusive fullscreen, borderless fullscreen, foreground tracked games (even windowed), OR heavy 3D GPU load (`>= 65%`), and restores automatically when you Alt-Tab out, close the game, or GPU load drops (`<= 45%`). Added a clear GPU usage note under **Ambient Pill** in **Settings → Display**.

### Changed
- **Stationary Aesthetic Beat Effects (`src/liquid_glass.rs`, `src/ui/dock.rs`):** Removed distracting dock resizing and icon jumping completely. Main dock uses a **Split-Comet Liquid Filament** shooting smoothly outward from center along the curved glass lips; Ambient Edge Pill is redesigned as a **cool-black smoked obsidian capsule** (`136×10`) with an **Aurora Heartbeat** twin-comet optical core and center flare (keeping the full smooth HWND to avoid resize lag, while skipping the wasted GLSL pass inside the pill).

### Fixed
- **Blue Rectangle Corners Behind Overflowing Dock (`src/ui/dock.rs`):** Replaced `CornerRadius::ZERO` blue-tinted horizontal/vertical scroll-overflow fade strips with exact rounded-corner chord slices (`pill_corner_chord_inset`) in dark obsidian.
- **Winstep Nexus Read-Only Importer (`src/win_utils.rs`, `src/nexus_import.rs`, `src/app.rs`):** Fixed `ERROR_MORE_DATA (234)` aborting `RegEnumValueW` after `4096` bytes (`read_hkcu_values_typed` up to `256 KB`), added `WorkSHELF` & `NextSTART` roots (depth `6`), flat indexed sibling keys, `REG_MULTI_SZ`, bare path/URI values, env-var expansion, `.lnk`/`.url` resolution, a verified `REG_BINARY` fallback, narrowed `"prismdeck"` / `"arg"` false-positive filters, and added `%LOCALAPPDATA%\PrismDeck\nexus_import.log` diagnostics.

## [1.4.0-beta.3] - 2026-12-30

### Added
- **Stereo Music-Reactive Prism Light (`src/audio_react.rs`, `src/liquid_glass.rs`, `src/ui/dock.rs`, `src/ui/settings.rs`):** Zero-crate pure Win32 `IAudioMeterInformation` stereo L/R peak meter with adaptive auto-gain, beat transient detector, and silence auto-sleep (~5.5 Hz idle / ~33 Hz active; zero loopback recording or microphone prompts). Drives a subtle stereo-balanced liquid prism rim wave and kick-beat bloom across the glass dock (with toggle + `20%–150%` intensity slider in Settings → Appearance, EN + AR).
- **Ambient Edge Pill Hide Mode (`src/app.rs`, `src/capture.rs`, `src/ui/dock.rs`, `src/ui/settings.rs`, `src/storage.rs`):** When **Ambient Edge Auto-Hide** is enabled, the dock now rests cleanly as a slim, frosted, music-reactive glass handle pill at the tip of the anchored screen edge (`Bottom`, `Left`, or `Right`) — automatically switching to full `SW_HIDE` during fullscreen games when suppression is enabled, or permanently when **Fully Hidden** is selected under **Settings → Display → Auto-Hide & Edge Reveal**.

### Performance
- **60–84% GPU & ~55% CPU Reduction While Moving / Scrolling (`src/liquid_glass.rs`, `src/capture.rs`, `src/app.rs`):**
  - **2-Tier Cached Separable Blur FBO:** Replaced per-frame 13-tap trig Vogel disc blur + dispersion with half-res + quarter-res cached bilinear Gaussian FBOs rebuilt only when the backdrop changes (`1–2` texture fetches/pixel on hover/scroll frames instead of `15` fetches + ~`40` trig/exp ops; safe fallback when FBOs unavailable).
  - **64-bit Content-Hash Frame Deduplication:** Fast sampled FNV-1a fingerprint skips redundant GPU texture uploads, blur passes, and wakeups when desktop pixels are unchanged, plus relaxed unchanged `PrintWindow` fallback from `1.0s` → `3.0s`.
  - **Cross-Refresh 60 FPS Frame Pacer (`30 FPS` Eco):** Prevents `eframe 0.31` / `winit` on `120–240 Hz` monitors from locking continuous hover sweeps to full refresh (measured `180 FPS` → `60 FPS` on RX 580 @ 180 Hz; `13.5%` → `4.2%` GPU, `6.0%` → `2.4%` CPU) while keeping clicks, keys, dragging, and `SW_HIDE` unthrottled.

### Fixed
- **Epic Games Launcher v2 (`com.epicgames.eglv2`) & EA Scanner Fixes (`src/scanner.rs`, `src/storage.rs`):**
  - Added full Epic v2 support (`HKCU\...\Uninstall\*` `?action=uninstall` → `?action=launch`, `%LOCALAPPDATA%\com.epicgames.eglv2\installations.jsonl`, `HKCU` `AppDataPath`), fixing missing **Fortnite** and **Rocket League®** detections.
  - Expanded `scan_ea_games` across `Electronic Arts` keys, `Uninstall` publisher entries, and `X:\EA Games` / `Program Files\EA Games`, and added `Epic Games` / `EA Games` / Ubisoft game folders to `GAME_CONTAINERS`.
  - Added direct registry/default-path launcher discovery inside **Scan for Apps** for **EA App**, **Epic Games Launcher**, **Steam**, **Ubisoft Connect**, **Battle.net**, **GOG Galaxy**, **Riot Client**, and **Rockstar Games Launcher**; recognized `ealauncher` and `ea desktop` as `Launcher`; allowed Squirrel `Update.exe --processStart ...` shortcuts; bumped Start Menu scan depth `3 → 4`.
- **Side-Edge Data Strip Oversizing (`src/ui/hud.rs`):** Split `prismdeck_aux_strip` `egui::Area` IDs per edge (`bottom`/`left`/`right`) and switched both outer and tile containers to `ui.horizontal` / `ui.vertical` so switching between `Bottom` and `Left`/`Right` never leaks cached dimensions.

## [1.4.0-beta.2] - 2026-12-30

### Added
- **Zero-Idle Glass Tiles (`src/tiles.rs`, `src/ui/hud.rs`, `src/ui/settings.rs`):** Pure Win32 `Clock & Date` (enabled by default) plus opt-in `CPU %`, `RAM %`, `GPU %`, and `Network Up/Down` pills integrated directly into the floating Liquid Glass strip, sampled strictly while the dock is visible (`0.00%` polling when hidden).
- **Universal Running App Indicators, Live Windows DWM Hover Previews & Click-to-Focus (`src/dwm_preview.rs`, `src/ui/dock.rs`, `src/app.rs`):** 3-tier process-identity matcher tracking standard `.exe` apps, auto-updating Electron/Squirrel apps (e.g. Discord `phoenix-2.0` / `app-*`), Microsoft Store `WindowsApps` execution aliases, and UWP `ApplicationFrameHost` apps — displaying green running bars, hardware-composited Windows DWM hover thumbnails, and click-to-focus (with per-entry `allow_multi_instance` opt-out).
- **Auto Game Mode — Eco Glass & Fullscreen Edge-Reveal Guard (`src/app.rs`, `src/liquid_glass.rs`, `src/win_utils.rs`):** Detects fullscreen 3D apps (`SHQueryUserNotificationState`), running pinned games, or heavy GPU workloads (`>70%`) and automatically switches to lightweight Eco Glass while optionally suppressing accidental screen-edge reveals mid-match (`Alt+G` and controller summon remain active).
- **Dock Profiles & Liquid Glass Stacks (`src/storage.rs`, `src/ui/dock.rs`, `src/ui/settings.rs`, `src/ui/menus.rs`):** Lossless profile migration (`Gaming` default), instant loadout switching via Settings / `Ctrl+Alt+Left/Right` / `Ctrl+[/]` / controller `LB`/`RB`, and frosted 2×2 `EntryCategory::Stack` icon groups with floating popovers.
- **5 Curated Dark & Light Themes + Portable Theme Packs (`src/theme_pack.rs`):** Built-in `Obsidian Glass`, `Alabaster Light`, `Cyber Dusk`, `Nordic Slate`, and `Warm Daylight` themes plus strictly validated `<64 KB` `.prismtheme.json` Import, Export, and drag-and-drop onto the dock.
- **Procedural In-Memory Sound Cues (`src/sound_cues.rs`):** Strictly opt-in (off by default) pure-Rust WAV cue synthesis (`Glass`, `Click`, `Chime`) with volume slider and zero external audio files.
- **Offline Installed App Scanner (`src/scanner.rs`, `src/ui/scan_picker.rs`):** Scans Windows Start Menu shortcuts and Uninstall registry keys (strictly filtering uninstallers, runtimes, and helpers) into the Review Picker.
- **Read-Only Playnite Importer (`src/playnite_import.rs`):** Pure-Rust, zero-dependency read-only importer for Playnite 8 (`library\games\*.json`) and Playnite 9/10/11 (`library\games.db` LiteDB BSON), supporting `{InstallDir}` expansion, Steam/Epic/Ubisoft plugin URIs, custom icons from `library\files\`, and playtime carry-over via the Review Picker.
- **Configurable Edge Reveal Delay (`src/storage.rs`, `src/capture.rs`, `src/ui/settings.rs`):** Adjustable `0–1500 ms` hold timer (`50 ms` steps, default `250 ms`) right under Ambient Edge Auto-Hide.

### Improved & Fixed
- **Settings Menu Organization & Readability Overhaul (`src/ui/settings.rs`):** Clear muted uppercase section headers across all 5 tabs, removed top-bar `+N New` / `N Missing` noise (relocated cleanly into **Library → Scan & Auto-Detect**), stronger dark (`~84%`) & light (`~92%`) frosted scrims eliminating background text bleed, uniform `11×11` sidebar icons (`1.4px` stroke), quiet ghost secondary buttons, per-tab scroll positions, Light theme contrast fixes, and connected Arabic (`العربية`) RTL shaping.
- **SDF-Clipped Fluent Acrylic & Zero-Idle Park Fix (`src/liquid_glass.rs`, `src/capture.rs`, `src/win_utils.rs`, `src/app.rs`):** Eliminated rectangular DWM backdrop bleed and edge streaking via `64px` capture padding + `DWMWA_EXTENDED_FRAME_BOUNDS` shadow crop + smooth `[0.002, 0.998]` UV clamping; fixed `eframe 0.31` hidden `ControlFlow::Poll` spin (`hidden_park_stage`) for true `0.000%` CPU / `0.00%` GPU hidden idle.
- **Reliable End Task (Force Kill) & Scroll Animations (`src/win_utils.rs`, `src/ui/dock.rs`):** Fixed Force Kill across verified game subfolders and URI apps with clear feedback; upgraded all 5 `Scroll & Switch Animation` profiles with a live dock preview sweep.
- **Startup & Parsing Robustness (`src/storage.rs`, `src/scanner.rs`, `src/main.rs`):** Fixed UTF-8 BOM parsing in `games.json`, removed startup `known_games_db` CPU spike, and fixed piped stdout panic on `--version` / `--help`.

## [1.4.0-beta.1] - 2026-12-30

### Added
- **Liquid Glass UI Overhaul (`src/ui/menus.rs`, `src/ui/settings.rs`, `src/liquid_glass.rs`, `src/capture.rs`):**
  - Redesigned right-click Context Menu and `Options >` submenu with frosted obsidian Liquid Glass cards, Fresnel rim border, crisp vector icons, hover pills, and shortcut badges.
  - Modern macOS/visionOS Liquid Glass Settings sliders with tabular value pills, full-spectrum HSV rainbow `Hue` track, glossy thumb, and live color-swatch dots inside hex inputs.
  - Real-time non-stale Dock backdrop refresh/invalidation on `SW_SHOW`/`SW_HIDE`/DPI/foreground changes, plus optional Windows 11 DWM Acrylic mode and smearing/clipping-free Settings backdrop.
- **Full Appearance Customization & Selectable Dock Motion (`src/storage.rs`, `src/ui/settings.rs`, `src/ui/dock.rs`, `src/ui/helpers.rs`):**
  - Live-preview controls for icon size/spacing, padding, corner radius, dock edge offset, hover magnification, glass opacity/blur/tint, Fresnel rim glow/thickness, drop shadow, accent, typography, and one-click **Reset to Defaults** with safe DPI clamping.
  - Removed bottom dock scrollbar line in favor of smooth mouse-wheel/drag scrolling with soft edge fades.
  - Added 5 frame-rate-independent **Scroll & Switch Animations** (`Smooth Glide`, `Spring Bounce`, `Wave`, `Carousel`, `Instant`) that settle cleanly to `~0%` idle CPU/GPU.
- **Hybrid Offline Game Scanner (`src/scanner.rs`, `assets/known_games.json`):**
  - Installed-only Steam (`libraryfolders.vdf` + `StateFlags & 4`), Epic Games (`AppDataPath` fallback, `bIsIncompleteInstall == false`, skipping `UE_*`), Riot Games (`Metadata/*.product_settings.yaml` + Riot Uninstall keys, excluding Riot Client), Ubisoft, EA, GOG, Battle.net, and Xbox/Game Pass scanners.
  - Embedded offline `assets/known_games.json` catalog (104 popular PC titles) for standalone games without pulling in regular desktop apps or utilities.
  - Diagnostic `%LOCALAPPDATA%\PrismDeck\scanner.log` and clear "already pinned" review feedback.
- **Configurable Discord Rich Presence (`src/discord_ipc.rs`, `src/sessions.rs`, `src/ui/settings.rs`):** Opt-in (Off by default) 100% local Windows Named Pipe (`\\.\pipe\discord-ipc-0`..`9`) worker thread with customizable Discord Application ID in Settings (validated 17–20 digit Snowflake + **Reset to Default**), exact little-endian framing, `HANDSHAKE`/`SET_ACTIVITY` response reads, clean `activity: null` clear on exit, and `%LOCALAPPDATA%\PrismDeck\discord_rpc.log`.
- **CLI `--help` & `--version` (`src/main.rs`, `src/win_utils.rs`):** Prints version/usage cleanly to parent console (if attached) and exits immediately with zero network, zero disk writes, and zero GUI initialization.
- **Pin Anything (`src/storage.rs`, `src/win_utils.rs`, `src/icons.rs`, `src/ui/settings.rs`, `src/ui/dock.rs`, `src/ui/menus.rs`):** General `EntryCategory` (`Game`, `Launcher`, `App`, `Folder`, `File`, `Url`, `Separator`) with lossless `games.json` migration, Explorer drag-and-drop for folders/files, Settings **+ App / File**, **+ Folder**, and **Paste path or URL** actions, type-appropriate launch behavior (no `runas` on folders/files/URLs), and clean vector fallback icons.
- **Ambient Edge Auto-Hide & Dock Separators (`src/capture.rs`, `src/app.rs`, `src/ui/dock.rs`, `src/ui/helpers.rs`):** Optional edge-hover reveal (`10 Hz` low-frequency cursor check while `SW_HIDE`, zero global hooks, ~0% idle GPU), auto-hide after cursor leaves, glowing drag-reorder drop indicator, and insertable optional-label dock separators.
- **Read-Only Winstep Nexus Importer (`src/nexus_import.rs`):** Detects Winstep Nexus (`HKCU\Software\WinSTEP2000\...`), reads dock items strictly read-only (`KEY_READ`), previews them in the review picker before importing, and reports plainly if Nexus is absent or uses an unreadable binary format.

### Security & Fixes
- **Clean Exit & Least-Privilege Force Kill (`src/win_utils.rs`, `src/app.rs`, `src/ui/hud.rs`, `src/ui/menus.rs`):** Guaranteed zero-zombie PrismDeck exit (signals all workers, removes tray icon, releases mutex), Job-Object-first `Force Kill` with least-privilege `PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION`, and clear elevation error feedback.
- **Release Binary Verification:** `target\release\prismdeck.exe` SHA-256 `b028147b65bb0db072f2eac8d5513470ecbb844a2eca0c35938845f18f881885` (**`0/66` VirusTotal clean**, 38/38 tests passing, 0 compiler/clippy warnings, `RT_MANIFEST` embedded, System32-only `LoadLibraryExW`, zero shell spawns).

## [1.3.0-beta.10] - 2026-12-29

### Added
- **Two-Column Liquid Glass Settings Panel (`src/ui/settings.rs`):** Full GLSL 330 SDF frosted refraction behind a compact 5-tab settings panel (`Appearance`, `Display`, `Controls`, `Library`, `About & Stats`) with instant cross-category search, visual monitor dock-edge selector, custom **Glass Presets** (save/apply/delete), and mirrored Arabic/RTL layout.
- **Detached Floating Liquid Glass Collections Pill (`src/ui/hud.rs`, `src/app.rs`):** Keyboard-revealed (`Tab`, `Shift+Tab`, `Ctrl+1..9`) floating Liquid Glass collection switcher with auto-hide (~2s), hover-to-keep-open, multi-tag collections (`tags`, `manual_tags`), and an inward dock-edge active-filter glow dot.
- **Local Playtime Dashboard & 30-Day Heatmap (`src/ui/hud.rs`):** Top 5 most-played games with accent-tinted progress bars and a 30-day activity heatmap computed strictly locally from `games.json` (`daily_play_secs`).
- **Hold-to-Reorder Icons with Configurable Hold Time (`src/ui/dock.rs`, `src/ui/settings.rs`, `src/storage.rs`):** Hold left-click on any icon (`0.3s–5.0s`, default `2.0s`, editable in Settings → Controls) with a charging progress ring to lift, jiggle siblings, drag-reorder live (with edge auto-scroll), and persist the custom order without launching.
- **Library Quality of Life (`src/storage.rs`, `src/scanner.rs`, `src/ui/dock.rs`, `src/ui/menus.rs`, `src/ui/scan_picker.rs`):** Pin to Front (`pinned`), Game Sort Order (`Custom`, `Recent`, `Most Played`, `A–Z`), Personal Notes (shown in hover tooltips), Smart Multi-Monitor Summon (follows cursor monitor), zero-overhead startup Auto-Detect New Games (`+N` badge + Dismiss to `ignored_detected_paths`), and Broken Path Detector (dimmed icon + amber `!` warning badge).

### Fixed
- **Pass-Through & Pill Scrolling (`src/win_utils.rs`, `src/ui/dock.rs`):** Added `WS_EX_LAYERED` alongside `WS_EX_TRANSPARENT` plus `SetWindowPos(..., SWP_FRAMECHANGED)` in `set_mouse_passthrough()` so mouse scrolling and clicks pass cleanly to underlying apps while the island is open (without re-introducing `WS_EX_APPWINDOW`), and read `raw_scroll_delta` alongside `smooth_scroll_delta` for crisp wheel scrolling inside overflowing pills.

## [1.3.0-beta.9] - 2026-12-29

### Added
- **Ubisoft / URI Game Icon Resolver (`src/icons.rs`, `src/scanner.rs`, `src/ui/menus.rs`):** Added `is_launcher_or_helper_exe()`, `resolve_game_icon_source()`, and `refresh_entry_icon()` (cherry-picked from `feat/prismdeck-upgrades` by `J0EX9`). Resolves real game `.ico` / `.exe` icons for Ubisoft Connect (`uplay://`), Steam (`steam://`), Epic, EA, and `.url` shortcuts instead of falling back to `upc.exe` / launcher helpers. Wired into `scan_steam()`, `scan_ubisoft()`, `walk_shortcuts()`, and the per-game **Reset** icon button.
- **Offline Auto-Categorizer (`src/auto_categorize.rs`, `src/app.rs`, `src/scanner.rs`):** Clean, zero-dependency, 100% offline Steam AppID + curated title/exe + keyword categorizer (cherry-picked from `feat/prismdeck-upgrades` by `J0EX9`, adapted directly to `entry.tag`). Automatically tags newly added or scanned games without overwriting existing tags.
- **Expanded Scanner Helper Filter (`src/scanner.rs`):** Skips `upc.exe`, `ubisoftgamelauncher`, `ubisoftconnect`, `uplay`, `beservice`, `unins000`, `crashreporter`, and `vc_redist`.

### Security
- **System32-Only Dynamic DLL Loading (`src/win_utils.rs`, `src/cover_art.rs`, `src/gamepad.rs`):** Added `load_system_library()` using `LoadLibraryExW(..., LOAD_LIBRARY_SEARCH_SYSTEM32)` and replaced all bare `LoadLibraryW` calls (`winhttp.dll`, `xinput*`, `hid.dll`, `setupapi.dll`, `crypt32.dll`, `shcore.dll`) to prevent DLL sideloading next to portable `PrismDeck.exe`.
- **Icon Cache ID Sanitization (`src/storage.rs`):** Added `sanitize_icon_cache_id()` (ASCII alnum, `-`, `_`, max 64 chars, deterministic FNV-1a fallback) and applied it inside `icon_cache_path()` to prevent path traversal from an externally edited `games.json`.
- **Two-Click `Force Kill` & Generic Sweeper Guard (`src/ui/menus.rs`, `src/sessions.rs`, `src/storage.rs`):** Added two-click confirmation (`Force Kill` -> `Confirm Kill?`) to the entry context menu matching the HUD strip, added `is_safe_sweeper_target()` rejecting generic/system exe names (`launcher.exe`, `explorer.exe`, `steam.exe`, paths) in `SweepCoordinator`, and stopped `guess_companion_launcher()` from suggesting generic `launcher.exe`.
- **Least-Privilege & SHA-Pinned CI (`.github/workflows/release.yml`):** Set top-level `permissions: contents: read`, split tag attestation/publishing into a dedicated `release` job holding `contents: write`, `id-token: write`, and `attestations: write`, and pinned all 7 GitHub Actions to full 40-character commit SHAs.

### Fixed
- **100% Single-Core CPU Spin While Hidden (`src/win_utils.rs`, `src/capture.rs`, `src/gamepad.rs`, `src/app.rs`, `src/ui/menus.rs`):** Fixed the `eframe 0.31.1` `ControlFlow::Poll` spin bug (`egui#5229`) triggered whenever a repaint event fired while `SW_HIDE` was active. Gated every background `ctx.request_repaint()` call (`prismdeck-bg`, `prismdeck-gamepad`, `prismdeck-shell`, `prismdeck-scanner`, and SteamGridDB art fetch) behind `is_window_visible(hwnd)` (with wake actions calling `show_window_after_capture()` first) and guarded same-frame `ctx.request_repaint()` calls in `app.rs` right before `SW_HIDE`.
- **Direct `WS_EX_TRANSPARENT` Passthrough & Tool-Window Style (`src/win_utils.rs`, `src/app.rs`):** Added `set_mouse_passthrough()` and `ensure_tool_window_exstyle()` to toggle click-through directly on the `HWND` without `winit-0.30` (`window_state.rs:274`) rebuilding `GWL_EXSTYLE` with `WS_EX_APPWINDOW`.

### Intentionally Excluded from `feat/prismdeck-upgrades`
- Skipped `Win-Key Lock (In-Game)` (`SetWindowsHookExW(WH_KEYBOARD_LL)`) and `Pre-Launch / Post-Exit Command` (hidden `cmd.exe /C`) to preserve clean VirusTotal `0/70` and Rustyard safety posture.
- Skipped `zip = 2.2` backup crate (keeps `Cargo.lock` unchanged at the 38 audited crates), placeholder Discord IPC client ID, and `OpenProcess`/`AppCompatFlags`/`prismdeck://` registry writes.

## [1.3.0-beta.8] - 2026-12-29

### Added
- **Build-Provenance Attestation (`.github/workflows/release.yml`):** Added `actions/attest-build-provenance@v2` (with `id-token: write` & `attestations: write`) on version tags for `dist/PrismDeck.exe` and `dist/SHA256SUMS.txt`.
- **Security Policy (`SECURITY.md`):** Documented supported versions, vulnerability/false-positive reporting instructions, offline-by-default model, and DPAPI key storage.

### Fixed
- **Mojibake Title Repair (`src/storage.rs`):** Added `repair_mojibake()` on `games.json` / `.bak` load to automatically fix double-encoded UTF-8 titles (e.g. `Rocket LeagueÂ®` -> `Rocket League®`, `PokÃ©mon` -> `Pokémon`) while leaving Arabic and clean UTF-8 titles untouched. Covered by unit test `repairs_mojibake_without_corrupting_arabic_or_clean_utf8`.
- **Vertical Dock Overflow Fade Mask (`src/ui/dock.rs`):** Added a 10-band soft alpha fade mask at overflowing top/bottom edges of vertical docks when a menu hides scroll chevrons, replacing the hard bottom clip.

## [1.3.0-beta.7] - 2026-12-29

### Added
- **Multi-Controller Support (`src/gamepad.rs`, `src/win_utils.rs::hid_gamepad`):** Added zero-dependency dynamic Windows HID support (`hid.dll` + `setupapi.dll` + overlapped `ReadFile`) alongside XInput: Xbox (`LB/RB/View/Menu/A/B/X/Y`), Sony DualShock 4 (USB `0x01` / BT `0x11`) & DualSense / Edge (USB `0x01` / BT `0x31`), Nintendo Switch Pro (`0x30` / BT `0x3F`, positional `B=Confirm, A=Back, X=Spin`), and generic USB/BT HID gamepads. Automatically displays detected pad family + matching button labels and nav hint.
- **Remappable Gamepad Summon Combo (`games.json` `gamepad_summon_mask`):** Added in-menu **Rebind** recorder (hold 2+ buttons simultaneously, release to save, `Esc` to cancel, **Default** to restore `LB+RB+View` equivalent). Defaults seamlessly for legacy `games.json` files.
- **Complete Arabic Localization & RTL Layout (`src/i18n.rs`, `src/ui/*.rs`):** Translated all remaining UI surfaces (`draw_dock_menu`, `Glass Style & Blur`, `SteamGridDB`, all 9 `draw_entry_menu` modes, `scan_picker`, `hud`, `dock` empty prompt & tooltips, `GlassTheme::label_for`, `format_last_played_lang`). Added RTL row alignment (`align_label`, mirrored chevrons) with live `EN / العربية` switching (no restart). Extended `i18n` unit tests for Lam-Alef ligatures, bracket mirroring, shortcuts/numbers, and multiline text.

### Fixed
- **RTL Menu Height & Dock Menu Clipping:** Wrapped `Layout::right_to_left` inside tight `allocate_ui_with_layout(..., 13.5px)` / `ui.horizontal(...)` so Arabic menus never stretch vertically, and bumped `VP_HORIZ_H` (`604 -> 632`, still DPI-clamped) so `إغلاق PrismDeck` / `Quit PrismDeck` remain fully visible when a connected controller adds the extra nav-hint line.

## [1.3.0-beta.6] - 2026-12-29

### Changed
- **Extracted `src/capture.rs` & `src/sessions.rs`:** Moved the `prismdeck-bg` capture thread (preserving all 5 DPI/multi-monitor invariants and throttling) into `src/capture.rs` with `Arc<[u8]>` backdrop buffers (eliminating `~8.3 MB` full-monitor clones on window switch / periodic refresh), and moved session polling + a unified generation-token `SweepCoordinator` into `src/sessions.rs` (eliminating the dual `pending_sweeps` + detached-thread ambiguity).
- **Open-Dock GPU Usage Reductions (`capture.rs`, `liquid_glass.rs`, `app.rs`):** Raised the blind background `PrintWindow(PW_RENDERFULLCONTENT)` refresh cadence from `2.4 s` to `12 s` (window switches/moves still refresh immediately), reused the GL backdrop texture in place via `gl.tex_sub_image_2d` when dimensions match (eliminating per-capture `tex_image_2d` reallocations), and capped open-dock animation/hover redraws to `~60 FPS` (`16 ms`) instead of driving `144/180 Hz` transparent swapchains.
- **Clippy Clean-Up (25 -> 0):** Fixed all 25 baseline Clippy lints (`type_complexity`, `collapsible_if`, `missing_transmute_annotations`, `if_same_then_else`, `chunks_exact_to_as_chunks`, `collapsible_str_replace`, `redundant_closure`, `unnecessary_mut_passed`) and made CI `cargo clippy --all-targets --locked -- -D warnings` blocking.

### Fixed
- **Mixed-DPI Monitor Scaling:** Added `monitor_dpi_scale_for_point()` via dynamic `shcore.dll!GetDpiForMonitor` (with `system_dpi_scale()` fallback) and initialized `main.rs`'s `ViewportBuilder` directly on the saved monitor anchor to prevent the 1-frame primary-monitor flash.

## [1.3.0-beta.5] - 2026-12-29

> *Supersedes the unpublished `1.3.0-beta.4` build.*

### Security
- **DPAPI-Encrypted SteamGridDB API Key:** Moved `steamgriddb_api_key` out of portable `games.json` into `%LOCALAPPDATA%\PrismDeck\sgdb_key.dpapi` encrypted via Windows DPAPI (`crypt32.dll` `CryptProtectData` / `CryptUnprotectData`, zero new crates). Legacy plaintext keys in `games.json` migrate automatically on first launch and are scrubbed immediately (`skip_serializing`).

### Fixed
- **Dock Menu Clipping (`Quit PrismDeck`) & Submenu `< Back` Shrink:** Set explicit `.default_size(...)` and distinct per-mode `egui::Area` IDs (`main`, `Glass Style & Blur...`, `SteamGridDB Key...`) so `egui`'s default `400.0` area height never locks `ScrollArea` and returning via `< Back` never re-clips. Widened dock menu inner width (`244.0 -> 268.0`), bumped `VP_HORIZ_H` (`520.0 -> 604.0`), added `.id_salt(area_id)` + `ScrollBarVisibility::AlwaysHidden` (mouse-wheel still scrolls if constrained), and tightened `Left`/`Right` anchor clamps (`215.0 -> 240.0`).
- **DPI / Multi-Monitor Viewport Clamping:** Added `viewport_logical_for_work_area()` so nominal viewport dimensions never overflow high-DPI monitors (e.g. `1080p @ 150%` vertical dock) or narrow portrait secondary displays.
- **Version Drift (`menus.rs` & `build.rs`):** Dock menu header now displays `env!("CARGO_PKG_VERSION")` instead of hardcoded `"v1.3.0"`, and `build.rs` derives `FILEVERSION`, `PRODUCTVERSION`, `FileVersion`, and `ProductVersion` dynamically from `CARGO_PKG_VERSION`.

### Changed
- **Evolved Diamond App Icon & Matching Banner (`assets/icon.svg`, `assets/prismdeck-logo.png`, `assets/prismdeck.ico`, `assets/prismdeck-banner.png`):** Asymmetric flat cyan/violet hand-cut prism facets, bold white incident beam, 3 spectrum rays (cyan, magenta, amber) landing on a matte dock pill over dark indigo with subtle grain (no glossy gradient). Regenerated all 9 Windows DPI sizes (`16..256px`) with a simplified bold small-size render at `16/20/24px`.
- **Modular Architecture Refactor:** Split `src/main.rs` (`4,801 -> 61` lines) into `src/app.rs` and `src/ui/{mod,dock,menus,scan_picker,hud,helpers}.rs` with zero behavior change.

### Added
- **Storage & Viewport Unit Tests (`src/storage.rs`, `src/ui/helpers.rs`):** Offline tests covering save/load round-trip, `.bak` recovery (corrupt & missing main file), legacy API key migration/scrubbing, unknown-field tolerance, Windows DPAPI round-trip, and DPI/portrait viewport clamping.
- **CI Safety Net (`.github/workflows/release.yml`):** Added blocking `cargo test --locked` and non-blocking `cargo clippy --all-targets --locked`.

## [1.3.0-beta.3] - 2026-12-29

### Added
- **Capped-Pill Scrolling:** Pill length stays capped (`580px` horizontal / `520px` vertical) so large game libraries scroll smoothly with mouse wheel, clickable vector `‹` / `›` chevrons, and a subtle hairline progress thumb.
- **Xbox / XInput Controller Navigation (`src/gamepad.rs`):** Zero-dependency dynamic `xinput1_4.dll` listener (`1.5s` sleep when disconnected). Toggle with **`LB + RB + View`**, navigate with D-pad / Left Stick (auto-scroll + focus ring), launch with **`A`**, close with **`B`**, and spin Roulette with **`Y`**.
- **Arabic & English Localization (`src/i18n.rs`):** Toggle **`EN` / `العربية`** inside the dock menu. Uses Windows system font fallback (`Segoe UI` → `Tahoma` → `Arial`) plus pure-Rust Arabic contextual glyph shaping and RTL reordering (preserving Latin/numeric runs LTR).
- **Opt-In SteamGridDB Cover Art (`src/cover_art.rs`):** Zero background calls and zero extra crates (`winhttp.dll`). Add your own API key in **Dock Menu → SteamGridDB Key...** and click **Fetch Art** in an entry's `Options` menu.
- **WinGet Manifests & Issue Templates:** Added WinGet `1.6.0` portable manifests (`winget/manifests/i/iv0rtexx/PrismDeck/`) and structured YAML bug/feature forms (`.github/ISSUE_TEMPLATE/`).

### Changed
- **README & Real 8s Demo GIF:** Embedded `docs/preview-demo.gif` above the fold, trimmed marketing adjectives, added a factual comparison table (PrismDeck vs Winstep Nexus, Rainmeter, Playnite), honest DPI/multi-monitor test notes, and a concise roadmap.

## [1.3.0-beta.2] - 2026-12-29

### Fixed
- **Missing EXE Icon & `VERSIONINFO` on GitHub MSVC Builds:** `build.rs` previously invoked bare `rc.exe` which is not on `PATH` on `windows-latest` runners, silently leaving CI release EXEs without icons or version metadata (`RT_GROUP_ICON=0`, `RT_VERSION=0`). `build.rs` now auto-scans `C:\Program Files (x86)\Windows Kits\10\bin\10.*\x64\rc.exe` (newest first), and `.github/workflows/release.yml` now hard-verifies both `RT_GROUP_ICON >= 1` and `RT_VERSION >= 1`.

### Improved
- **Razor-Sharp 9-Size Windows DPI Icon & Taskbar/Tray Quality:** Regenerated `assets/prismdeck.ico` with all 9 Windows DPI frames (`16, 20, 24, 32, 40, 48, 64, 128, 256`) and crisp sharpening on `16..48px`. Updated system tray icon creation to match the exact OS taskbar metric (`SM_CXSMICON`) with crisp edge sharpening, and upgraded the window/Alt-Tab icon to `256×256`.

## [1.3.0-beta.1] - 2026-12-29

### Fixed
- **True `SW_HIDE` Idle GPU Fix (`~0%` GPU when hidden):** Unmaps the transparent OpenGL swapchain via `ShowWindow(SW_HIDE)` once fade-out finishes, and wakes `ShowWindow(SW_SHOW)` directly from the Win32 shell thread before `request_repaint()` so `Alt + G`, tray clicks, and re-launches always open the dock instantly.
- **`Open Install Folder` / `Open Save Folder`:** Fixed Explorer argument quoting (`raw_arg("/select,\"...\"")`), switched folder opens to Win32 `ShellExecuteW(..., "explore", ...)`, added `target → working_dir → icon_path` fallback for URI storefront games, and added a `"folder not found"` toast.
- **GPU Spike Fix While Open:** Throttled `Aurora` shimmer to `~8 FPS` (`125ms`), switched `PrintWindow` live tab capture to on-change + lazy `2.5s` refresh, cropped live `BitBlt` to the small pill rect at `4 FPS`, reduced blur taps `25 → 13`, and trimmed `VP_HORIZ_H` `560 → 520`.
- **Companion Launcher Sweeper While Hidden:** Moved the 15-second launcher sweeper to a dedicated one-shot timer thread so it executes even while PrismDeck is hidden.

### Added
- **Theme-Matched Scan Review Picker:** Upgraded `draw_scan_picker` to match your active `GlassTheme` (top glass sheen, Fresnel border, colored halo) with `.constrain_to(...)` clamping.
- **Beta Badge & Real Preview Captures:** Added `BETA` badge inside the dock header and real product preview images in `docs/`.

## [1.2.2] - 2026-12-29

### Fixed
- **Right-Click Menu Clipping:** Increased horizontal viewport headroom (`VP_HORIZ_H` `380 → 560`, `VP_VERT_W` `380 → 460`), tightened row density, grouped `Data` / `Updates` / `Hide` into one crisp 3-chip row, and added `.constrain_to(...)` + `ScrollArea::vertical()` fallback so no menu can ever clip off-screen on Bottom, Left, or Right.

### Added
- **Theme-Matched Liquid-Glass Menus & Animations:** Right-click dock & entry menus now inherit your active `GlassTheme` (`Auto`, `Aurora` live color shifting, `Cyan`, `Violet`, `Rose`, `Mint`, `Gold`, `Frost`, `Custom`) with a curved top glass sheen, colored outer halo, Fresnel border, and smooth slide/fade open & close animations.

## [1.2.1] - 2026-12-29

### Changed
- **Clean Icon Cache Relocation:** Moved rebuildable `icon_cache/` from beside `PrismDeck.exe` to `%LOCALAPPDATA%\PrismDeck\icon_cache\` with automatic one-time migration and cleanup of the legacy folder (keeps the executable folder spotless with only `games.json` / `games.json.bak`).
- **Release Notes Formatting:** Fixed fenced PowerShell code block formatting in GitHub Release verification notes.

## [1.2.0] - 2026-12-29

### Added
- **Customizable Global Hotkey Recorder:** Rebind `Alt + G` to any `Ctrl`/`Alt`/`Shift` + key combo (or `F1`–`F12`) directly from the dock menu (`Hotkey: ... → Rebind`), persisted in `games.json` and re-registered live on the Win32 shell thread (`WM_REBIND_HOTKEY`).
- **One-Click Per-Game Audio Mute (`IAudioSessionManager2`):** Mute/Unmute strictly the running game's PID directly from the **Now Playing** HUD strip without touching Discord, music, or browser audio.
- **Companion Launcher Sweeper:** Optional per-game **`Auto-close Launcher...`** toggle (`Options`) that cleanly closes lingering storefront launchers (`epicgameslauncher.exe`, `eadesktop.exe`, `upc.exe`, etc.) **15 seconds** after the game exits (cancels automatically if you relaunch).
- **Expanded PC Scanner (`src/scanner.rs`):** Added **GOG Galaxy** (registry + `GalaxyClient.exe`), **Ubisoft Connect** (registry + `UbisoftConnect.exe`), **Battle.net**, and **Xbox / PC Game Pass** (`X:\XboxGames\*\MicrosoftGame.Config`).
- **Custom Icon Override:** Pick any `.png`, `.ico`, `.bmp`, or `.exe` in `Options → Custom Icon...` (with instant adaptive aura color resampling and **`Reset Icon`**).
- **Smooth Mouse-Wheel Scroll Overflow:** Libraries with 20+ games now scroll smoothly with the mouse wheel inside the pill with subtle edge overflow indicators.
- **Manual `Check for Updates...`:** 100% offline link in both the system tray menu and dock menu that opens GitHub Releases in your browser.
- **Release Automation & Scoop Manifest:** `.github/workflows/release.yml` now embeds the live `PrismDeck.exe` SHA-256 checksum and VirusTotal lookup URL directly into every GitHub Release body; added `scoop/prismdeck.json` manifest.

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
