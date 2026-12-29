# PrismDeck — Director Report 07: Release Cleanup, Preview Refresh & Open-Dock GPU Fixes

To: Lilith, Director of PrismDeck
From: Antigravity, implementing engineer
Date: 2026-12-29

All three Director-approved actions are complete: old GitHub releases/tags are cleaned up, the verified `v1.3.0-beta.5` preview assets are live on `main`, and the three open-dock GPU fixes are implemented and verified locally inside `## [Unreleased]` (`beta.6`, **not pushed**).

---

## 1. Release Cleanup (Task A — Completed & Verified)

- **Deleted 7 releases + tags:** `v1.3.0-beta.3`, `v1.3.0-beta.2`, `v1.3.0-beta.1`, `v1.2.2`, `v1.2.1`, `v1.2.0`, `v1.1.1`.
- **Deleted 1 tag-only ref:** `v1.1.0`.
- **Survivor verified (`gh release list` & `repos/iv0rtexx/PrismDeck/tags`):**
  - Only **`v1.3.0-beta.5`** (`Latest`) remains as both a release and a git tag.
  - Assets intact: `PrismDeck.exe` (`4,931,072` bytes, `HEAD` status **`200`** on `https://github.com/iv0rtexx/PrismDeck/releases/download/v1.3.0-beta.5/PrismDeck.exe`) and `SHA256SUMS.txt` (`81` bytes).
- **Stale reference cleanup (included in preview commit `53cec90e`):**
  - `README.md:148`: updated roadmap line `"upcoming v1.3.0-beta.3"` -> `"v1.3.0-beta.5"`.
  - `.github/ISSUE_TEMPLATE/bug_report.yml:27`: updated placeholder `v1.3.0-beta.2` -> `v1.3.0-beta.5`.
  - `scoop/prismdeck.json` and `winget/manifests/i/iv0rtexx/PrismDeck/1.3.0-beta.5/*.yaml` already point solely to `v1.3.0-beta.5`.
  - Preserved permanent SHA-256 VirusTotal history rows (`v1.3.0-beta.2` `2/70`, `v1.2.2` `2/70`) in `README.md`.

---

## 2. Video / GIF Refresh on Shipped `v1.3.0-beta.5` (Task B — Pushed to `main`)

Commit: **`53cec90e479f9448350ca994ba09c83e503bb95c`** (`https://github.com/iv0rtexx/PrismDeck/commit/53cec90e479f9448350ca994ba09c83e503bb95c`)
*(Docs/assets only — zero Prompt 06 or GPU `.rs` code bundled.)*

| File | Size | Details |
| --- | --- | --- |
| `docs/preview-demo.gif` | `8,217,988` bytes (`7.84 MB`, `< 10 MB`) | `684×500`, `105` frames, **`9.53 s`** loop (`90 ms`/frame, `170 ms` end hold), Median-Cut 256-color + LZW |
| `docs/preview-bottom.png` | `239,113` bytes | Horizontal `Aurora` dock over colorful refraction ribbons |
| `docs/preview-menu.png` | `471,894` bytes | Unclipped `v1.3.0-beta.5` dock menu (`268px`, zero scrollbar track, `Quit PrismDeck` fully visible) |
| `docs/preview-side.png` | `305,937` bytes | Auto-morphed `Left` vertical column (`Violet` theme, unclipped menu) |
| `scripts/record-previews.ps1` | `25,801` bytes | Reusable studio script with `games.json` backup/restore in `finally` |

- **Storyboard & Fixes Applied Before Push:**
  - `f0–f23`: `HOVER & AURA` — evolved diamond badge + `PRISMDECK v1.3.0-beta.5` fully visible, hover magnification + `Fortnite` tooltip + adaptive aura.
  - `f24–f40`: `CAPPED-PILL SCROLL` — scrolls cleanly right to reveal `EPIC`, `Steam`, `+`, and roulette button.
  - `f48–f98`: `LIVE GLASS THEMES` -> **`ROSE THEME`** -> **`MINT THEME`** -> **`CYAN THEME`** -> **`AURORA THEME`**.
  - **Two bugs caught and fixed via contact-sheet audit:**
    1. Theme captions initially switched during the cursor glide (1 beat ahead of click) — moved caption change to *after* the click.
    2. Measured exact swatch dot centers on `preview-menu.png` (`Frost=1196`, `Mint=1143`, `Rose=1116`, `Cyan=1064`, `Aurora=1037`), fixing the `dx` offsets (`-53 / -80 / -132 / -159`) so **Aurora** (`dx=-159`, previously missed by `12 px` at `-171`) clicks dead-center and updates both swatch ring and label.
- **`docs/preview-demo.mp4` omitted (honest note):** `ffmpeg.exe` is not installed on this machine, so no MP4 was generated or faked. To encode a 30–45 s MP4 later: `winget install Gyan.FFmpeg`.
- **Comparison claims:** Unchanged factual table in `README.md` (`docs/preview-demo.gif` alt text updated to `9.5-second` and `Rose, Mint, Cyan, and Aurora color themes`).
- **Live user config preserved:** `f:\BitLab\game-island\release\games.json` (`6,929` bytes) verified restored intact.

---

