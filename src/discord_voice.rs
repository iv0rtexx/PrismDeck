//! Real Discord Local RPC Voice Client (`\\.\pipe\discord-ipc-0..9`).
//!
//! Gives PrismDeck's Call panel **real** Discord controls directly inside Discord itself:
//! - Live voice-channel members with **real avatars** & **green speaking rings** (`SPEAKING_START`/`STOP`)
//! - **Real Discord Mute** (`SET_VOICE_SETTINGS { mute }`) — never touches Windows mic!
//! - **Real Discord Deafen** (`SET_VOICE_SETTINGS { deaf }`) — never touches Windows speakers!
//! - **Real Leave Channel** (`SELECT_VOICE_CHANNEL { channel_id: null }`) — never minimizes Discord!
//! - **Last Joined Channel persistence** + 1-click **Rejoin** (`SELECT_VOICE_CHANNEL { channel_id }`)!
//!
//! Security: `client_secret` and `access_token` are sealed with Windows DPAPI (`dpapi_protect`)
//! in `%LOCALAPPDATA%\PrismDeck\discord_voice.bin`. Zero secrets are written to `games.json` or logs.

use crate::discord_ipc::{read_frame, write_frame};
use crate::notch_native::imaging::decode_image_pbgra;
use crate::storage::app_local_data_dir;
use crate::win_utils::{dpapi_protect, dpapi_unprotect};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
static NONCE_COUNTER: AtomicU64 = AtomicU64::new(1);

