# PrismDeck v1.3.0-beta.5

*(Supersedes the unpublished `v1.3.0-beta.4` build.)*

## Highlights
- **New Evolved Diamond App Icon & Banner:** Hand-cut asymmetric flat cyan/violet prism facets, white incident beam, 3 bold spectrum rays (cyan, magenta, amber) landing on a matte dock pill over dark indigo with subtle grain. All 9 Windows DPI sizes (`16..256px`) regenerated, with a simplified bold small-size render at `16/20/24px`.
- **DPAPI-Encrypted SteamGridDB API Key:** Your optional SteamGridDB key is now stored encrypted via Windows DPAPI at `%LOCALAPPDATA%\PrismDeck\sgdb_key.dpapi` — never inside portable `games.json`.
- **Fixed Dock Menu Clipping & Submenu `< Back` Shrink:** Root-caused `egui::Area`'s `400px` default height feedback loop. Every row including **`Quit PrismDeck`** now fits cleanly with zero scrollbar track on **Bottom**, **Left**, and **Right** edges — even with 2-digit game counts (`12g / 4l / 120h`) and after returning from `Glass Style & Blur...` or `SteamGridDB Key...`.
- **DPI & Portrait Monitor Viewport Clamping:** Viewport bounds now clamp cleanly to the target monitor's logical work area (`1080p @ 150%` vertical dock, narrow portrait secondary monitors).
- **Dynamic Version Strings:** Dock menu header and PE `VERSIONINFO` now both derive directly from `Cargo.toml`.
- **Clean Modular Refactor + Tests + CI:** Split `src/main.rs` (`4,801 -> 61` lines) into `app` + `ui` modules with zero behavior change; added offline `storage.rs` + viewport clamping unit tests and CI `cargo test` + non-blocking `cargo clippy`.

## Upgrade Note
- **Existing SteamGridDB API keys migrate automatically** on first launch from `games.json` into `%LOCALAPPDATA%\PrismDeck\sgdb_key.dpapi` and are scrubbed immediately from `games.json`. You do not need to re-enter your key.
- Existing `games.json` libraries, themes, hotkeys, and playtime stats carry over unchanged.

## Known Issues
- **125% / 150% DPI & mixed-DPI multi-monitor live testing** is still pending community confirmation (clamping math is unit-tested; `VP_VERT_H` clamps cleanly on `1080p @ 150%`).
- **Vertical dock (`Left`/`Right`)** clips the bottom overflowing icon abruptly when more than ~7–8 items are pinned and hides scroll chevrons while the dock menu is open.
- **Preview GIF/PNGs** in the README still show the pre-beta.5 menu string (`v1.3.0`) and will be refreshed after `beta.5` goes live.

## Verification
*(GitHub Actions automatically appends the live `SHA-256` checksum, `SHA256SUMS.txt`, and VirusTotal lookup URL on tag publish.)*
- **SHA-256 (`PrismDeck.exe`):** `<!-- filled by CI -->`
- **VirusTotal Lookup:** `<!-- filled by CI -->`
