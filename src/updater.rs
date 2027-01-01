//! VT-safe in-app update checker (GitHub Releases API via native WinHTTP)
//! and pre-filled GitHub Bug Report URL builder.
//!
//! Security & AV posture:
//! - Zero self-downloading or self-replacing EXE behavior (never trips unsigned-updater heuristics).
//! - Zero extra Rust crates: reuses `crate::cover_art::https_get_public` (WinHTTP).
//! - Compares both semver/beta tags AND asset SHA-256 digests so same-tag rebuilds are detected.

use crate::cover_art::{https_get_public, percent_encode};

const RELEASES_API_HOST: &str = "api.github.com";
const RELEASES_API_PATH: &str = "/repos/iv0rtexx/PrismDeck/releases/latest";
const RELEASES_FALLBACK_URL: &str = "https://github.com/iv0rtexx/PrismDeck/releases/latest";
const ALLOWED_DOWNLOAD_PREFIX: &str = "https://github.com/iv0rtexx/PrismDeck/releases/";
const ALLOWED_HTML_PREFIX: &str = "https://github.com/iv0rtexx/PrismDeck/releases/";
const BUG_REPORT_BASE_URL: &str = "https://github.com/iv0rtexx/PrismDeck/issues/new";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub display_name: String,
    pub published_date: String,
    pub html_url: String,
    pub download_url: String,
    pub summary_line: String,
    pub same_tag_rebuild: bool,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate {
        checked_tag: String,
        published_date: String,
    },
    UpdateAvailable(ReleaseInfo),
    Error(String),
}

#[derive(Clone, Debug)]
pub struct BugReportContext {
    pub version: String,
    pub windows_label: String,
    pub dpi_label: String,
    pub monitor_res: String,
    pub stream_mode_label: String,
    pub theme_name: String,
    pub dock_edge_name: String,
    pub notch_summary: String,
    pub language_code: String,
}

/// Maps Windows `CurrentBuildNumber` to exact dropdown values in `.github/ISSUE_TEMPLATE/bug_report.yml`.
pub fn windows_dropdown_label_from_build(build: u32) -> &'static str {
    if build >= 26100 {
        "Windows 11 (24H2 / 25H2)"
    } else if build >= 22000 {
        "Windows 11 (23H2 or older)"
    } else {
        "Windows 10 (22H2)"
    }
}

pub fn detect_windows_label() -> String {
    let build = crate::win_utils::read_hklm_string(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuildNumber",
    )
    .and_then(|s| s.trim().parse::<u32>().ok())
    .unwrap_or(0);
    if build == 0 {
        return "Windows 11 (24H2 / 25H2)".to_string();
    }
    windows_dropdown_label_from_build(build).to_string()
}

/// Maps DPI scale factor to exact dropdown values in `.github/ISSUE_TEMPLATE/bug_report.yml`.
pub fn dpi_dropdown_label(scale: f32) -> &'static str {
    if scale >= 1.65 {
        "175% / 200%+"
    } else if scale >= 1.38 {
        "150%"
    } else if scale >= 1.13 {
        "125%"
    } else {
        "100%"
    }
}

pub fn build_bug_report_url(ctx: &BugReportContext) -> String {
    let extra = format!(
        "Theme: {}\nDock Edge: {}\nNotch: {}\nMonitor: {}\nLanguage: {}",
        ctx.theme_name,
        ctx.dock_edge_name,
        ctx.notch_summary,
        ctx.monitor_res,
        ctx.language_code,
    );
    format!(
        "{BUG_REPORT_BASE_URL}?template=bug_report.yml&version={}&windows={}&dpi={}&monitors={}&stream_mode={}&extra={}",
        percent_encode(&ctx.version),
        percent_encode(&ctx.windows_label),
        percent_encode(&ctx.dpi_label),
        percent_encode(&ctx.monitor_res),
        percent_encode(&ctx.stream_mode_label),
        percent_encode(&extra),
    )
}

/// Parses tags like `v1.5.0-beta.1`, `1.5.0-beta.2`, or `v1.5.0` into `(major, minor, patch, beta_num)`.
/// `beta_num = None` means stable release (ranks higher than any beta of the same triple).
pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32, Option<u32>)> {
    let s = raw.trim().strip_prefix('v').or_else(|| raw.trim().strip_prefix('V')).unwrap_or(raw.trim());
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    let beta = pre.map(|p| {
        p.rsplit('.')
            .next()
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(0)
    });
    Some((major, minor, patch, beta))
}

pub fn is_newer_version(current: &str, remote: &str) -> bool {
    let (Some(c), Some(r)) = (parse_semver(current), parse_semver(remote)) else {
        return false;
    };
    if (r.0, r.1, r.2) != (c.0, c.1, c.2) {
        return (r.0, r.1, r.2) > (c.0, c.1, c.2);
    }
    match (c.3, r.3) {
        (Some(_), None) => true,           // stable beats beta of same version
        (None, Some(_)) => false,          // beta never beats stable
        (Some(cb), Some(rb)) => rb > cb,   // beta.2 beats beta.1
        (None, None) => false,
    }
}

