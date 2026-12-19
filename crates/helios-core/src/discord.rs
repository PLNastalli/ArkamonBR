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

#[derive(Clone, Debug)]
pub struct DiscordConfig {
    pub client_id: String,
    pub small_image_key: String,
    pub small_image_text: String,
    pub large_image_key: String,
    pub large_image_text: String,
    pub state: String,
    pub initial_details: String,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Live handshake against a running local Discord client. Run manually with
    /// `cargo test -p helios-core discord_live_handshake -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn discord_live_handshake() {
        let mut ipc = DiscordIpc::connect("1086936373057040395").expect("discord IPC pipe not available");
        let ok = ipc.set_activity(json!({
            "details": "ArkamonBR launcher self-test",
            "state": "Testing Rich Presence"
        }));
        assert!(ok, "SET_ACTIVITY request failed");
        std::thread::sleep(Duration::from_millis(400));
        ipc.clear_activity();
    }
}