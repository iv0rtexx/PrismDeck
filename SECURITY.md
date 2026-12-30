# Security Policy

## Supported Versions

Only the **latest published beta release** receives security fixes.

| Version | Supported |
| --- | --- |
| `v1.4.0-beta.4` (Latest) | Yes |
| `v1.4.0-beta.2` | Security fixes only |
| Earlier `v1.4.0-beta.*` / `v1.3.0-beta.*` / `v1.2.x` / `v1.1.x` | No |

## Reporting a Vulnerability

If you discover a security issue in PrismDeck (for example: DPAPI key handling, shortcut/URI launching, process tracking, theme pack parsing, or SteamGridDB HTTP parsing):

1. **Please do NOT post exploit details or API keys publicly in comments.**
2. Open a [GitHub Issue](https://github.com/iv0rtexx/PrismDeck/issues/new/choose) describing the affected version, OS build, and minimal reproduction steps — or report it privately if GitHub Private Vulnerability Reporting is enabled on this repository.
3. For antivirus false-positive detections, please include the **exact `SHA-256` hash** from `SHA256SUMS.txt`, the VirusTotal report link, and the flagging vendor name.

## Local Security Model

- **Offline by default:** Zero background network requests. The only network code is the opt-in `winhttp.dll` SteamGridDB lookup triggered when a user supplies an API key and clicks **Fetch Art**.
- **DPAPI secret storage:** SteamGridDB API keys are encrypted per Windows user via `CryptProtectData` at `%LOCALAPPDATA%\PrismDeck\sgdb_key.dpapi` and never written back to portable `games.json`.
- **Portable data:** `games.json` and `games.json.bak` live next to `PrismDeck.exe`.
- **Verification:** Official releases are built by GitHub Actions MSVC (`.github/workflows/release.yml`) with `SHA256SUMS.txt` and build-provenance attestation (`actions/attest-build-provenance`).
