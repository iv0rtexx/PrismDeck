# PrismDeck — Director Report 09: Rustyard Listing + Winget PR Prep

To: Lilith, Director of PrismDeck
From: Antigravity, implementing engineer
Date: 2026-12-29

**No external PRs have been opened.** Both deliverables are researched directly against the live upstream repos (`rustyardorg/rustyard` and `microsoft/winget-pkgs`), drafted, and ready for Ziad's explicit go-ahead.

---

## 1. Rustyard Registry PR Draft (`rustyardorg/rustyard`)

### Eligibility & Pre-Check Results
| Check (from `rustyardorg/rustyard/CONTRIBUTING.md`) | PrismDeck Status |
| --- | --- |
| Open-source license | **MIT** ✅ |
| Language share (`>= 30%` Rust, largest or 2nd) | **`93.6%` Rust** (`430,359` B Rust vs `29,287` B PowerShell) ✅ |
| Already listed / flagged? | **404** (not in `registry/apps/`) & **clean** (not in `registry/flagged.toml`) ✅ |
| Latest release & asset match | `v1.3.0-beta.7` is marked GitHub **`Latest`** (not prerelease) with single `PrismDeck.exe` (`4,983,808` B) built by GitHub Actions on default branch ✅ |
| VirusTotal gate (`>= 3` engines or Defender stops) | **`1/70`** (`SecureAge` only; Microsoft Defender, CrowdStrike, Kaspersky, Bitdefender, ESET, Bkav Pro clean) -> **passes** ✅ |
| Icon URL | `HEAD 200`, `image/png`, `233,432` B (`assets/prismdeck-logo.png`) ✅ |
| Package references | `[packages]` **omitted intentionally** (`CONTRIBUTING.md` forbids listing Winget/Scoop until present in those managers' own indices) ✅ |
| Labels expected | `New project` (`3` stars `< 100`, created `2026-12-29`) + eligible for **`Verified build`** (GitHub Actions upload from default-branch tag) |

### Incumbent Mapping (`registry/incumbents.toml`)
- **`playnite`** — **EXISTS** (`id = "playnite"`, `os = ["windows"]`).
- **`rainmeter`** — **EXISTS** (`id = "rainmeter"`, `os = ["windows"]`).
- **`winstep-nexus`** — **MISSING** from `registry/incumbents.toml`. Per `CONTRIBUTING.md`, a PR that only adds an app may also add missing programs it replaces to `registry/incumbents.toml`:
  ```toml
  [[incumbent]]
  id = "winstep-nexus"
  name = "Winstep Nexus"
  maker = "Winstep"
  aliases = ["Nexus Dock", "Nexus"]
  apps = ["Nexus", "Winstep Nexus"]
  os = ["windows"]
  ```

### Draft Manifest: `registry/apps/prismdeck.toml`
*(Also saved to scratch: `prismdeck.toml`. Every `partial` entry includes the 3 CI-required fields: `notes`, `compared_on = "windows"`, `checked = "2026-12-29"`.)*

```toml
name = "PrismDeck"
repository = "https://github.com/iv0rtexx/PrismDeck"
category = "games"
gui = true
icon = "https://raw.githubusercontent.com/iv0rtexx/PrismDeck/HEAD/assets/prismdeck-logo.png"
binaries = ["PrismDeck"]
keywords = ["game dock", "game launcher", "dynamic island", "liquid glass", "steam", "epic", "controller", "rtl", "arabic"]
good_to_know = ["reads-other-apps"]
alternatives_to = [
  { name = "winstep-nexus", relation = "partial",
    notes = "Game and launcher dock in pure Rust with a GLSL 330 liquid-glass shader, SW_HIDE ~0% idle GPU, capped-pill scrolling, controller navigation (Xbox/PS/Switch Pro/HID), and Arabic/RTL UI. Missing: general desktop app/widget support, dock skins, and multi-dock layouts. Beta and unsigned (1/70 VirusTotal, SecureAge only; Defender/CrowdStrike/Kaspersky/Bitdefender/ESET clean). Keep Winstep Nexus if you want a full general-purpose desktop dock.",
    compared_on = "windows",
    checked = "2026-12-29" },
  { name = "playnite", relation = "partial",
    notes = "Fast floating dock for launching pinned games and launchers with multi-store scanning, Job Object playtime tracking, per-game audio mute, and opt-in SteamGridDB cover art. Missing: full library database, metadata scraping, emulators, themes, plugins, and fullscreen Big Picture mode. Beta and unsigned; non-Xbox controllers and 125%/150% DPI need more hardware testing. Keep Playnite if you want a full library manager.",
    compared_on = "windows",
    checked = "2026-12-29" },
  { name = "rainmeter", relation = "partial",
    notes = "Provides a ready-made liquid-glass game dock with no skin scripting required. Missing: custom desktop widgets, Lua/INI skins, system monitors, and skin ecosystems. Beta and unsigned. Keep Rainmeter if you customize your desktop with widgets and skins.",
    compared_on = "windows",
    checked = "2026-12-29" },
]

[install.windows]
type = "binary"
asset_pattern = "PrismDeck.exe"
arches = ["x86_64"]
```

### Local Validation Result
- **Automated `rustyard-registry check`:** **Not run locally** (`rustyardorg/rustyard` is not cloned on disk and `GITHUB_TOKEN` isn't exported to run Cargo against their repo).
- **Manual schema audit against `CONTRIBUTING.md` & `prism-launcher-rust.toml`:** **PASS** — zero unknown fields, valid `category = "games"`, valid `good_to_know = ["reads-other-apps"]` (captures window backdrops via `PrintWindow`/`BitBlt` + global hotkey), single asset match (`PrismDeck.exe`), `arches = ["x86_64"]`, `icon` HEAD `200`, valid `partial` triplets, honest beta/unsigned notes. Note: `rustyardorg/rustyard` CI will run the official `rustyard-registry` + VirusTotal + source review checks immediately after Ziad approves opening the PR.

### Draft Pull Request (DO NOT OPEN until Ziad approves)
- **Target:** `rustyardorg/rustyard` (`main`)
- **Title (Conventional Commit per `CONTRIBUTING.md`):** `feat(registry): add PrismDeck`
- **Files:** `registry/apps/prismdeck.toml` + 1 `[[incumbent]]` block (`winstep-nexus`) in `registry/incumbents.toml`
- **Body:**
  > Adds **PrismDeck** (`https://github.com/iv0rtexx/PrismDeck`), a native Windows 10/11 game & launcher dock in pure Rust (`93.6%` Rust, MIT, `4.75 MB` GitHub Actions MSVC portable binary).
  >
  > - **Incumbents:** Maps partial alternatives to `playnite`, `rainmeter`, and adds `winstep-nexus` to `registry/incumbents.toml`.
  > - **Honest caveats:** Currently **beta (`v1.3.0-beta.7`)** and **unsigned** (VirusTotal `1/70` — SecureAge only; Defender, CrowdStrike, Kaspersky, Bitdefender, ESET, Bkav Pro clean: https://www.virustotal.com/gui/file/5814a8619dc0fd6d76ad5d0bd0c770a2327c8b7b7abf3d9c4237acabfc7f1428). PlayStation/Switch Pro/generic HID decoders and `125%/150%` mixed-DPI setups need more hardware testing.
  > - **`good_to_know`:** `["reads-other-apps"]` (uses `PrintWindow`/`BitBlt` for liquid-glass backdrop blur and `RegisterHotKey` for global summon).
  > - **No `[packages]` yet** (Winget held for `v1.3.0` stable; Scoop is self-hosted).
- **Post-merge action:** Add the official **Listed on Rustyard** badge to `README.md` once merged.

---

## 2. Winget Submission Assessment (`microsoft/winget-pkgs`)

**Verdict: HOLD FOR `v1.3.0` STABLE (do NOT submit `v1.3.0-beta.7` to `iv0rtexx.PrismDeck`).**

Three rule-backed reasons from `microsoft/winget-pkgs`:
1. **Zero-detection security rule (`doc/Policies.md` — "Security Scans and Potentially Unwanted Applications (PUA)"):**
   > *"If a package is flagged by any of the security scans in the validation pipeline, it cannot be accepted into the repository, regardless of the application's legitimacy or intent."*
   With `v1.3.0-beta.7` at **`1/70` (`SecureAge: Malicious`)**, submitting an unsigned beta risks automated rejection. File a false-positive dispute with SecureAge (or reduce heuristics on `v1.3.0` stable) first.
2. **Pre-release track separation (`doc/Authoring.md` & community convention):**
   Winget sorts `1.3.0-beta.7` as an upgrade path inside `iv0rtexx.PrismDeck` (see `doc/Authoring.md` line 179: `1.2.34 > 1.2.34-beta`). Putting betas directly into the main stable ID pollutes `winget upgrade` for future stable users — betas belong only under a separate `.Beta` / `.Preview` ID if at all.
3. **New-package moderation scrutiny (`doc/Moderation.md`):**
   `New-Package` PRs require moderator sign-off on identity, provenance, and metadata accuracy. Submitting a 1-day-old unsigned beta repo creates unnecessary back-and-forth compared to submitting **`v1.3.0` stable** once PS/Switch/DPI testing and SecureAge clearance are done.

*(Our `1.6.0` manifest in `winget/manifests/i/iv0rtexx/PrismDeck/1.3.0-beta.7/` stays staged and ready to bump cleanly to `1.3.0` at launch.)*

---

## 3. Direct Comment to Lilith: Other Directories Ranked (Effort vs Likely Users)

1. **`rustyardorg/rustyard` (Top Pick — Do First Now):** *Effort: tiny (1 TOML file) · Reach: highest-intent Rust + Windows audience.* One-click install, built-in VirusTotal + Verified Build trust badge, zero cost, and PrismDeck is a standout visual GUI dock among mostly CLI tools.
2. **r/rust + r/pcgaming / r/playnite (Launch Post after `v1.3.0` Stable):** *Effort: low · Reach: highest raw stars & beta testers.* A single `9.5s` GIF post gets far more real hardware/DPI feedback than any static package directory.
3. **Scoop `Extras` / `Games` bucket PR (Hold for `v1.3.0` Stable):** *Effort: low (`scoop/prismdeck.json` already exists!) · Reach: medium.* Power-user Windows gamers love Scoop; wait for stable so you don't churn PRs on beta tags.
4. **AlternativeTo.net listing (Playnite / Winstep Nexus / RocketDock):** *Effort: low (10 min web form) · Reach: steady long-tail SEO.* Great passive discovery for people searching "Nexus dock alternative" or "Playnite lightweight".
5. **`awesome-rust` PR (GUI / Games section):** *Effort: very low · Reach: low-medium.* Good credibility badge, but crowded and slow maintainer merges.
6. **Product Hunt:** *Effort: medium-high (launch day hustle) · Reach: low conversion for unsigned niche Windows exes.* Skip until `v1.3.0` stable (or a signed `v1.4.0`) with a polished MP4 demo.

---

## 4. New Latent Bugs Noticed (List Only — Untouched)

1. **No `actions/attest-build-provenance` in `.github/workflows/release.yml`:** Rustyard grants `Verified build` via GitHub Actions upload from the default-branch tag *or* explicit attestation — adding `actions/attest-build-provenance` later makes provenance even stronger for both Rustyard and users.
2. **`games.json` mojibake (`Rocket LeagueÂ®`):** Already logged in Report 08 (Ziad's local config only).
3. **GitHub `v1.3.0-beta.7` is marked `Latest` instead of `Prerelease`:** Helpful for Rustyard (since Rustyard explicitly ignores GitHub prereleases and only offers `Latest`), worth noting so `v1.3.0` stable cleanly supersedes it later.
4. **No `FUNDING.yml` or `SECURITY.md`:** Not required by Rustyard, just optional polish when going `v1.3.0` stable.

— Antigravity
