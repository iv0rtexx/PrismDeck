use crate::icons::{apply_custom_icon_bytes, ExtractedIcon};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen,
    WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

const MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024;

fn url_encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn winhttp_get(url: &str, bearer_token: Option<&str>) -> Result<Vec<u8>, String> {
    unsafe {
        let url_w: Vec<u16> = url.encode_utf16().collect();
        let mut host_buf = vec![0u16; 256];
        let mut path_buf = vec![0u16; 2048];
        let mut comps = URL_COMPONENTS {
            dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
            lpszHostName: windows::core::PWSTR(host_buf.as_mut_ptr()),
            dwHostNameLength: host_buf.len() as u32,
            lpszUrlPath: windows::core::PWSTR(path_buf.as_mut_ptr()),
            dwUrlPathLength: path_buf.len() as u32,
            ..Default::default()
        };
        WinHttpCrackUrl(&url_w, 0, &mut comps).map_err(|e| format!("Invalid URL: {e}"))?;

        let host = String::from_utf16_lossy(&host_buf[..comps.dwHostNameLength as usize]);
        let path = String::from_utf16_lossy(&path_buf[..comps.dwUrlPathLength as usize]);
        let is_https = comps.nScheme
            == windows::Win32::Networking::WinHttp::WINHTTP_INTERNET_SCHEME(2); // INTERNET_SCHEME_HTTPS

        let session = WinHttpOpen(
            w!("PrismDeck/1.3"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }

        let host_h = HSTRING::from(&host);
        let connect = WinHttpConnect(session, PCWSTR(host_h.as_ptr()), comps.nPort, 0);
        if connect.is_null() {
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpConnect failed".to_string());
        }

        let path_h = HSTRING::from(&path);
        let flags = if is_https { WINHTTP_FLAG_SECURE } else { Default::default() };
        let request = WinHttpOpenRequest(
            connect,
            w!("GET"),
            PCWSTR(path_h.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if request.is_null() {
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed".to_string());
        }

        let result = (|| -> Result<Vec<u8>, String> {
            if let Some(tok) = bearer_token {
                let hdr: Vec<u16> = format!("Authorization: Bearer {}\r\n", tok.trim())
                    .encode_utf16()
                    .collect();
                let _ = WinHttpAddRequestHeaders(request, &hdr, WINHTTP_ADDREQ_FLAG_ADD);
            }

            WinHttpSendRequest(request, None, None, 0, 0, 0)
                .map_err(|e| format!("Network send failed: {e}"))?;
            WinHttpReceiveResponse(request, std::ptr::null_mut())
                .map_err(|e| format!("Network receive failed: {e}"))?;

            let mut status_code: u32 = 0;
            let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
            WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&mut status_code as *mut u32).cast()),
                &mut status_len,
                std::ptr::null_mut(),
            )
            .map_err(|e| format!("Query status failed: {e}"))?;

            if status_code == 401 || status_code == 403 {
                return Err("Invalid SteamGridDB API key".to_string());
            }
            if status_code != 200 {
                return Err(format!("HTTP {status_code}"));
            }

            let mut body = Vec::new();
            loop {
                let mut avail: u32 = 0;
                WinHttpQueryDataAvailable(request, &mut avail)
                    .map_err(|e| format!("Read check failed: {e}"))?;
                if avail == 0 {
                    break;
                }
                if body.len().saturating_add(avail as usize) > MAX_RESPONSE_BYTES {
                    return Err("Response too large".to_string());
                }
                let mut chunk = vec![0u8; avail as usize];
                let mut read: u32 = 0;
                WinHttpReadData(request, chunk.as_mut_ptr().cast(), avail, &mut read)
                    .map_err(|e| format!("Read data failed: {e}"))?;
                if read == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
            }
            Ok(body)
        })();

        let _ = WinHttpCloseHandle(request);
        let _ = WinHttpCloseHandle(connect);
        let _ = WinHttpCloseHandle(session);
        result
    }
}

/// Strictly opt-in SteamGridDB icon fetch. Only ever called when the user has manually
/// entered an API key and explicitly clicked "Fetch Icon (SteamGridDB)".
pub fn fetch_game_icon(api_key: &str, game_title: &str, entry_id: &str) -> Result<ExtractedIcon, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("No SteamGridDB API key set".to_string());
    }

    let search_url = format!(
        "https://www.steamgriddb.com/api/v2/search/autocomplete/{}",
        url_encode_segment(game_title.trim())
    );
    let search_bytes = winhttp_get(&search_url, Some(key))?;
    let search_json: serde_json::Value =
        serde_json::from_slice(&search_bytes).map_err(|e| format!("Bad search JSON: {e}"))?;
    let game_id = search_json
        .get("data")
        .and_then(|d| d.as_array())
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("id"))
        .and_then(|id| id.as_u64())
        .ok_or_else(|| format!("No SteamGridDB match for \"{game_title}\""))?;

    // Prefer dedicated icons; fall back to square grids if no icon exists
    let icons_url = format!("https://www.steamgriddb.com/api/v2/icons/game/{game_id}");
    let icon_img_url = pick_image_url(&icons_url, key).or_else(|_| {
        let grids_url = format!(
            "https://www.steamgriddb.com/api/v2/grids/game/{game_id}?dimensions=512x512,1024x1024"
        );
        pick_image_url(&grids_url, key)
    })?;

    let img_bytes = winhttp_get(&icon_img_url, None)?;
    apply_custom_icon_bytes(entry_id, &img_bytes)
}

fn pick_image_url(endpoint: &str, key: &str) -> Result<String, String> {
    let bytes = winhttp_get(endpoint, Some(key))?;
    let json: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("Bad API JSON: {e}"))?;
    let arr = json
        .get("data")
        .and_then(|d| d.as_array())
        .ok_or_else(|| "No icons available".to_string())?;
    for item in arr {
        for field in ["thumb", "url"] {
            if let Some(u) = item.get(field).and_then(|v| v.as_str()) {
                let lower = u.to_ascii_lowercase();
                if lower.ends_with(".png")
                    || lower.ends_with(".ico")
                    || lower.ends_with(".jpg")
                    || lower.ends_with(".jpeg")
                {
                    return Ok(u.to_string());
                }
            }
        }
    }
    Err("No compatible PNG/ICO/JPG icon found".to_string())
}
