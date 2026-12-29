# Rustyard Registry Update Draft (Prepared — DO NOT SUBMIT until Lilith & Ziad approve)

Target listing: `https://rustyard.store/apps/prismdeck/` (originally merged in PR #792 on 2026-12-29)

## Proposed Changes

1. **Fix stale VirusTotal note in Nexus comparison:**
   - Replace stale `"1/70 VirusTotal"` text with:
     `0/70 VirusTotal (GitHub-attested MSVC build, v1.3.0-beta.8+)`
   - Link: `https://www.virustotal.com/gui/file/a045fbd67afbebce0f97858fe3c9b78745b5f9836a2415dbae2be886d0acbaaf`

2. **Updated Short Tagline / Positioning:**
   > Nexus for gamers: native Rust liquid-glass dock for Windows 10/11 with `SW_HIDE` ~0% idle GPU, general app/folder/file/URL pinning, edge auto-hide, hold-to-reorder, Winstep Nexus read-only import, and full controller + Arabic/RTL support.

3. **Updated Alternatives Notes (vs. Winstep Nexus):**
   - **What PrismDeck replaces for gamers:** Fast game & app launching, general pinning (`.exe`, folders, files, `https://` URLs via drag-drop or paste), ambient screen-edge auto-hide (`~0%` hidden GPU), hold-to-reorder icons with labeled separators, multi-store PC game scanning, Xbox/PlayStation/Switch Pro controller navigation, and one-click read-only **Import from Nexus...** preview picker.
   - **Honest scope boundary:** PrismDeck does not include desktop widgets (clocks/weather/CPU meters), custom skin scripting, or multi-dock shelf workspaces.
   - **CLI / Sandbox hygiene:** Supports `--help` and `--version` with immediate exit (zero network, zero disk writes, zero GUI), System32-only `LoadLibraryExW` DLL loading, and `0/70` VirusTotal attested MSVC releases.
