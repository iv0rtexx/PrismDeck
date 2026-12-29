//! Strictly opt-in, 100% local Discord Rich Presence via Windows Named Pipe
//! (`\\.\pipe\discord-ipc-0`..`9`). Zero network/internet requests from PrismDeck.
//!
//! Architecture:
//! - A single persistent background worker thread owns the open `File` handle for
//!   the entire duration a tracked game is running (Discord clears presence immediately
//!   if the IPC pipe handle is closed!).
//! - Uses exact little-endian framing `[opcode: u32 LE][payload_len: u32 LE][UTF-8 JSON]`.
//! - Performs Opcode `0` (`HANDSHAKE`) with the configured Discord Application ID
//!   (default `"1587560500147781873"`), reads & verifies the `READY` response frame,
//!   then sends Opcode `1` (`SET_ACTIVITY`) and reads its response frame.
//! - Supports live client ID switching (reconnects the local pipe seamlessly if a game
//!   is running) and clean worker thread shutdown on app quit.
//! - Appends timestamped diagnostic lines to `%LOCALAPPDATA%\PrismDeck\discord_rpc.log`.

use crate::storage::{app_local_data_dir, now_unix};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, OnceLock};

pub const DEFAULT_DISCORD_CLIENT_ID: &str = "1587560500147781873";

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const MAX_FRAME_BYTES: usize = 256 * 1024;

enum RpcCommand {
    SetClientId(String),
    SetActivity { title: String, start_unix: u64 },
    Clear,
    Shutdown,
}

static RPC_TX: OnceLock<mpsc::Sender<RpcCommand>> = OnceLock::new();
static NONCE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Validates that `raw` is a valid numeric Discord Snowflake (17–20 ASCII digits).
pub fn validate_discord_app_id(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Application ID cannot be empty");
    }
    if !(17..=20).contains(&trimmed.len()) || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Must be a 17-20 digit numeric Discord Snowflake ID");
    }
    Ok(trimmed.to_string())
}

/// Returns the effective Discord Client ID (validated custom ID, or default).
pub fn effective_client_id(configured: &str) -> String {
    validate_discord_app_id(configured).unwrap_or_else(|_| DEFAULT_DISCORD_CLIENT_ID.to_string())
}

fn next_nonce(tag: &str) -> String {
    let seq = NONCE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("pd-{tag}-{seq}-{}", now_unix())
}

fn log_rpc(msg: &str) {
    let dir = app_local_data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("discord_rpc.log");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{}] {}", now_unix(), msg);
    }
}

pub fn encode_frame(opcode: u32, payload: &str) -> Vec<u8> {
    let bytes = payload.as_bytes();
    let mut out = Vec::with_capacity(8 + bytes.len());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

pub fn write_frame<W: Write>(writer: &mut W, opcode: u32, payload: &str) -> std::io::Result<()> {
    let frame = encode_frame(opcode, payload);
    writer.write_all(&frame)?;
    writer.flush()
}

pub fn read_frame<R: Read>(reader: &mut R) -> std::io::Result<(u32, String)> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > MAX_FRAME_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("discord ipc frame too large: {len}"),
        ));
    }
    let mut buf = vec![0u8; len];
    if len > 0 {
        reader.read_exact(&mut buf)?;
    }
    Ok((opcode, String::from_utf8_lossy(&buf).into_owned()))
}

pub fn handshake_payload(client_id: &str) -> String {
    serde_json::json!({
        "v": 1,
        "client_id": client_id
    })
    .to_string()
}

pub fn is_ready_handshake(response_json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(response_json)
        .ok()
        .and_then(|v| v.get("evt").and_then(|e| e.as_str()).map(|s| s == "READY"))
        .unwrap_or(false)
}

pub fn set_activity_payload(pid: u32, title: &str, start_unix: u64, nonce: &str) -> String {
    serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": {
                "details": title,
                "state": "Playing via PrismDeck",
                "timestamps": {
                    "start": start_unix
                },
                "assets": {
                    "large_image": "prismdeck_logo",
                    "large_text": "PrismDeck"
                }
            }
        },
        "nonce": nonce
    })
    .to_string()
}

pub fn clear_activity_payload(pid: u32, nonce: &str) -> String {
    serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": null
        },
        "nonce": nonce
    })
    .to_string()
}

