//! Opt-in SteamGridDB cover art / icon lookup using native Windows WinHTTP.
//! ZERO background calls and ZERO extra Rust networking crates:
//! only invoked when the user supplies their own API key and clicks "Fetch Cover Art".

use std::ffi::c_void;
use std::ptr;
use windows::core::{s, w, PCWSTR};
use windows::Win32::System::LibraryLoader::GetProcAddress;

type HInternet = *mut c_void;

type WinHttpOpenFn = unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, u32) -> HInternet;
type WinHttpConnectFn = unsafe extern "system" fn(HInternet, PCWSTR, u16, u32) -> HInternet;
type WinHttpOpenRequestFn =
    unsafe extern "system" fn(HInternet, PCWSTR, PCWSTR, PCWSTR, PCWSTR, *const PCWSTR, u32) -> HInternet;
type WinHttpSendRequestFn =
    unsafe extern "system" fn(HInternet, PCWSTR, u32, *const c_void, u32, u32, usize) -> i32;
type WinHttpReceiveResponseFn = unsafe extern "system" fn(HInternet, *mut c_void) -> i32;
type WinHttpQueryDataAvailableFn = unsafe extern "system" fn(HInternet, *mut u32) -> i32;
type WinHttpReadDataFn = unsafe extern "system" fn(HInternet, *mut c_void, u32, *mut u32) -> i32;
type WinHttpSetTimeoutsFn = unsafe extern "system" fn(HInternet, i32, i32, i32, i32) -> i32;
type WinHttpQueryHeadersFn =
    unsafe extern "system" fn(HInternet, u32, PCWSTR, *mut c_void, *mut u32, *mut u32) -> i32;
type WinHttpCloseHandleFn = unsafe extern "system" fn(HInternet) -> i32;

const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const INTERNET_DEFAULT_HTTPS_PORT: u16 = 443;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

struct WinHttp {
    open: WinHttpOpenFn,
    connect: WinHttpConnectFn,
    open_request: WinHttpOpenRequestFn,
    send_request: WinHttpSendRequestFn,
    receive_response: WinHttpReceiveResponseFn,
    query_available: WinHttpQueryDataAvailableFn,
    read_data: WinHttpReadDataFn,
    set_timeouts: Option<WinHttpSetTimeoutsFn>,
    query_headers: Option<WinHttpQueryHeadersFn>,
    close_handle: WinHttpCloseHandleFn,
}

impl WinHttp {
    fn load() -> Option<Self> {
        unsafe {
            type FarProc = unsafe extern "system" fn() -> isize;
            let lib = crate::win_utils::load_system_library(w!("winhttp.dll"))?;
            Some(Self {
                open: std::mem::transmute::<FarProc, WinHttpOpenFn>(GetProcAddress(lib, s!("WinHttpOpen"))?),
                connect: std::mem::transmute::<FarProc, WinHttpConnectFn>(GetProcAddress(lib, s!("WinHttpConnect"))?),
                open_request: std::mem::transmute::<FarProc, WinHttpOpenRequestFn>(GetProcAddress(lib, s!("WinHttpOpenRequest"))?),
                send_request: std::mem::transmute::<FarProc, WinHttpSendRequestFn>(GetProcAddress(lib, s!("WinHttpSendRequest"))?),
                receive_response: std::mem::transmute::<FarProc, WinHttpReceiveResponseFn>(GetProcAddress(lib, s!("WinHttpReceiveResponse"))?),
                query_available: std::mem::transmute::<FarProc, WinHttpQueryDataAvailableFn>(GetProcAddress(lib, s!("WinHttpQueryDataAvailable"))?),
                read_data: std::mem::transmute::<FarProc, WinHttpReadDataFn>(GetProcAddress(lib, s!("WinHttpReadData"))?),
                set_timeouts: GetProcAddress(lib, s!("WinHttpSetTimeouts"))
                    .map(|p| std::mem::transmute::<FarProc, WinHttpSetTimeoutsFn>(p)),
                query_headers: GetProcAddress(lib, s!("WinHttpQueryHeaders"))
                    .map(|p| std::mem::transmute::<FarProc, WinHttpQueryHeadersFn>(p)),
                close_handle: std::mem::transmute::<FarProc, WinHttpCloseHandleFn>(GetProcAddress(lib, s!("WinHttpCloseHandle"))?),
            })
        }
    }

    fn https_get(&self, host: &str, path: &str, bearer: Option<&str>) -> Result<Vec<u8>, String> {
        let extra = bearer.map(|k| format!("Authorization: Bearer {k}\r\nAccept: application/json\r\n"));
        self.https_get_with_headers(host, path, extra.as_deref(), 8 * 1024 * 1024)
    }