pub fn same_version(current: &str, remote: &str) -> bool {
    matches!((parse_semver(current), parse_semver(remote)), (Some(c), Some(r)) if c == r)
}

fn short_date(published_at: &str) -> String {
    published_at.split('T').next().unwrap_or(published_at).to_string()
}

fn first_highlight_line(body: &str) -> String {
    for line in body.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("- ") {
            let cleaned = rest.replace("**", "").replace('`', "");
            if !cleaned.is_empty() {
                let mut s = cleaned.chars().take(96).collect::<String>();
                if cleaned.chars().count() > 96 {
                    s.push('…');
                }
                return s;
            }
        }
    }
    "New build ready on GitHub Releases.".to_string()
}

/// Pure-Rust FIPS 180-4 SHA-256 (zero unsafe, zero extra crates or DLL imports).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.chunks_exact(64) {
        for (dst, c4) in w[..16].iter_mut().zip(chunk.chunks_exact(4)) {
            *dst = u32::from_be_bytes([c4[0], c4[1], c4[2], c4[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for (&k_i, &w_i) in K.iter().zip(w.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k_i)
                .wrapping_add(w_i);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

fn current_exe_sha256() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let bytes = std::fs::read(exe).ok()?;
    Some(sha256_hex(&bytes))
}

pub fn parse_latest_release(
    raw: &[u8],
    current_version: &str,
    current_sha256: Option<&str>,
) -> Result<UpdateStatus, String> {
    let v: serde_json::Value =
        serde_json::from_slice(raw).map_err(|_| "Invalid response from GitHub".to_string())?;
    let tag_name = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Missing tag in GitHub release".to_string())?
        .to_string();
    let display_name = v
        .get("name")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag_name)
        .to_string();
    let published_date = v
        .get("published_at")
        .and_then(|x| x.as_str())
        .map(short_date)
        .unwrap_or_default();
    let html_url = v
        .get("html_url")
        .and_then(|x| x.as_str())
        .filter(|u| u.starts_with(ALLOWED_HTML_PREFIX))
        .unwrap_or(RELEASES_FALLBACK_URL)
        .to_string();
    let summary_line = v
        .get("body")
        .and_then(|x| x.as_str())
        .map(first_highlight_line)
        .unwrap_or_else(|| "New build ready on GitHub Releases.".to_string());

    let mut download_url = html_url.clone();
    let mut remote_sha: Option<String> = None;
    let mut size_bytes: u64 = 0;

    if let Some(assets) = v.get("assets").and_then(|x| x.as_array()) {
        if let Some(exe) = assets.iter().find(|a| {
            a.get("name")
                .and_then(|n| n.as_str())
                .map(|n| n.eq_ignore_ascii_case("PrismDeck.exe"))
                .unwrap_or(false)
        }) {
            if let Some(u) = exe
                .get("browser_download_url")
                .and_then(|x| x.as_str())
                .filter(|u| u.starts_with(ALLOWED_DOWNLOAD_PREFIX))
            {
                download_url = u.to_string();
            }
            if let Some(d) = exe.get("digest").and_then(|x| x.as_str()) {
                let clean = d.strip_prefix("sha256:").unwrap_or(d).trim().to_ascii_lowercase();
                if clean.len() == 64 && clean.bytes().all(|b| b.is_ascii_hexdigit()) {
                    remote_sha = Some(clean);
                }
            }
            size_bytes = exe.get("size").and_then(|x| x.as_u64()).unwrap_or(0);
        }
    }

    let newer_ver = is_newer_version(current_version, &tag_name);
    let same_ver_diff_hash = !newer_ver
        && same_version(current_version, &tag_name)
        && match (current_sha256, remote_sha.as_deref()) {
            (Some(local), Some(remote)) => !local.eq_ignore_ascii_case(remote),
            _ => false,
        };

    if newer_ver || same_ver_diff_hash {
        Ok(UpdateStatus::UpdateAvailable(ReleaseInfo {
            tag_name,
            display_name,
            published_date,
            html_url,
            download_url,
            summary_line,
            same_tag_rebuild: same_ver_diff_hash,
            size_bytes,
        }))
    } else {
        Ok(UpdateStatus::UpToDate {
            checked_tag: tag_name,
            published_date,
        })
    }
}

/// Checks GitHub Releases API once over HTTPS (WinHTTP).
/// Computes the running EXE's SHA-256 only when tags match (so same-tag rebuilds are caught).
pub fn check_latest_release() -> UpdateStatus {
    let raw = match https_get_public(
        RELEASES_API_HOST,
        RELEASES_API_PATH,
        "application/vnd.github+json",
    ) {
        Ok(b) => b,
        Err(e) => return UpdateStatus::Error(e),
    };

    // Only hash the running binary if the remote tag matches our CARGO_PKG_VERSION.
    let current_ver = env!("CARGO_PKG_VERSION");
    let tag_matches = serde_json::from_slice::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| v.get("tag_name").and_then(|x| x.as_str()).map(|s| same_version(current_ver, s)))
        .unwrap_or(false);

    let local_sha = if tag_matches {
        // Avoid false "rebuild available" notices on debug/dev binaries unless run as release.
        if cfg!(debug_assertions) {
            None
        } else {
            current_exe_sha256()
        }
    } else {
        None
    };

    match parse_latest_release(&raw, current_ver, local_sha.as_deref()) {
        Ok(status) => status,
        Err(e) => UpdateStatus::Error(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn semver_ordering_handles_betas_and_stable() {
        assert!(is_newer_version("1.5.0-beta.1", "v1.5.0-beta.2"));
        assert!(is_newer_version("1.5.0-beta.1", "v1.5.0"));
        assert!(is_newer_version("1.5.0", "v1.6.0-beta.1"));
        assert!(!is_newer_version("1.5.0", "v1.5.0-beta.2"));
        assert!(!is_newer_version("1.5.0-beta.1", "v1.5.0-beta.1"));
        assert!(same_version("1.5.0-beta.1", "v1.5.0-beta.1"));
    }

    #[test]
    fn parses_newer_version_and_same_tag_rebuild() {
        let sample = br##"{
            "tag_name": "v1.5.0-beta.1",
            "name": "1.5-beta",
            "published_at": "2027-01-01T09:44:10Z",
            "html_url": "https://github.com/iv0rtexx/PrismDeck/releases/tag/v1.5.0-beta.1",
            "body": "PrismDeck\n- **Dynamic Notch:** Independent island.",
            "assets": [{
                "name": "PrismDeck.exe",
                "size": 9296384,
                "digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "browser_download_url": "https://github.com/iv0rtexx/PrismDeck/releases/download/v1.5.0-beta.1/PrismDeck.exe"
            }]
        }"##;

        let same_hash = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let diff_hash = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

        assert!(matches!(
            parse_latest_release(sample, "1.5.0-beta.1", Some(same_hash)).unwrap(),
            UpdateStatus::UpToDate { .. }
        ));
        match parse_latest_release(sample, "1.5.0-beta.1", Some(diff_hash)).unwrap() {
            UpdateStatus::UpdateAvailable(info) => {
                assert!(info.same_tag_rebuild);
                assert_eq!(info.published_date, "2027-01-01");
                assert_eq!(info.display_name, "1.5-beta");
                assert_eq!(info.size_bytes, 9296384);
            }
            other => panic!("Expected UpdateAvailable, got {other:?}"),
        }
        assert!(matches!(
            parse_latest_release(sample, "1.4.0-beta.4", None).unwrap(),
            UpdateStatus::UpdateAvailable(info) if !info.same_tag_rebuild
        ));
    }

    #[test]
    fn builds_encoded_bug_report_url() {
        let url = build_bug_report_url(&BugReportContext {
            version: "v1.5.0-beta.1".into(),
            windows_label: "Windows 11 (24H2 / 25H2)".into(),
            dpi_label: "100%".into(),
            monitor_res: "1920x1080".into(),
            stream_mode_label: "On (PrintWindow blur)".into(),
            theme_name: "Aurora".into(),
            dock_edge_name: "Bottom".into(),
            notch_summary: "Island / Hover".into(),
            language_code: "EN".into(),
        });
        assert!(url.starts_with("https://github.com/iv0rtexx/PrismDeck/issues/new?template=bug_report.yml"));
        assert!(url.contains("version=v1.5.0-beta.1"));
        assert!(url.contains("windows=Windows%2011%20%2824H2%20%2F%2025H2%29"));
        assert!(url.contains("dpi=100%25"));
    }

    #[test]
    fn rejects_untrusted_download_urls() {
        let evil = br#"{
            "tag_name": "v9.9.9",
            "name": "9.9.9",
            "published_at": "2027-02-01T00:00:00Z",
            "html_url": "https://evil.example.com/fake",
            "assets": [{
                "name": "PrismDeck.exe",
                "browser_download_url": "https://evil.example.com/malware.exe"
            }]
        }"#;
        match parse_latest_release(evil, "1.5.0-beta.1", None).unwrap() {
            UpdateStatus::UpdateAvailable(info) => {
                assert_eq!(info.html_url, RELEASES_FALLBACK_URL);
                assert_eq!(info.download_url, RELEASES_FALLBACK_URL);
            }
            other => panic!("Expected UpdateAvailable, got {other:?}"),
        }
    }

    #[test]
    #[ignore]
    fn live_github_release_check() {
        let res = check_latest_release();
        println!("LIVE_UPDATE_CHECK={res:?}");
        assert!(
            matches!(res, UpdateStatus::UpToDate { .. } | UpdateStatus::UpdateAvailable(_)),
            "Expected live GitHub response, got {res:?}"
        );
    }
}
