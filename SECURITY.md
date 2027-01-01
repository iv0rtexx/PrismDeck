# Security Policy

## Supported Versions

Only the latest release receives security fixes.

| Version | Supported |
| --- | --- |
| `1.5-beta` (`v1.5.0-beta.1`) | Yes |
| Earlier beta releases | No |

## Reporting a Vulnerability

If you find a security issue in PrismDeck:

1. Please do not post exploit details or tokens publicly.
2. Open a [GitHub Issue](https://github.com/iv0rtexx/PrismDeck/issues/new/choose) with your version, Windows build, and minimal steps to reproduce — or use Private Vulnerability Reporting if enabled.
3. For antivirus false-positive reports, include the `SHA-256` hash from `SHA256SUMS.txt`, the VirusTotal link, and the flagging vendor name.

## How PrismDeck Handles Your Data

- **Local-first:** Your library and settings stay on your PC (`games.json`).
- **Optional online features:** Synced lyrics (LRCLIB), SteamGridDB cover art (only with your own API key), and Discord Voice integration (local RPC plus optional bot token) are opt-in.
- **Notifications & clipboard:** Read strictly in memory when the Dynamic Notch is active; never uploaded or saved to disk.
- **Encrypted secrets:** Optional SteamGridDB keys, Discord RPC secrets, and bot tokens are sealed per Windows user with DPAPI (`CryptProtectData`) under `%LOCALAPPDATA%\PrismDeck\`.
- **Verified builds:** Official releases are compiled on GitHub Actions MSVC with `SHA256SUMS.txt` and build-provenance attestation.