fn next_nonce(tag: &str) -> String {
    let n = NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("pdv-{tag}-{n}")
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct PersistedVoiceAuth {
    client_id: String,
    #[serde(default)]
    client_secret_sealed: Vec<u8>,
    #[serde(default)]
    access_token_sealed: Vec<u8>,
    #[serde(default)]
    bot_token_sealed: Vec<u8>,
    #[serde(default)]
    last_channel_id: String,
    #[serde(default)]
    last_channel_name: String,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct VoiceCredsInfo {
    pub client_id: String,
    pub has_secret: bool,
    pub has_token: bool,
    pub has_bot_token: bool,
    pub last_channel_id: String,
    pub last_channel_name: String,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct VoiceMember {
    pub user_id: String,
    pub name: String,
    pub avatar_hash: Option<String>,
    pub speaking: bool,
    pub muted: bool,
    pub deafened: bool,
    pub local_muted: bool,
    pub avatar_pbgra: Option<(u32, u32, Vec<u8>)>,
    pub avatar_id: u64,
}

#[derive(Clone, Debug, Default)]
pub struct DiscordVoiceSnapshot {
    pub connected: bool,
    pub configured: bool,
    pub has_bot_token: bool,
    pub status_text: String,
    pub guild_id: Option<String>,
    pub channel_id: Option<String>,
    pub channel_name: String,
    pub self_user_id: String,
    pub mute: bool,
    pub deaf: bool,
    pub members: Vec<VoiceMember>,
    pub voice_channels: Vec<(String, String)>,
    pub last_channel_id: String,
    pub last_channel_name: String,
    pub last_action_msg: Option<(String, u64)>,
    pub version: u64,
}

pub enum VoiceCommand {
    Connect,
    Disconnect,
    ToggleMute,
    ToggleDeaf,
    ToggleMemberMute { user_id: String },
    ServerMuteMember { user_id: String, name: String, mute: bool },
    ServerDeafenMember { user_id: String, name: String, deaf: bool },
    MoveMember { user_id: String, name: String, channel_id: String, channel_name: String },
    DisconnectMember { user_id: String, name: String },
    KickMemberFromServer { user_id: String, name: String },
    LeaveChannel,
    JoinLastChannel,
}

struct VoiceShared {
    snap: Mutex<DiscordVoiceSnapshot>,
    tx: mpsc::Sender<VoiceCommand>,
    avatar_seq: AtomicU64,
    started: AtomicBool,
}

static VOICE_SHARED: OnceLock<Arc<VoiceShared>> = OnceLock::new();

fn store_path() -> PathBuf {
    app_local_data_dir().join("discord_voice.bin")
}

fn load_auth() -> PersistedVoiceAuth {
    let Ok(bytes) = std::fs::read(store_path()) else {
        return PersistedVoiceAuth::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save_auth(auth: &PersistedVoiceAuth) {
    let dir = app_local_data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(bytes) = serde_json::to_vec(auth) {
        let _ = std::fs::write(store_path(), bytes);
    }
}

pub fn load_creds_info() -> VoiceCredsInfo {
    let a = load_auth();
    VoiceCredsInfo {
        client_id: a.client_id,
        has_secret: !a.client_secret_sealed.is_empty(),
        has_token: !a.access_token_sealed.is_empty(),
        has_bot_token: !a.bot_token_sealed.is_empty(),
        last_channel_id: a.last_channel_id,
        last_channel_name: a.last_channel_name,
    }
}

pub fn save_bot_token(token: &str) -> Result<(), String> {
    let tok = token.trim();
    if tok.len() < 20 {
        return Err("Enter a valid Discord Bot Token".into());
    }
    let sealed = dpapi_protect(tok.as_bytes()).ok_or("DPAPI encryption failed")?;
    let mut auth = load_auth();
    auth.bot_token_sealed = sealed;
    save_auth(&auth);
    if let Some(s) = VOICE_SHARED.get() {
        update_snap(s, |g| g.has_bot_token = true);
    }
    Ok(())
}

pub fn clear_bot_token() {
    let mut auth = load_auth();
    auth.bot_token_sealed.clear();
    save_auth(&auth);
    if let Some(s) = VOICE_SHARED.get() {
        update_snap(s, |g| g.has_bot_token = false);
    }
}

pub fn save_credentials(client_id: &str, client_secret: &str) -> Result<(), String> {
    let id = client_id.trim();
    if !(17..=20).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Client ID must be a 17-20 digit Discord Snowflake".into());
    }
    let mut auth = load_auth();
    let id_changed = auth.client_id != id;
    auth.client_id = id.to_string();
    let sec = client_secret.trim();
    if !sec.is_empty() {
        let sealed = dpapi_protect(sec.as_bytes()).ok_or("DPAPI encryption failed")?;
        auth.client_secret_sealed = sealed;
        auth.access_token_sealed.clear();
    } else if id_changed {
        auth.access_token_sealed.clear();
    }
    save_auth(&auth);
    if let Some(s) = VOICE_SHARED.get() {
        if let Ok(mut g) = s.snap.lock() {
            g.configured = !auth.client_id.is_empty() && !auth.client_secret_sealed.is_empty();
            g.version = g.version.wrapping_add(1);
        }
    }
    Ok(())
}

pub fn clear_credentials() {
    let _ = std::fs::remove_file(store_path());
    send_command(VoiceCommand::Disconnect);
    if let Some(s) = VOICE_SHARED.get() {
        if let Ok(mut g) = s.snap.lock() {
            *g = DiscordVoiceSnapshot {
                status_text: "Not linked".into(),
                version: g.version.wrapping_add(1),
                ..Default::default()
            };
        }
    }
}

fn ensure_started() -> Arc<VoiceShared> {
    let shared = VOICE_SHARED.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let auth = load_auth();
        let init = DiscordVoiceSnapshot {
            configured: !auth.client_id.is_empty() && !auth.client_secret_sealed.is_empty(),
            has_bot_token: !auth.bot_token_sealed.is_empty(),
            status_text: if !auth.client_id.is_empty() && !auth.client_secret_sealed.is_empty() {
                "Ready · click Connect".into()
            } else {
                "Not linked (add Client ID & Secret in Settings)".into()
            },
            last_channel_id: auth.last_channel_id,
            last_channel_name: auth.last_channel_name,
            version: 1,
            ..Default::default()
        };
        let s = Arc::new(VoiceShared {
            snap: Mutex::new(init),
            tx,
            avatar_seq: AtomicU64::new(1),
            started: AtomicBool::new(false),
        });
        let s_bg = Arc::clone(&s);
        let _ = std::thread::Builder::new()
            .name("prismdeck-discord-voice".into())
            .spawn(move || voice_worker(s_bg, rx));
        s
    });
    Arc::clone(shared)
}

pub fn start_and_snapshot() -> DiscordVoiceSnapshot {
    let s = ensure_started();
    if !s.started.swap(true, Ordering::AcqRel) {
        let auth = load_auth();
        if !auth.client_id.is_empty() && !auth.access_token_sealed.is_empty() {
            let _ = s.tx.send(VoiceCommand::Connect);
        }
    }
    s.snap.lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn send_command(cmd: VoiceCommand) {
    let s = ensure_started();
    let _ = s.tx.send(cmd);
}

fn update_snap<F: FnOnce(&mut DiscordVoiceSnapshot)>(s: &VoiceShared, f: F) {
    if let Ok(mut g) = s.snap.lock() {
        f(&mut g);
        g.version = g.version.wrapping_add(1);
    }
}

fn open_discord_pipe() -> Option<File> {
    for i in 0..10 {
        let p = format!(r"\\.\pipe\discord-ipc-{i}");
        if let Ok(f) = OpenOptions::new().read(true).write(true).open(&p) {
            return Some(f);
        }
    }
    None
}

fn exchange_oauth_code(client_id: &str, client_secret: &str, code: &str) -> Option<String> {
    let curl = PathBuf::from(r"C:\Windows\System32\curl.exe");
    if !curl.exists() {
        return None;
    }
    let body = format!(
        "client_id={}&client_secret={}&grant_type=authorization_code&code={}&redirect_uri=http%3A%2F%2F127.0.0.1",
        client_id, client_secret, code
    );
    let mut cmd = std::process::Command::new(&curl);
    cmd.args([
        "-s",
        "--max-time",
        "10",
        "-X",
        "POST",
        "https://discord.com/api/oauth2/token",
        "-H",
        "Content-Type: application/x-www-form-urlencoded",
        "--data-raw",
        &body,
    ]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let v = serde_json::from_slice::<serde_json::Value>(&out.stdout).ok()?;
    v.get("access_token")?.as_str().map(|s| s.to_string())
}

fn discord_rest_req(method: &str, path: &str, bot_token: &str, body: Option<&str>) -> Result<(String, String), String> {
    let curl = PathBuf::from(r"C:\Windows\System32\curl.exe");
    if !curl.exists() {
        return Err("curl.exe not found".into());
    }
    let url = format!("https://discord.com/api/v10{path}");
    let auth_hdr = format!("Authorization: Bot {}", bot_token.trim());
    let mut cmd = std::process::Command::new(&curl);
    cmd.args(["-s", "-w", "\n%{http_code}", "--max-time", "8", "-X", method, &url, "-H", &auth_hdr]);
    if let Some(b) = body {
        cmd.args(["-H", "Content-Type: application/json", "-d", b]);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|_| "Request failed".to_string())?;
    let raw = String::from_utf8_lossy(&out.stdout);
    let (resp_body, code) = raw.rsplit_once('\n').unwrap_or(("", raw.trim()));
    Ok((code.trim().to_string(), resp_body.to_string()))
}

fn format_mod_status(code: &str, ok_msg: String, perm_hint: &str) -> String {
    match code {
        "200" | "204" => ok_msg,
        "401" => "Invalid Bot Token".into(),
        "403" => format!("Bot needs {perm_hint} permission"),
        "404" => "Member or channel not found".into(),
        _ => format!("Discord HTTP {code}"),
    }
}

fn fetch_guild_voice_channels(guild_id: &str, bot_token: &str) -> Vec<(String, String)> {
    let Ok((code, body)) = discord_rest_req("GET", &format!("/guilds/{guild_id}/channels"), bot_token, None) else {
        return Vec::new();
    };
    if code != "200" {
        return Vec::new();
    }
    let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&body) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ch in arr {
        let ch_type = ch.get("type").and_then(|t| t.as_u64()).unwrap_or(0);
        if ch_type == 2 {
            if let (Some(id), Some(name)) = (
                ch.get("id").and_then(|x| x.as_str()),
                ch.get("name").and_then(|x| x.as_str()),
            ) {
                out.push((id.to_string(), name.to_string()));
            }
        }
    }
    out
}

fn rest_disconnect_member(guild_id: &str, user_id: &str, bot_token: &str, name: &str) -> String {
    match discord_rest_req("PATCH", &format!("/guilds/{guild_id}/members/{user_id}"), bot_token, Some("{\"channel_id\":null}")) {
        Ok((code, _)) => format_mod_status(&code, format!("Disconnected {name}"), "Move Members"),
        Err(e) => e,
    }
}

fn rest_kick_member(guild_id: &str, user_id: &str, bot_token: &str, name: &str) -> String {
    match discord_rest_req("DELETE", &format!("/guilds/{guild_id}/members/{user_id}"), bot_token, None) {
        Ok((code, _)) => format_mod_status(&code, format!("Kicked {name} from server"), "Kick Members"),
        Err(e) => e,
    }
}

fn rest_patch_member_json(guild_id: &str, user_id: &str, bot_token: &str, body: &str, ok_msg: String, perm_hint: &str) -> String {
    match discord_rest_req("PATCH", &format!("/guilds/{guild_id}/members/{user_id}"), bot_token, Some(body)) {
        Ok((code, _)) => format_mod_status(&code, ok_msg, perm_hint),
        Err(e) => e,
    }
}

fn spawn_member_mod<F>(s: &VoiceShared, user_id: String, op: F)
where
    F: FnOnce(String, String, String) -> String + Send + 'static,
{
    let guild_id = s.snap.lock().ok().and_then(|g| g.guild_id.clone());
    let Some(gid) = guild_id.filter(|g| !g.is_empty()) else {
        update_snap(s, |g| {
            let seq = g.version.wrapping_add(1);
            g.last_action_msg = Some(("Not in a server voice channel".into(), seq));
        });
        return;
    };
    let auth = load_auth();
    let Some(tok) = (!auth.bot_token_sealed.is_empty())
        .then(|| dpapi_unprotect(&auth.bot_token_sealed))
        .flatten()
        .and_then(|b| String::from_utf8(b).ok())
    else {
        update_snap(s, |g| {
            let seq = g.version.wrapping_add(1);
            g.last_action_msg = Some(("Add Bot Token in Settings → Discord".into(), seq));
        });
        return;
    };
    if let Some(s_bg) = VOICE_SHARED.get().cloned() {
        std::thread::Builder::new()
            .name("prismdeck-discord-mod".into())
            .spawn(move || {
                let msg = op(gid, user_id, tok);
                update_snap(&s_bg, |g| {
                    let seq = g.version.wrapping_add(1);
                    g.last_action_msg = Some((msg, seq));
                });
            })
            .ok();
    }
}

fn fetch_avatar_pbgra(user_id: &str, hash: &str) -> Option<(u32, u32, Vec<u8>)> {
    let dir = app_local_data_dir().join("discord_avatars");
    let path = dir.join(format!("{user_id}-{hash}.png"));
    if let Ok(bytes) = std::fs::read(&path) {
        if let Some(dec) = decode_image_pbgra(&bytes, 72) {
            return Some(dec);
        }
    }
    let curl = PathBuf::from(r"C:\Windows\System32\curl.exe");
    if !curl.exists() {
        return None;
    }
    let url = format!("https://cdn.discordapp.com/avatars/{user_id}/{hash}.png?size=64");
    let mut cmd = std::process::Command::new(&curl);
    cmd.args(["-sL", "--max-time", "6", &url]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() || out.stdout.len() < 64 {
        return None;
    }
    let dec = decode_image_pbgra(&out.stdout, 72)?;
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(path, &out.stdout);
    Some(dec)
}

struct VoiceGuard {
    last_edit_at: Option<std::time::Instant>,
    latest_nonce: String,
}

fn send_json_with_nonce(
    pipe: &mut File,
    cmd: &str,
    args: serde_json::Value,
    evt: Option<&str>,
    tag: &str,
) -> Option<String> {
    let nonce = next_nonce(tag);
    let mut obj = serde_json::json!({
        "cmd": cmd,
        "args": args,
        "nonce": nonce,
    });
    if let Some(e) = evt {
        obj["evt"] = serde_json::Value::String(e.to_string());
    }
    if write_frame(pipe, OP_FRAME, &obj.to_string()).is_ok() {
        Some(nonce)
    } else {
        None
    }
}

fn send_json(pipe: &mut File, cmd: &str, args: serde_json::Value, evt: Option<&str>, tag: &str) -> bool {
    send_json_with_nonce(pipe, cmd, args, evt, tag).is_some()
}

fn connect_and_auth(s: &VoiceShared) -> Option<(File, String)> {
    let mut auth = load_auth();
    if auth.client_id.is_empty() || auth.client_secret_sealed.is_empty() {
        update_snap(s, |g| {
            g.connected = false;
            g.configured = false;
            g.status_text = "Add Client ID & Secret in Settings → Discord".into();
        });
        return None;
    }
    let secret = String::from_utf8(dpapi_unprotect(&auth.client_secret_sealed)?).ok()?;
    update_snap(s, |g| g.status_text = "Connecting to Discord…".into());

    let mut pipe = open_discord_pipe()?;
    let hs = serde_json::json!({ "v": 1, "client_id": auth.client_id }).to_string();
    write_frame(&mut pipe, OP_HANDSHAKE, &hs).ok()?;
    let (_, ready_raw) = read_frame(&mut pipe).ok()?;
    if !ready_raw.contains("READY") {
        update_snap(s, |g| g.status_text = "Discord handshake rejected".into());
        return None;
    }

    // Try cached DPAPI access token first (zero popup!)
    let mut authed_user = None;
    if let Some(raw_tok) = (!auth.access_token_sealed.is_empty())
        .then(|| dpapi_unprotect(&auth.access_token_sealed))
        .flatten()
        .and_then(|b| String::from_utf8(b).ok())
    {
        if send_json(&mut pipe, "AUTHENTICATE", serde_json::json!({ "access_token": raw_tok }), None, "auth") {
            if let Ok((_, resp)) = read_frame(&mut pipe) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp) {
                    if v.get("evt").and_then(|e| e.as_str()) != Some("ERROR") {
                        authed_user = v
                            .pointer("/data/user/id")
                            .and_then(|x| x.as_str())
                            .map(|x| x.to_string());
                    }
                }
            }
        }
    }

    // Otherwise run official 1-click AUTHORIZE popup inside Discord
    if authed_user.is_none() {
        update_snap(s, |g| g.status_text = "Approve PrismDeck inside Discord…".into());
        let args = serde_json::json!({
            "client_id": auth.client_id,
            "scopes": ["rpc", "rpc.voice.read", "rpc.voice.write"],
        });
        if !send_json(&mut pipe, "AUTHORIZE", args, None, "authz") {
            return None;
        }
        let Ok((_, resp)) = read_frame(&mut pipe) else { return None };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp) else { return None };
        let Some(code) = v.pointer("/data/code").and_then(|x| x.as_str()) else {
            update_snap(s, |g| g.status_text = "Authorization cancelled".into());
            return None;
        };
        let Some(tok) = exchange_oauth_code(&auth.client_id, &secret, code) else {
            update_snap(s, |g| g.status_text = "OAuth exchange failed (check redirect http://127.0.0.1)".into());
            return None;
        };
        if let Some(sealed) = dpapi_protect(tok.as_bytes()) {
            auth.access_token_sealed = sealed;
            save_auth(&auth);
        }
        if !send_json(&mut pipe, "AUTHENTICATE", serde_json::json!({ "access_token": tok }), None, "auth2") {
            return None;
        }
        let Ok((_, resp2)) = read_frame(&mut pipe) else { return None };
        let v2 = serde_json::from_str::<serde_json::Value>(&resp2).ok()?;
        authed_user = v2
            .pointer("/data/user/id")
            .and_then(|x| x.as_str())
            .map(|x| x.to_string());
    }

    let uid = authed_user.unwrap_or_default();
    // Subscribe to live voice state events
    let _ = send_json(&mut pipe, "SUBSCRIBE", serde_json::json!({}), Some("VOICE_CHANNEL_SELECT"), "sub1");
    let _ = send_json(&mut pipe, "SUBSCRIBE", serde_json::json!({}), Some("VOICE_SETTINGS_UPDATE"), "sub2");
    let _ = send_json(&mut pipe, "GET_VOICE_SETTINGS", serde_json::json!({}), None, "gvs");
    let _ = send_json(&mut pipe, "GET_SELECTED_VOICE_CHANNEL", serde_json::json!({}), None, "gsvc");

    update_snap(s, |g| {
        g.connected = true;
        g.configured = true;
        g.self_user_id = uid.clone();
        g.status_text = "Connected to Discord Voice".into();
    });
    Some((pipe, uid))
}

fn subscribe_channel_events(pipe: &mut File, ch_id: &str) {
    let args = serde_json::json!({ "channel_id": ch_id });
    for evt in [
        "SPEAKING_START",
        "SPEAKING_STOP",
        "VOICE_STATE_CREATE",
        "VOICE_STATE_UPDATE",
        "VOICE_STATE_DELETE",
    ] {
        let _ = send_json(pipe, "SUBSCRIBE", args.clone(), Some(evt), evt);
    }
}

fn parse_voice_state_member(
    vs: &serde_json::Value,
    s: &VoiceShared,
    avatars: &mut HashMap<String, (u64, Option<(u32, u32, Vec<u8>)>)>,
) -> Option<VoiceMember> {
    let user = vs.get("user")?;
    let user_id = user.get("id")?.as_str()?.to_string();
    let name = vs
        .get("nick")
        .and_then(|n| n.as_str())
        .filter(|n| !n.is_empty())
        .or_else(|| user.get("global_name").and_then(|n| n.as_str()))
        .or_else(|| user.get("username").and_then(|n| n.as_str()))
        .unwrap_or("Member")
        .to_string();
    let avatar_hash = user.get("avatar").and_then(|a| a.as_str()).map(|x| x.to_string());
    let muted = vs
        .pointer("/voice_state/self_mute")
        .and_then(|b| b.as_bool())
        .unwrap_or(false)
        || vs
            .pointer("/voice_state/mute")
            .and_then(|b| b.as_bool())
            .unwrap_or(false);
    let deafened = vs
        .pointer("/voice_state/self_deaf")
        .and_then(|b| b.as_bool())
        .unwrap_or(false)
        || vs
            .pointer("/voice_state/deaf")
            .and_then(|b| b.as_bool())
            .unwrap_or(false);

    let (avatar_id, avatar_pbgra) = if let Some(ref h) = avatar_hash {
        let key = format!("{user_id}:{h}");
        if let Some((id, px)) = avatars.get(&key) {
            (*id, px.clone())
        } else {
            let px = fetch_avatar_pbgra(&user_id, h);
            let id = s.avatar_seq.fetch_add(1, Ordering::Relaxed);
            avatars.insert(key, (id, px.clone()));
            (id, px)
        }
    } else {
        (0, None)
    };

    Some(VoiceMember {
        user_id,
        name,
        avatar_hash,
        speaking: false,
        muted,
        deafened,
        local_muted: false,
        avatar_pbgra,
        avatar_id,
    })
}

fn handle_incoming(
    pipe: &mut File,
    s: &VoiceShared,
    raw: &str,
    avatars: &mut HashMap<String, (u64, Option<(u32, u32, Vec<u8>)>)>,
    guard: &mut VoiceGuard,
) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else { return };
    let cmd = v.get("cmd").and_then(|x| x.as_str()).unwrap_or("");
    let evt = v.get("evt").and_then(|x| x.as_str()).unwrap_or("");
    let nonce = v.get("nonce").and_then(|x| x.as_str()).unwrap_or("");
    let data = v.get("data").unwrap_or(&serde_json::Value::Null);

    if cmd == "GET_VOICE_SETTINGS" || cmd == "SET_VOICE_SETTINGS" || evt == "VOICE_SETTINGS_UPDATE" {
        // Ignore stale in-flight echoes when user taps Mute/Deafen rapidly!
        let in_grace = guard
            .last_edit_at
            .map(|t| t.elapsed() < Duration::from_millis(450))
            .unwrap_or(false);
        if in_grace && !guard.latest_nonce.is_empty() && nonce != guard.latest_nonce {
            return;
        }
        if nonce == guard.latest_nonce && !nonce.is_empty() {
            guard.latest_nonce.clear();
            guard.last_edit_at = None;
        }
        if let (Some(m), Some(d)) = (
            data.get("mute").and_then(|x| x.as_bool()),
            data.get("deaf").and_then(|x| x.as_bool()),
        ) {
            update_snap(s, |g| {
                g.mute = m;
                g.deaf = d;
            });
        }
        return;
    }

    if cmd == "GET_SELECTED_VOICE_CHANNEL" {
        if data.is_null() {
            update_snap(s, |g| {
                g.guild_id = None;
                g.channel_id = None;
                g.channel_name.clear();
                g.members.clear();
            });
            return;
        }
        let ch_id = data.get("id").and_then(|x| x.as_str()).map(|x| x.to_string());
        let guild_id = data.get("guild_id").and_then(|x| x.as_str()).map(|x| x.to_string());
        let ch_name = data.get("name").and_then(|x| x.as_str()).unwrap_or("Voice").to_string();
        let mut members = Vec::new();
        if let Some(arr) = data.get("voice_states").and_then(|x| x.as_array()) {
            for vs in arr {
                if let Some(m) = parse_voice_state_member(vs, s, avatars) {
                    members.push(m);
                }
            }
        }
        if let Some(ref cid) = ch_id {
            let mut auth = load_auth();
            auth.last_channel_id = cid.clone();
            auth.last_channel_name = ch_name.clone();
            save_auth(&auth);
            subscribe_channel_events(pipe, cid);
            if let (Some(ref gid), Some(tok)) = (
                guild_id.clone(),
                (!auth.bot_token_sealed.is_empty())
                    .then(|| dpapi_unprotect(&auth.bot_token_sealed))
                    .flatten()
                    .and_then(|b| String::from_utf8(b).ok()),
            ) {
                let gid_bg = gid.clone();
                if let Some(s_bg) = VOICE_SHARED.get().cloned() {
                    std::thread::Builder::new()
                        .name("prismdeck-discord-chs".into())
                        .spawn(move || {
                            let chs = fetch_guild_voice_channels(&gid_bg, &tok);
                            if !chs.is_empty() {
                                update_snap(&s_bg, |g| g.voice_channels = chs);
                            }
                        })
                        .ok();
                }
            }
        }
        update_snap(s, |g| {
            if let Some(ref cid) = ch_id {
                g.last_channel_id = cid.clone();
                g.last_channel_name = ch_name.clone();
            }
            g.guild_id = guild_id;
            g.channel_id = ch_id;
            g.channel_name = ch_name;
            g.members = members;
        });
        return;
    }

    if evt == "VOICE_CHANNEL_SELECT" {
        let _ = send_json(pipe, "GET_SELECTED_VOICE_CHANNEL", serde_json::json!({}), None, "gsvc2");
        return;
    }
    if evt == "SPEAKING_START" || evt == "SPEAKING_STOP" {
        if let Some(uid) = data.get("user_id").and_then(|x| x.as_str()) {
            let sp = evt == "SPEAKING_START";
            update_snap(s, |g| {
                if let Some(m) = g.members.iter_mut().find(|m| m.user_id == uid) {
                    m.speaking = sp;
                }
            });
        }
        return;
    }
    if evt == "VOICE_STATE_CREATE" || evt == "VOICE_STATE_UPDATE" {
        if let Some(m) = parse_voice_state_member(data, s, avatars) {
            update_snap(s, |g| {
                if let Some(ex) = g.members.iter_mut().find(|e| e.user_id == m.user_id) {
                    let keep_sp = ex.speaking;
                    let keep_lm = ex.local_muted;
                    *ex = m;
                    ex.speaking = keep_sp;
                    ex.local_muted = keep_lm;
                } else {
                    g.members.push(m);
                }
            });
        }
        return;
    }
    if evt == "VOICE_STATE_DELETE" {
        if let Some(uid) = data.pointer("/user/id").and_then(|x| x.as_str()) {
            update_snap(s, |g| g.members.retain(|m| m.user_id != uid));
        }
    }
}