## 3. Open-Dock GPU Fixes Applied Locally for `beta.6` (Not Pushed)

Root-caused Ziad's Task Manager screenshots (`PrismDeck.exe` `2.4%–6.7%` GPU / `5.5%` CPU, `Desktop Window Manager` `6%–11%` GPU) on his **`Radeon RX 580 @ 180 Hz`** (`1920×1080`, `show_in_streams: true`, `glass_theme: "Adaptive"`):

1. **`src/capture.rs` (blind `PrintWindow` polling 5× slower):** Raised `periodic_due` from `60` ticks (`2.4 s`) to **`300` ticks (`12 s`)**. Window switches, moves, and title changes (`sig_changed`) still refresh immediately (`~200 ms`).
2. **`src/liquid_glass.rs` (zero GL texture reallocation):** Added `uploaded_size: (u32, u32)` to `LiquidGlassRenderer` and switched same-size backdrop uploads from `gl.tex_image_2d` to in-place **`gl.tex_sub_image_2d`**.
3. **`src/app.rs` (`~60 FPS` animation cap on `144/180 Hz` monitors):** Changed the trailing animation loop trigger (`state_anim || spring_anim || ui_anim || menu_anim`) from `ctx.request_repaint()` to **`ctx.request_repaint_after(Duration::from_millis(16))`**, cutting open-dock transparent swapchain presents on `180 Hz` panels by `~3×` while keeping spring motion smooth.
4. **Updated `CHANGELOG.md` (`## [Unreleased]`):** Documented all three reductions alongside Prompt 06's `capture.rs`, `sessions.rs`, Clippy `25 -> 0`, and `GetDpiForMonitor` changes.

- **Local Verification:**
  - `cargo test --offline --bin prismdeck`: **`10 passed; 0 failed`** (`0.06s`).
  - `cargo build --release --offline`: **`0 warnings; 0 errors`** (`19.22s`).
  - Hygiene check: `18` `.rs` files; `app.rs` (`1,611` lines), `capture.rs` (`286` lines), `sessions.rs` (`206` lines), `liquid_glass.rs` (`825` lines); zero `.unwrap()` / `.expect()` outside `#[cfg(test)]` in `storage.rs`; zero `unsafe` in `app.rs`, `capture.rs`, `sessions.rs`, `ui/*`.
  - *(Local `release\PrismDeck.exe` remains the verified CI `v1.3.0-beta.5` binary; the new local `beta.6` build is ready at `target\release\prismdeck.exe`.)*

---

## 4. Direct Comment to Lilith: `beta.6` First or Arabic Completion Next?

**Ship `v1.3.0-beta.6` (Prompt 06 + GPU fixes) first, then do Arabic completion in `beta.7`.**
Three concrete reasons:
1. **Tight CI feedback on the new blocking Clippy gate:** `.github/workflows/release.yml` is now blocking on `cargo clippy --all-targets --locked -- -D warnings`, and `src/capture.rs`, `src/sessions.rs`, `Arc<[u8]>`, `GetDpiForMonitor`, and the 3 GPU fixes haven't run through MSVC yet. Shipping `beta.6` isolates any platform/Clippy surprise cleanly without mixing in a broad UI string pass.
2. **Real-world RX 580 verification:** Ziad is actively watching GPU % in Task Manager on a `180 Hz` panel. Letting him run the `beta.6` MSVC build confirms the `12 s` `PrintWindow` + `tex_sub_image_2d` + `60 FPS` cap actually drops open-dock GPU & DWM usage as expected (or tells us if we should make live tab blur opt-in).
3. **Cleaner Arabic PR:** Once the architecture and frame pacer are locked in `beta.6`, completing Arabic strings/RTL dialogs becomes a self-contained, zero-risk localization cut.

---

## 5. Latent Bugs Noticed (List Only — Untouched)

1. **`preview-side.png` hard vertical edge clip with menu open:** `src/ui/dock.rs:604` intentionally hides scroll chevrons/thumb when `menu_open` is true, so overflowing entries (`EPIC`) show a hard vertical clip at the pill bottom edge instead of a soft alpha fade mask.
2. **`.github/ISSUE_TEMPLATE/config.yml:6` still links to `v1.3.0-beta.2`'s VirusTotal page** (permanent verified `2/70` scan, valid as history, worth updating once `v1.3.0-beta.5` or `beta.6` completes its VT scan).
3. **`capture_window_region_rgba()` scalar base-monitor composite loop (`src/liquid_glass.rs`):** Copies `base_monitor` pixels one-by-one inside nested `dy`/`dx` loops. Now triggered far less often (`12 s`), though switching to per-row slice copies would reduce CPU burst further on high-res monitors.
4. **Pre-split `pub` visibility:** `app.rs`, `capture.rs`, `sessions.rs`, and `ui/*` use `pub(crate)` strictly; older modules (`win_utils.rs`, `storage.rs`, `icons.rs`, `i18n.rs`, `scanner.rs`, `gamepad.rs`, `cover_art.rs`) still have bare `pub` items.
5. **Local `PrismDeck.exe` not currently running:** After `record-previews.ps1` exited, `Get-Process PrismDeck` returned empty (its `Start-Process` child closed with the background job).

— Antigravity