    fn https_get_with_headers(
        &self,
        host: &str,
        path: &str,
        headers: Option<&str>,
        max_bytes: usize,
    ) -> Result<Vec<u8>, String> {
        let host_w: Vec<u16> = host.encode_utf16().chain(Some(0)).collect();
        let path_w: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let ua_w: Vec<u16> = format!("PrismDeck/{}", env!("CARGO_PKG_VERSION"))
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let get_w: Vec<u16> = "GET".encode_utf16().chain(Some(0)).collect();

        let headers_w: Option<Vec<u16>> =
            headers.map(|h| h.encode_utf16().chain(Some(0)).collect());

        unsafe {
            let session = (self.open)(
                PCWSTR(ua_w.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
            if session.is_null() {
                return Err("WinHTTP open failed".into());
            }
            if let Some(set_to) = self.set_timeouts {
                let _ = set_to(session, 5000, 5000, 5000, 7000);
            }

            let conn = (self.connect)(session, PCWSTR(host_w.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0);
            if conn.is_null() {
                (self.close_handle)(session);
                return Err("WinHTTP connect failed".into());
            }

            let req = (self.open_request)(
                conn,
                PCWSTR(get_w.as_ptr()),
                PCWSTR(path_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE,
            );
            if req.is_null() {
                (self.close_handle)(conn);
                (self.close_handle)(session);
                return Err("WinHTTP request failed".into());
            }

            let (hdr_ptr, hdr_len) = match headers_w {
                Some(ref h) => (PCWSTR(h.as_ptr()), u32::MAX), // -1 = null-terminated
                None => (PCWSTR::null(), 0),
            };

            let ok_send = (self.send_request)(req, hdr_ptr, hdr_len, ptr::null(), 0, 0, 0);
            if ok_send == 0 || (self.receive_response)(req, ptr::null_mut()) == 0 {
                (self.close_handle)(req);
                (self.close_handle)(conn);
                (self.close_handle)(session);
                return Err("Network request failed".into());
            }

            if let Some(qh) = self.query_headers {
                let mut status: u32 = 0;
                let mut len: u32 = std::mem::size_of::<u32>() as u32;
                let ok_hdr = qh(
                    req,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    PCWSTR::null(),
                    (&mut status as *mut u32).cast(),
                    &mut len,
                    ptr::null_mut(),
                );
                if ok_hdr != 0 && !(200..300).contains(&status) {
                    (self.close_handle)(req);
                    (self.close_handle)(conn);
                    (self.close_handle)(session);
                    return Err(format!("HTTP {status}"));
                }
            }

            let mut out = Vec::new();
            loop {
                let mut avail: u32 = 0;
                if (self.query_available)(req, &mut avail) == 0 || avail == 0 {
                    break;
                }
                let chunk_len = avail.min(64 * 1024) as usize;
                let mut buf = vec![0u8; chunk_len];
                let mut read: u32 = 0;
                if (self.read_data)(req, buf.as_mut_ptr().cast(), chunk_len as u32, &mut read) == 0
                    || read == 0
                {
                    break;
                }
                out.extend_from_slice(&buf[..read as usize]);
                if out.len() > max_bytes {
                    break;
                }
            }

            (self.close_handle)(req);
            (self.close_handle)(conn);
            (self.close_handle)(session);
            Ok(out)
        }
    }
}

pub(crate) fn https_get_public(host: &str, path: &str, accept: &str) -> Result<Vec<u8>, String> {
    let http = WinHttp::load().ok_or_else(|| "winhttp.dll unavailable".to_string())?;
    let hdrs = format!("Accept: {accept}\r\n");
    http.https_get_with_headers(host, path, Some(&hdrs), 2 * 1024 * 1024)
}

pub(crate) fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn split_https_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    Some((host.to_string(), path.to_string()))
}

/// Fetches a square PNG/ICO icon (or fallback grid) from SteamGridDB for `title`.
/// Strictly opt-in: caller must pass a user-provided SteamGridDB API key.
pub fn fetch_cover_art(title: &str, api_key: &str) -> Result<Vec<u8>, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("Set your SteamGridDB API key first in Dock Menu".into());
    }
    let http = WinHttp::load().ok_or_else(|| "winhttp.dll unavailable".to_string())?;

    // 1. Search game ID
    let search_path = format!("/api/v2/search/autocomplete/{}", percent_encode(title));
    let search_bytes = http.https_get("www.steamgriddb.com", &search_path, Some(key))?;
    let search_json: serde_json::Value =
        serde_json::from_slice(&search_bytes).map_err(|_| "Invalid SteamGridDB response (check API key)".to_string())?;
    let game_id = search_json
        .get("data")
        .and_then(|d| d.as_array())
        .and_then(|a| a.first())
        .and_then(|item| item.get("id"))
        .and_then(|v| v.as_u64())
        .ok_or_else(|| format!("No SteamGridDB match for \"{title}\""))?;

    // 2. Try /icons first (square PNG/ICO fits dock best), then /grids 512x512
    let candidates = [
        format!("/api/v2/icons/game/{game_id}?types=static"),
        format!("/api/v2/grids/game/{game_id}?dimensions=512x512&types=static"),
        format!("/api/v2/grids/game/{game_id}?types=static"),
    ];
    let mut picked_url: Option<String> = None;
    for path in &candidates {
        if let Ok(raw) = http.https_get("www.steamgriddb.com", path, Some(key)) {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&raw) {
                if let Some(arr) = val.get("data").and_then(|d| d.as_array()) {
                    // Prefer PNG/ICO since we compile without JPEG bloat
                    if let Some(u) = arr
                        .iter()
                        .find(|item| {
                            let m = item.get("mime").and_then(|v| v.as_str()).unwrap_or("");
                            let url = item.get("url").and_then(|v| v.as_str()).unwrap_or("");
                            m == "image/png"
                                || m == "image/x-icon"
                                || url.to_ascii_lowercase().ends_with(".png")
                                || url.to_ascii_lowercase().ends_with(".ico")
                        })
                        .and_then(|item| item.get("url"))
                        .and_then(|v| v.as_str())
                    {
                        picked_url = Some(u.to_string());
                        break;
                    }
                }
            }
        }
    }

    let url = picked_url.ok_or_else(|| format!("No PNG/ICO art found for \"{title}\""))?;
    let (host, path) = split_https_url(&url).ok_or_else(|| "Unsupported image URL".to_string())?;
    let img_bytes = http.https_get(&host, &path, None)?;
    if img_bytes.len() < 128 {
        return Err("Downloaded image was empty".into());
    }
    Ok(img_bytes)
}
