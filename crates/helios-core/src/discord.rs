use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use serde_json::{Value, json};

/// Minimal Discord IPC (RPC) client implemented directly over the local named
/// pipe: no external dependencies, no Discord SDK.
///
/// The client is strictly synchronous (request -> response on a single handle).
/// On Windows, a pending synchronous read on a duplicated named-pipe handle
/// blocks writes issued from another handle to the same pipe instance, so a
/// background reader thread is deliberately avoided.
pub struct DiscordIpc {
    file: std::fs::File,
}

fn pipe_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for i in 0..10 {
        let name = format!("discord-ipc-{}", i);
        if cfg!(windows) {
            out.push(PathBuf::from(format!(r"\\.\pipe\{}", name)));
        } else {
            if let Ok(tmp) = std::env::var("XDG_RUNTIME_DIR") {
                out.push(PathBuf::from(tmp).join(&name));
            }
            if let Ok(tmp) = std::env::var("TMPDIR") {
                out.push(PathBuf::from(tmp).join(&name));
            }
            out.push(PathBuf::from("/tmp").join(&name));
        }
    }
    out
}

fn write_frame(file: &mut std::fs::File, opcode: u32, payload: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(payload).unwrap_or_default();
    let mut buf = Vec::with_capacity(8 + body.len());
    buf.extend_from_slice(&opcode.to_le_bytes());
    buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
    buf.extend_from_slice(&body);
    file.write_all(&buf)?;
    file.flush()
}

fn read_frame(file: &mut std::fs::File) -> std::io::Result<Value> {
    let mut header = [0u8; 8];
    file.read_exact(&mut header)?;
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > 1024 * 1024 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut body = vec![0u8; len];
    file.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

fn is_ready(v: &Value) -> bool {
    // Discord answers the handshake with evt = "READY" on a DISPATCH frame.
    v.get("evt").and_then(|e| e.as_str()) == Some("READY")
        || v.get("ev").and_then(|e| e.as_str()) == Some("READY")
}

impl DiscordIpc {
    /// Connects to the first available Discord IPC pipe and performs the
    /// handshake, waiting for the READY event with a bounded frame count.
    pub fn connect(client_id: &str) -> Option<DiscordIpc> {
        for path in pipe_paths() {
            let Ok(mut file) = std::fs::OpenOptions::new().read(true).write(true).open(&path) else {
                continue;
            };
            if write_frame(&mut file, 0, &json!({ "v": 1, "client_id": client_id })).is_err() {
                continue;
            }
            let mut ready = false;
            for _ in 0..8 {
                let Ok(v) = read_frame(&mut file) else {
                    break;
                };
                if is_ready(&v) {
                    ready = true;
                    break;
                }
            }
            if ready {
                return Some(DiscordIpc { file });
            }
        }
        None
    }

    fn request(&mut self, payload: &Value, nonce: &str) -> Option<Value> {
        write_frame(&mut self.file, 1, payload).ok()?;
        // Wait for the matching response, skipping unrelated dispatch frames.
        for _ in 0..16 {
            let v = read_frame(&mut self.file).ok()?;
            if v.get("nonce").and_then(|n| n.as_str()) == Some(nonce) {
                return Some(v);
            }
        }
        None
    }

    pub fn set_activity(&mut self, activity: Value) -> bool {
        let nonce = uuid::Uuid::new_v4().to_string();
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": activity },
            "nonce": nonce,
        });
        match self.request(&payload, &nonce) {
            Some(v) => v.get("evt").and_then(|e| e.as_str()) != Some("ERROR"),
            None => false,
        }
    }

    pub fn clear_activity(&mut self) {
        let nonce = uuid::Uuid::new_v4().to_string();
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": Value::Null },
            "nonce": nonce,
        });
        let _ = self.request(&payload, &nonce);
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct DiscordConfig {
    pub client_id: String,
    pub small_image_key: String,
    pub small_image_text: String,
    pub large_image_key: String,
    pub large_image_text: String,
    pub state: String,
    pub initial_details: String,
}

/// Payload serialized into the `--discord-presence` helper process arguments.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PresenceDaemonPayload {
    pub game_pid: u32,
    pub config: DiscordConfig,
}

#[cfg(windows)]
fn game_process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    if pid == 0 {
        return false;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == 259
    }
}

#[cfg(not(windows))]
fn game_process_alive(_pid: u32) -> bool {
    false
}

fn activity_payload(cfg: &DiscordConfig, details: &str) -> Value {
    let mut assets = serde_json::Map::new();
    if !cfg.large_image_key.is_empty() {
        assets.insert("large_image".into(), json!(cfg.large_image_key));
    }
    if !cfg.large_image_text.is_empty() {
        assets.insert("large_text".into(), json!(cfg.large_image_text));
    }
    if !cfg.small_image_key.is_empty() {
        assets.insert("small_image".into(), json!(cfg.small_image_key));
    }
    if !cfg.small_image_text.is_empty() {
        assets.insert("small_text".into(), json!(cfg.small_image_text));
    }
    let mut obj = serde_json::Map::new();
    obj.insert("details".into(), json!(details));
    if !cfg.state.is_empty() {
        obj.insert("state".into(), json!(cfg.state));
    }
    if !assets.is_empty() {
        obj.insert("assets".into(), Value::Object(assets));
    }
    Value::Object(obj)
}