fn connect_local_pipe(client_id: &str) -> Option<File> {
    let mut last_err: Option<String> = None;
    for idx in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{idx}");
        match OpenOptions::new().read(true).write(true).open(&path) {
            Ok(mut file) => {
                log_rpc(&format!("connected pipe {path} (client_id={client_id})"));
                let hs = handshake_payload(client_id);
                if let Err(e) = write_frame(&mut file, OP_HANDSHAKE, &hs) {
                    log_rpc(&format!("handshake write failed on {path}: {e}"));
                    continue;
                }
                match read_frame(&mut file) {
                    Ok((op, body)) => {
                        let preview: String = body.chars().take(240).collect();
                        log_rpc(&format!("handshake response (op={op}): {preview}"));
                        if is_ready_handshake(&body) {
                            return Some(file);
                        }
                        log_rpc(&format!("handshake did not return READY on {path}"));
                    }
                    Err(e) => {
                        log_rpc(&format!("handshake read failed on {path}: {e}"));
                    }
                }
            }
            Err(e) => {
                last_err = Some(format!("{path}: {e}"));
            }
        }
    }
    if let Some(err) = last_err {
        log_rpc(&format!("no discord-ipc pipe available (last: {err})"));
    }
    None
}

fn send_set_activity(pipe: &mut File, title: &str, start_unix: u64) -> std::io::Result<()> {
    let payload = set_activity_payload(std::process::id(), title, start_unix, &next_nonce("set"));
    write_frame(pipe, OP_FRAME, &payload)?;
    let (op, body) = read_frame(pipe)?;
    let preview: String = body.chars().take(240).collect();
    log_rpc(&format!("SET_ACTIVITY response (op={op}): {preview}"));
    Ok(())
}

fn clear_and_drop_pipe(pipe: &mut Option<File>) {
    if let Some(mut p) = pipe.take() {
        let payload = clear_activity_payload(std::process::id(), &next_nonce("clr"));
        match write_frame(&mut p, OP_FRAME, &payload) {
            Ok(()) => {
                if let Ok((op, body)) = read_frame(&mut p) {
                    let preview: String = body.chars().take(160).collect();
                    log_rpc(&format!("CLEAR response (op={op}): {preview}"));
                }
            }
            Err(e) => {
                log_rpc(&format!("CLEAR write failed: {e}"));
            }
        }
        log_rpc("closed discord-ipc pipe");
    }
}

fn worker_loop(rx: mpsc::Receiver<RpcCommand>) {
    let mut pipe: Option<File> = None;
    let mut client_id = DEFAULT_DISCORD_CLIENT_ID.to_string();
    let mut last_activity: Option<(String, u64)> = None;

    while let Ok(cmd) = rx.recv() {
        match cmd {
            RpcCommand::SetClientId(new_id) => {
                let eff = effective_client_id(&new_id);
                if eff != client_id {
                    client_id = eff;
                    log_rpc(&format!("updated discord client_id to {client_id}"));
                    if pipe.is_some() {
                        clear_and_drop_pipe(&mut pipe);
                        if let Some((ref title, start_unix)) = last_activity {
                            if let Some(mut fresh) = connect_local_pipe(&client_id) {
                                if send_set_activity(&mut fresh, title, start_unix).is_ok() {
                                    pipe = Some(fresh);
                                }
                            }
                        }
                    }
                }
            }
            RpcCommand::SetActivity { title, start_unix } => {
                last_activity = Some((title.clone(), start_unix));
                if pipe.is_none() {
                    pipe = connect_local_pipe(&client_id);
                }
                let mut ok = false;
                if let Some(ref mut p) = pipe {
                    match send_set_activity(p, &title, start_unix) {
                        Ok(()) => ok = true,
                        Err(e) => {
                            log_rpc(&format!("SET_ACTIVITY failed, reconnecting: {e}"));
                            pipe = None;
                        }
                    }
                }
                if !ok && pipe.is_none() {
                    if let Some(mut fresh) = connect_local_pipe(&client_id) {
                        match send_set_activity(&mut fresh, &title, start_unix) {
                            Ok(()) => pipe = Some(fresh),
                            Err(e) => {
                                log_rpc(&format!("SET_ACTIVITY retry failed: {e}"));
                            }
                        }
                    }
                }
            }
            RpcCommand::Clear => {
                last_activity = None;
                clear_and_drop_pipe(&mut pipe);
            }
            RpcCommand::Shutdown => {
                clear_and_drop_pipe(&mut pipe);
                break;
            }
        }
    }
}

fn sender() -> &'static mpsc::Sender<RpcCommand> {
    RPC_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("prismdeck-discord-ipc".to_string())
            .spawn(move || worker_loop(rx));
        tx
    })
}

