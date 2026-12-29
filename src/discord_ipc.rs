//! Strictly opt-in, 100% local Discord Rich Presence via Windows Named Pipe
//! (`\\.\pipe\discord-ipc-0`..`9`). Zero network/internet requests from PrismDeck.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::sync::{Mutex, OnceLock};

const DISCORD_CLIENT_ID: &str = "1587560500147781873";

struct PipeState {
    pipe: Option<std::fs::File>,
}

static RPC_STATE: OnceLock<Mutex<PipeState>> = OnceLock::new();

fn write_frame(pipe: &mut std::fs::File, opcode: u32, payload: &str) -> std::io::Result<()> {
    let bytes = payload.as_bytes();
    let mut header = [0u8; 8];
    header[0..4].copy_from_slice(&opcode.to_le_bytes());
    header[4..8].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    pipe.write_all(&header)?;
    pipe.write_all(bytes)?;
    pipe.flush()
}

fn read_frame_nonfatal(pipe: &mut std::fs::File) {
    let mut header = [0u8; 8];
    if pipe.read_exact(&mut header).is_ok() {
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if len > 0 && len <= 65536 {
            let mut discard = vec![0u8; len];
            let _ = pipe.read_exact(&mut discard);
        }
    }
}

fn connect_local_pipe() -> Option<std::fs::File> {
    for idx in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{idx}");
        if let Ok(mut file) = OpenOptions::new().read(true).write(true).open(&path) {
            let hs = format!(r#"{{"v":1,"client_id":"{DISCORD_CLIENT_ID}"}}"#);
            if write_frame(&mut file, 0, &hs).is_ok() {
                read_frame_nonfatal(&mut file);
                return Some(file);
            }
        }
    }
    None
}

/// Updates local Discord desktop client Rich Presence asynchronously (never blocks UI).
pub fn set_activity_async(title: String, start_unix: u64) {
    std::thread::Builder::new()
        .name("prismdeck-discord-ipc".to_string())
        .spawn(move || {
            let lock = RPC_STATE.get_or_init(|| Mutex::new(PipeState { pipe: None }));
            let Ok(mut state) = lock.lock() else { return };
            if state.pipe.is_none() {
                state.pipe = connect_local_pipe();
            }
            let Some(ref mut pipe) = state.pipe else { return };
            let pid = std::process::id();
            let payload = serde_json::json!({
                "cmd": "SET_ACTIVITY",
                "args": {
                    "pid": pid,
                    "activity": {
                        "details": format!("Playing {title}"),
                        "state": "Launched via PrismDeck",
                        "timestamps": { "start": start_unix }
                    }
                },
                "nonce": format!("pd-{start_unix}")
            })
            .to_string();
            if write_frame(pipe, 1, &payload).is_err() {
                state.pipe = None;
            } else {
                read_frame_nonfatal(pipe);
            }
        })
        .ok();
}

/// Clears Discord Rich Presence and closes the local IPC pipe asynchronously.
pub fn clear_activity_async() {
    std::thread::Builder::new()
        .name("prismdeck-discord-ipc-clear".to_string())
        .spawn(move || {
            let Some(lock) = RPC_STATE.get() else { return };
            let Ok(mut state) = lock.lock() else { return };
            if let Some(mut pipe) = state.pipe.take() {
                let pid = std::process::id();
                let payload = serde_json::json!({
                    "cmd": "SET_ACTIVITY",
                    "args": { "pid": pid, "activity": null },
                    "nonce": "pd-clear"
                })
                .to_string();
                let _ = write_frame(&mut pipe, 1, &payload);
            }
        })
        .ok();
}