fn pipe_bytes_available(pipe: &File) -> Result<u32, ()> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn PeekNamedPipe(
            h_named_pipe: *mut core::ffi::c_void,
            lp_buffer: *mut core::ffi::c_void,
            n_buffer_size: u32,
            lp_bytes_read: *mut u32,
            lp_total_bytes_avail: *mut u32,
            lp_bytes_left_this_message: *mut u32,
        ) -> i32;
    }
    let mut avail: u32 = 0;
    let ok = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut avail,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(())
    } else {
        Ok(avail)
    }
}

fn voice_worker(s: Arc<VoiceShared>, rx: mpsc::Receiver<VoiceCommand>) {
    let mut pipe: Option<File> = None;
    let mut avatars: HashMap<String, (u64, Option<(u32, u32, Vec<u8>)>)> = HashMap::new();
    let mut guard = VoiceGuard { last_edit_at: None, latest_nonce: String::new() };

    // IMPORTANT: Never `try_clone()` a synchronous Windows Named Pipe for a blocking reader thread!
    // Synchronous ReadFile + WriteFile serialize on the same kernel file object and deadlock commands
    // for 30+ seconds. Using `PeekNamedPipe` on ONE thread guarantees `< 1 ms` Mute/Deafen/Leave!
    loop {
        // 1. Drain ALL buffered incoming Discord IPC frames without ever blocking!
        let mut disconnect = false;
        if let Some(ref mut p) = pipe {
            for _ in 0..16 {
                match pipe_bytes_available(p) {
                    Ok(avail) if avail >= 8 => match read_frame(p) {
                        Ok((_, raw)) => handle_incoming(p, &s, &raw, &mut avatars, &mut guard),
                        Err(_) => {
                            disconnect = true;
                            break;
                        }
                    },
                    Ok(_) => break,
                    Err(()) => {
                        disconnect = true;
                        break;
                    }
                }
            }
        }
        if disconnect {
            pipe = None;
            update_snap(&s, |g| {
                g.connected = false;
                g.status_text = "Disconnected from Discord".into();
            });
        }

        // 2. Process UI commands immediately (`12 ms` max wait when idle, `0 ms` when queued!)
        let cmd = match rx.recv_timeout(Duration::from_millis(12)) {
            Ok(c) => Some(c),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if let Some(cmd) = cmd {
            handle_command(cmd, &mut pipe, &s, &mut avatars, &mut guard);
            // Drain any burst of back-to-back clicks immediately
            while let Ok(next_cmd) = rx.try_recv() {
                handle_command(next_cmd, &mut pipe, &s, &mut avatars, &mut guard);
            }
        }
    }
}

fn handle_command(
    cmd: VoiceCommand,
    pipe: &mut Option<File>,
    s: &VoiceShared,
    _avatars: &mut HashMap<String, (u64, Option<(u32, u32, Vec<u8>)>)>,
    guard: &mut VoiceGuard,
) {
    match cmd {
        VoiceCommand::Connect => {
            *pipe = None;
            guard.latest_nonce.clear();
            guard.last_edit_at = None;
            if let Some((p, _uid)) = connect_and_auth(s) {
                *pipe = Some(p);
            }
        }
        VoiceCommand::Disconnect => {
            *pipe = None;
            guard.latest_nonce.clear();
            guard.last_edit_at = None;
            update_snap(s, |g| {
                g.connected = false;
                g.channel_id = None;
                g.channel_name.clear();
                g.members.clear();
                g.status_text = "Disconnected".into();
            });
        }
        VoiceCommand::ToggleMute => {
            if let Some(ref mut p) = pipe {
                let (cur_m, cur_d) = s.snap.lock().map(|g| (g.mute, g.deaf)).unwrap_or((false, false));
                let next_m = !cur_m;
                let next_d = if !next_m { false } else { cur_d };
                if let Some(n) = send_json_with_nonce(
                    p,
                    "SET_VOICE_SETTINGS",
                    serde_json::json!({ "mute": next_m, "deaf": next_d }),
                    None,
                    "mute",
                ) {
                    guard.latest_nonce = n;
                    guard.last_edit_at = Some(std::time::Instant::now());
                    // Optimistic instant UI flip; stale server echoes are ignored via `guard`.
                    update_snap(s, |g| {
                        g.mute = next_m;
                        g.deaf = next_d;
                    });
                } else {
                    *pipe = None;
                    update_snap(s, |g| {
                        g.connected = false;
                        g.status_text = "Discord connection lost — click Connect".into();
                    });
                }
            }
        }
        VoiceCommand::ToggleDeaf => {
            if let Some(ref mut p) = pipe {
                let (cur_m, cur_d) = s.snap.lock().map(|g| (g.mute, g.deaf)).unwrap_or((false, false));
                let next_d = !cur_d;
                let next_m = if next_d { true } else { cur_m };
                if let Some(n) = send_json_with_nonce(
                    p,
                    "SET_VOICE_SETTINGS",
                    serde_json::json!({ "deaf": next_d, "mute": next_m }),
                    None,
                    "deaf",
                ) {
                    guard.latest_nonce = n;
                    guard.last_edit_at = Some(std::time::Instant::now());
                    update_snap(s, |g| {
                        g.deaf = next_d;
                        g.mute = next_m;
                    });
                } else {
                    *pipe = None;
                    update_snap(s, |g| {
                        g.connected = false;
                        g.status_text = "Discord connection lost — click Connect".into();
                    });
                }
            }
        }
        VoiceCommand::ToggleMemberMute { user_id } => {
            if let Some(ref mut p) = pipe {
                let cur = s
                    .snap
                    .lock()
                    .ok()
                    .and_then(|g| g.members.iter().find(|m| m.user_id == user_id).map(|m| m.local_muted))
                    .unwrap_or(false);
                let next = !cur;
                if send_json(
                    p,
                    "SET_USER_VOICE_SETTINGS",
                    serde_json::json!({ "user_id": user_id, "mute": next }),
                    None,
                    "umute",
                ) {
                    update_snap(s, |g| {
                        if let Some(m) = g.members.iter_mut().find(|m| m.user_id == user_id) {
                            m.local_muted = next;
                        }
                    });
                }
            }
        }
        VoiceCommand::DisconnectMember { user_id, name } => {
            spawn_member_mod(s, user_id, move |gid, uid, tok| {
                rest_disconnect_member(&gid, &uid, &tok, &name)
            });
        }
        VoiceCommand::KickMemberFromServer { user_id, name } => {
            spawn_member_mod(s, user_id, move |gid, uid, tok| {
                rest_kick_member(&gid, &uid, &tok, &name)
            });
        }
        VoiceCommand::ServerMuteMember { user_id, name, mute } => {
            let body = if mute { "{\"mute\":true}" } else { "{\"mute\":false}" };
            let ok = if mute { format!("Server-muted {name}") } else { format!("Server-unmuted {name}") };
            spawn_member_mod(s, user_id, move |gid, uid, tok| {
                rest_patch_member_json(&gid, &uid, &tok, body, ok, "Mute Members")
            });
        }
        VoiceCommand::ServerDeafenMember { user_id, name, deaf } => {
            let body = if deaf { "{\"deaf\":true}" } else { "{\"deaf\":false}" };
            let ok = if deaf { format!("Server-deafened {name}") } else { format!("Server-undeafened {name}") };
            spawn_member_mod(s, user_id, move |gid, uid, tok| {
                rest_patch_member_json(&gid, &uid, &tok, body, ok, "Deafen Members")
            });
        }
        VoiceCommand::MoveMember { user_id, name, channel_id, channel_name } => {
            let body = format!("{{\"channel_id\":\"{channel_id}\"}}");
            let ok = format!("Moved {name} → {channel_name}");
            spawn_member_mod(s, user_id, move |gid, uid, tok| {
                rest_patch_member_json(&gid, &uid, &tok, &body, ok, "Move Members")
            });
        }
        VoiceCommand::LeaveChannel => {
            if let Some(ref mut p) = pipe {
                let ok = send_json(
                    p,
                    "SELECT_VOICE_CHANNEL",
                    serde_json::json!({ "channel_id": serde_json::Value::Null }),
                    None,
                    "leave",
                );
                if ok {
                    update_snap(s, |g| {
                        g.channel_id = None;
                        g.channel_name.clear();
                        g.members.clear();
                    });
                } else {
                    *pipe = None;
                    update_snap(s, |g| {
                        g.connected = false;
                        g.status_text = "Discord connection lost — click Connect".into();
                    });
                }
            }
        }
        VoiceCommand::JoinLastChannel => {
            if let Some(ref mut p) = pipe {
                let last = s.snap.lock().map(|g| g.last_channel_id.clone()).unwrap_or_default();
                if !last.is_empty() {
                    let ok = send_json(
                        p,
                        "SELECT_VOICE_CHANNEL",
                        serde_json::json!({ "channel_id": last, "force": true }),
                        None,
                        "join",
                    );
                    if !ok {
                        *pipe = None;
                        update_snap(s, |g| {
                            g.connected = false;
                            g.status_text = "Discord connection lost — click Connect".into();
                        });
                    }
                }
            }
        }
    }
}