/// Updates the active Discord Application ID; reconnects live if a game is currently active.
pub fn set_client_id_async(client_id: String) {
    let _ = sender().send(RpcCommand::SetClientId(client_id));
}

/// Updates local Discord desktop client Rich Presence asynchronously (never blocks UI).
/// Holds the Named Pipe open on the persistent worker thread until `clear_activity_async`.
pub fn set_activity_async(title: String, start_unix: u64) {
    let _ = sender().send(RpcCommand::SetActivity { title, start_unix });
}

/// Clears Discord Rich Presence (`activity: null`) and closes the local IPC pipe asynchronously.
pub fn clear_activity_async() {
    if let Some(tx) = RPC_TX.get() {
        let _ = tx.send(RpcCommand::Clear);
    }
}

/// Clears presence, closes the pipe, and terminates the persistent IPC worker thread cleanly.
pub fn shutdown_async() {
    if let Some(tx) = RPC_TX.get() {
        let _ = tx.send(RpcCommand::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn little_endian_frame_round_trips() {
        let payload = handshake_payload(DEFAULT_DISCORD_CLIENT_ID);
        let bytes = encode_frame(OP_HANDSHAKE, &payload);
        assert_eq!(&bytes[0..4], &0u32.to_le_bytes());
        assert_eq!(&bytes[4..8], &(payload.len() as u32).to_le_bytes());
        assert_eq!(&bytes[8..], payload.as_bytes());

        let mut cursor = Cursor::new(bytes);
        let (op, decoded) = read_frame(&mut cursor).expect("decode frame");
        assert_eq!(op, OP_HANDSHAKE);
        assert_eq!(decoded, payload);
    }

    #[test]
    fn handshake_and_ready_check_match_discord_ipc_spec() {
        let hs: serde_json::Value =
            serde_json::from_str(&handshake_payload("1587560500147781873"))
                .expect("valid handshake json");
        assert_eq!(hs["v"], 1);
        assert_eq!(hs["client_id"], "1587560500147781873");

        assert!(is_ready_handshake(
            r#"{"cmd":"DISPATCH","data":{"v":1},"evt":"READY","nonce":null}"#
        ));
        assert!(!is_ready_handshake(
            r#"{"cmd":"DISPATCH","evt":"ERROR","data":{"code":4000}}"#
        ));
        assert!(!is_ready_handshake("not json"));
    }

    #[test]
    fn set_and_clear_activity_payloads_have_required_fields() {
        let raw = set_activity_payload(4242, "Rainbow Six Siege", 1_700_000_000, "n-1");
        let v: serde_json::Value = serde_json::from_str(&raw).expect("valid set json");
        assert_eq!(v["cmd"], "SET_ACTIVITY");
        assert_eq!(v["nonce"], "n-1");
        assert_eq!(v["args"]["pid"], 4242);
        assert_eq!(v["args"]["activity"]["details"], "Rainbow Six Siege");
        assert_eq!(v["args"]["activity"]["state"], "Playing via PrismDeck");
        assert_eq!(v["args"]["activity"]["timestamps"]["start"], 1_700_000_000);
        assert_eq!(v["args"]["activity"]["assets"]["large_image"], "prismdeck_logo");
        assert_eq!(v["args"]["activity"]["assets"]["large_text"], "PrismDeck");

        let clr_raw = clear_activity_payload(4242, "n-2");
        let clr: serde_json::Value = serde_json::from_str(&clr_raw).expect("valid clear json");
        assert_eq!(clr["cmd"], "SET_ACTIVITY");
        assert_eq!(clr["args"]["pid"], 4242);
        assert!(clr["args"]["activity"].is_null());
    }

    #[test]
    fn validates_discord_snowflake_app_ids() {
        assert_eq!(
            validate_discord_app_id("1587560500147781873"),
            Ok("1587560500147781873".to_string())
        );
        assert_eq!(
            validate_discord_app_id("  12345678901234567  "),
            Ok("12345678901234567".to_string())
        );
        assert!(validate_discord_app_id("").is_err());
        assert!(validate_discord_app_id("1234567890123456").is_err()); // 16 digits
        assert!(validate_discord_app_id("123456789012345678901").is_err()); // 21 digits
        assert!(validate_discord_app_id("12345678901234567a").is_err()); // non-digit
        assert_eq!(effective_client_id(""), DEFAULT_DISCORD_CLIENT_ID);
        assert_eq!(
            effective_client_id("987654321098765432"),
            "987654321098765432"
        );
    }
}