/// Runs the presence lifecycle on the current thread until the game's update
/// channel closes (process exit), then clears the activity.
pub fn run_presence(cfg: DiscordConfig, updates: Receiver<String>) {
    let Some(mut ipc) = DiscordIpc::connect(&cfg.client_id) else {
        log::info!("Discord IPC not available; skipping Rich Presence.");
        return;
    };
    let mut details = cfg.initial_details.clone();
    if !ipc.set_activity(activity_payload(&cfg, &details)) {
        log::warn!("Discord RPC: failed to set initial activity.");
        return;
    }
    log::info!("Discord Rich Presence active.");
    loop {
        match updates.recv_timeout(Duration::from_secs(30)) {
            Ok(next) => {
                details = next;
                let _ = ipc.set_activity(activity_payload(&cfg, &details));
            }
            Err(RecvTimeoutError::Timeout) => {
                // Keepalive refresh; also detects a closed pipe.
                let _ = ipc.set_activity(activity_payload(&cfg, &details));
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    ipc.clear_activity();
    log::info!("Discord Rich Presence cleared.");
}

/// Spawns the presence thread and returns the sender for detail updates.
pub fn spawn_presence(cfg: DiscordConfig) -> Sender<String> {
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || run_presence(cfg, rx));
    tx
}

/// Spawns a detached copy of this executable (`--discord-presence <json>`) that
/// owns the Rich Presence while the game process is alive. Because it is a
/// separate process, closing the launcher no longer clears the Discord status
/// while Minecraft is still open; the helper clears the activity and exits as
/// soon as the game process ends.
pub fn spawn_presence_daemon(game_pid: u32, cfg: &DiscordConfig) -> bool {
    if game_pid == 0 {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let payload = match serde_json::to_string(&PresenceDaemonPayload {
        game_pid,
        config: cfg.clone(),
    }) {
        Ok(p) => p,
        Err(e) => {
            log::warn!("Failed to serialize Discord presence payload: {}", e);
            return false;
        }
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--discord-presence").arg(payload);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    match cmd.spawn() {
        Ok(_child) => true,
        Err(e) => {
            log::warn!("Failed to start Discord presence helper: {}", e);
            false
        }
    }
}

/// Entry point of the detached helper process (`ArkamonBR.exe --discord-presence <json>`).
/// Connects to Discord (retrying while the game is open), keeps the activity
/// refreshed every 30 s, reconnects if Discord restarts, and clears the
/// presence when the game process exits.
pub fn run_presence_daemon(payload: &str) {
    let Ok(p) = serde_json::from_str::<PresenceDaemonPayload>(payload) else {
        return;
    };
    let cfg = p.config;
    let game_pid = p.game_pid;
    let details = cfg.initial_details.clone();
    let mut ipc: Option<DiscordIpc> = None;
    loop {
        if !game_process_alive(game_pid) {
            break;
        }
        if let Some(conn) = ipc.as_mut() {
            if !conn.set_activity(activity_payload(&cfg, &details)) {
                // Discord closed/restarted: reconnect on the next tick.
                ipc = None;
            }
        } else if let Some(mut conn) = DiscordIpc::connect(&cfg.client_id) {
            if conn.set_activity(activity_payload(&cfg, &details)) {
                ipc = Some(conn);
            }
        }
        // Keepalive every 30 s, checking the game every 2 s.
        for _ in 0..15 {
            std::thread::sleep(Duration::from_secs(2));
            if !game_process_alive(game_pid) {
                if let Some(conn) = ipc.as_mut() {
                    conn.clear_activity();
                }
                return;
            }
        }
    }
    if let Some(conn) = ipc.as_mut() {
        conn.clear_activity();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live handshake against a running local Discord client. Run manually with
    /// `cargo test -p helios-core discord_live_handshake -- --ignored --nocapture`.
    #[test]
    fn presence_daemon_payload_roundtrip() {
        let cfg = DiscordConfig {
            client_id: "1584587865336193107".into(),
            small_image_key: String::new(),
            small_image_text: "ArkamonBR Launcher".into(),
            large_image_key: String::new(),
            large_image_text: "ArkamonBR (Minecraft 1.21.1)".into(),
            state: "PLGOAT".into(),
            initial_details: "Playing ArkamonBR (Minecraft 1.21.1)".into(),
        };
        let payload = serde_json::to_string(&PresenceDaemonPayload { game_pid: 1234, config: cfg }).unwrap();
        let back: PresenceDaemonPayload = serde_json::from_str(&payload).unwrap();
        assert_eq!(back.game_pid, 1234);
        assert_eq!(back.config.client_id, "1584587865336193107");
        assert_eq!(back.config.initial_details, "Playing ArkamonBR (Minecraft 1.21.1)");
        assert_eq!(back.config.state, "PLGOAT");
        // Missing/unknown payloads are ignored by the helper, never panic.
        assert!(serde_json::from_str::<PresenceDaemonPayload>("not-json").is_err());
    }

    #[test]
    #[ignore]
    fn discord_live_handshake() {
        let mut ipc = DiscordIpc::connect("1584587865336193107").expect("discord IPC pipe not available");
        let ok = ipc.set_activity(json!({
            "details": "ArkamonBR launcher self-test",
            "state": "Testing Rich Presence"
        }));
        assert!(ok, "SET_ACTIVITY request failed");
        std::thread::sleep(Duration::from_millis(400));
        ipc.clear_activity();
    }
}