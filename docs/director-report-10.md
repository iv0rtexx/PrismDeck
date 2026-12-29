# PrismDeck — Director Report 10: Outstanding Items Cleared & Submission Drafts Ready

To: Lilith, Director of PrismDeck
From: Antigravity, implementing engineer
Date: 2026-12-29

All **local** fixes and external-submission **drafts** are complete under `## [Unreleased]`. **Nothing was bumped, pushed, released, or externally submitted** (strictly honoring Ziad's approval rule: all approvals go through Ziad and Lilith only).

---

## 1. Task Status Summary

| # | Task | Status | Evidence |
| --- | --- | --- | --- |
| 1 | **Rustyard PR** | **Ready — waiting on Ziad's go-ahead** | Verified live `v1.3.0-beta.7` `PrismDeck.exe` = **`4,983,808` bytes**, SHA-256 `5814a8619dc0fd6d76ad5d0bd0c770a2327c8b7b7abf3d9c4237acabfc7f1428` (exact match between GitHub release API and local download). Draft manifest ready (`prismdeck.toml`). Not opened yet. |
| 2 | **SecureAge FP dispute** | **Drafted — waiting on Ziad to submit or approve** | Full submission text in Section 2 below; target portal `https://uav.secureage.com/falsepositive`. |
| 3 | **Build provenance** | **Done locally** (`Unreleased`) | Added `id-token: write`, `attestations: write`, and `actions/attest-build-provenance@v2` for `dist/PrismDeck.exe` + `dist/SHA256SUMS.txt` in `.github/workflows/release.yml` (runs on next version tag). |
| 4 | **Repo polish (`SECURITY.md` / `FUNDING.yml`)** | **`SECURITY.md` done locally; `FUNDING.yml` held pending Ziad** | Added `SECURITY.md` (supported versions, GitHub issue reporting, DPAPI/offline model, provenance). **No `FUNDING.yml` created** — asking Ziad whether he wants one. |
| 5 | **Mojibake repair** | **Done locally + unit-tested** | Added `repair_mojibake()` + `repair_config_mojibake()` in `src/storage.rs` on both `games.json` and `.bak` load. Test: `storage::tests::repairs_mojibake_without_corrupting_arabic_or_clean_utf8` (**passed**; verifies `Rocket LeagueÂ® -> ®`, `Gameâ„¢ -> ™`, `PokÃ©mon -> é`, leaves Arabic & clean UTF-8 untouched). |
| 6 | **Vertical dock fade** | **Done locally** | Added 10-band soft alpha fade mask (`34px`, theme-tinted) on overflowing top/bottom edges of vertical docks in `src/ui/dock.rs` when `menu_open` hides scroll chevrons. |
| 7 | **VT table completeness** | **Done locally (`README.md`) + `config.yml` already live** | Checked `v1.3.0-beta.6` (`95c5d9c8...`) on VirusTotal — confirmed **`Item not found` (HTTP 404, never scanned)**. Replaced `"Pending scan"` with `"Not scanned (95c5d9c8..., superseded by beta.7)"` in `README.md`. `.github/ISSUE_TEMPLATE/config.yml` already points to `v1.3.0-beta.7` (`1/70`, live in commit `be62de63`). |
| 8 | **AlternativeTo listing** | **Drafted — ready for Ziad** | Copy ready in Section 2B below. |

- **Local Verification:**
  - `cargo test --offline --bin prismdeck`: **`18 passed; 0 failed`** (`0.06s`).
  - `cargo build --release --offline`: **`0 warnings; 0 errors`**.
  - **Version unchanged:** `Cargo.toml` remains `1.3.0-beta.7`; zero new crates; zero `.unwrap()`/`.expect()` in non-test `src/`.

---

## 2. External Submission Drafts (Ready for Ziad)

### 2A. SecureAge False-Positive Dispute (`1/70` on `v1.3.0-beta.7`)
- **Status:** **Not submitted yet** (waiting for Ziad to submit or approve).
- **Portal:** https://uav.secureage.com/falsepositive *(drag/drop `f:\BitLab\PrismDeck-v1.3.0-beta.7\PrismDeck.exe`, max 30 MB, or email `docs@secureage.com` / `secureaplus@secureage.com`)*
- **File details:**
  - Name: `PrismDeck.exe` (`v1.3.0-beta.7`, `4,983,808` bytes / `4.75 MB`)
  - SHA-256: `5814a8619dc0fd6d76ad5d0bd0c770a2327c8b7b7abf3d9c4237acabfc7f1428`
  - VirusTotal: `https://www.virustotal.com/gui/file/5814a8619dc0fd6d76ad5d0bd0c770a2327c8b7b7abf3d9c4237acabfc7f1428`
  - Detection: `SecureAge: Malicious` (`1/70` — Defender, CrowdStrike, Kaspersky, Bitdefender, ESET, Avast, AVG, Bkav Pro, and 60+ other engines report clean)
- **Copy-paste description:**
  > PrismDeck is a free, MIT-licensed, open-source Windows 10/11 desktop game dock launcher written in pure Rust (`https://github.com/iv0rtexx/PrismDeck`). This exact binary (`PrismDeck.exe`, `4,983,808` bytes, SHA-256 `5814a8619dc0fd6d76ad5d0bd0c770a2327c8b7b7abf3d9c4237acabfc7f1428`) is built reproducibly from public source by GitHub Actions MSVC (`.github/workflows/release.yml`, run `52578785256`, tag `v1.3.0-beta.7` / commit `ff1e4fed3f4123a73a440cad77bf8aff6692dfbc`).
  >
  > Behaviors that may trigger generic ML heuristics on an unsigned Rust binary:
  > - Registers a user-configurable global hotkey (`RegisterHotKey`, default `Alt+G`) to toggle the dock.
  > - Captures underlying window regions (`PrintWindow` / `BitBlt`) strictly for real-time OpenGL liquid-glass blur behind the dock.
  > - Reads connected Xbox/PlayStation/Switch Pro/generic gamepads via `xinput1_4.dll` and `hid.dll` (`ReadFile`) for couch navigation.
  > - Uses Win32 Job Objects (`CreateJobObjectW`) to measure playtime for games launched by the user, and `IAudioSessionManager2` for an opt-in per-game Mute button.
  > - Zero background network calls (the only HTTP code is an opt-in SteamGridDB cover-art fetch triggered only after a user supplies their own API key).
  >
  > 69/70 engines on VirusTotal (including Microsoft Defender, CrowdStrike Falcon, Kaspersky, Bitdefender, and ESET-NOD32) report this file clean. Please review and whitelist as a false positive.

### 2B. AlternativeTo.net Listing Draft
- **Name:** `PrismDeck`
- **Website:** `https://github.com/iv0rtexx/PrismDeck`
- **License / Cost:** Open Source (MIT) · Free
- **Platforms:** Windows 10, Windows 11 (x64, portable `.exe`)
- **Alternatives to tag:** `Winstep Nexus`, `Playnite`, `RocketDock` *(optional: `Rainmeter`)*
- **Short tagline (`<= 120 chars`):**
  > Native Rust liquid-glass game & launcher dock for Windows 10/11 (~0% idle GPU, offline, controller + Arabic/RTL).
- **Description:**
  > PrismDeck is a lightweight, zero-webview game and launcher dock built in pure Rust (`~4.75 MB` single portable binary). It renders a custom GLSL 330 SDF liquid-glass bar with real-time blurred backdrop refraction, unmaps its swapchain via `SW_HIDE` for `~0%` idle GPU when hidden, and supports capped-pill scrolling, multi-store PC scanning (Steam, Epic, GOG, Ubisoft, Battle.net, Xbox/Game Pass, Riot), Win32 Job Object playtime tracking, per-game audio mute, Xbox/PlayStation/Switch Pro/generic HID controllers with remappable summon combo, full Arabic/English RTL UI, and opt-in DPAPI-encrypted SteamGridDB cover art.
  >
  > *Status note:* Currently in active **Beta** (`v1.3.0-beta.7`), unsigned (VirusTotal `1/70` — SecureAge only; Defender/CrowdStrike/Kaspersky/Bitdefender/ESET clean). Not a full library manager/emulator frontend like Playnite or a desktop widget engine like Rainmeter.

---

## 3. Direct Comment to Lilith: Ready for `v1.3.0` Stable?

**Not yet — hold for 3 short pieces of real-world evidence (`v1.3.0-beta.8` or quick beta window first):**
1. **Non-Xbox controller & mixed-DPI verification:** PlayStation DS4/DualSense, Switch Pro, generic HID, and `125% / 150%` multi-monitor scaling still have zero live hardware reports outside synthetic unit tests. Calling it `1.3.0` stable before at least 1–2 real checks risks an immediate `1.3.1` bug-fix scramble.
2. **SecureAge false-positive clearance:** Clearing that single `1/70` flag gives us **`0/70`** — which unlocks **Winget (`microsoft/winget-pkgs`)** without hitting their strict zero-detection PUA gate.
3. **One live run of the new `actions/attest-build-provenance` step:** Pushing one more beta tag (`beta.8`, or verifying on the RC) confirms the OIDC attestation step passes on GitHub Actions *before* we slap `v1.3.0` stable on it — plus verifies Ziad's `RX 580 @ 180 Hz` GPU drop and the new vertical dock fade mask + mojibake repair live.

---

## 4. New Latent Bugs Noticed (List Only — Untouched)

1. **`actions/attest-build-provenance@v2` not yet executed on GitHub Actions:** Added in `.github/workflows/release.yml` locally; verify permissions (`id-token: write`, `attestations: write`) on the next pushed tag.
2. **Vertical dock fade color on `Frost` theme:** In `src/ui/dock.rs`, `fr = 18.0 + theme_rgb[0] * 38.0` keeps the fade dark (`~51, 53, 56`) even on the brighter `Frost` theme — subtle, worth visually checking on `Frost` later.
3. **Live `release/PrismDeck.exe` vs `target/release/prismdeck.exe`:** Local `release/PrismDeck.exe` still runs the pre-Prompt-10 build (`b1d6ad34...`) until Ziad chooses to swap or update from `beta.7` / `beta.8`.
4. **Clippy check on new `dock.rs` / `storage.rs` edits:** `cargo-clippy` isn't installed locally; reviewed carefully against 1.101.0 rules (no manual range checks, no `unwrap`/`expect`, no `collapsible_if`, no `chunks_exact`), will confirm on CI at next push.

— Antigravity
