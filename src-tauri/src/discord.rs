// Discord Rich Presence over Discord's local named pipe. No dependency, no network, no secret:
// the application ID is public and is all Discord needs for this.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use uuid::Uuid;

const APPLICATION_ID: &str = "1587621024369999956";
const RETRY: Duration = Duration::from_secs(20);

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

#[derive(Clone, Serialize, Deserialize)]
pub struct Presence {
    pub details: String,
    #[serde(default)]
    pub state: Option<String>,
    pub since: u64,
}

static TX: OnceLock<UnboundedSender<Option<Presence>>> = OnceLock::new();

/// Pass None to clear the status.
pub fn set_presence(next: Option<Presence>) {
    if let Some(tx) = TX.get() {
        let _ = tx.send(next);
    }
}

pub fn init() {
    let (tx, rx) = unbounded_channel::<Option<Presence>>();
    let _ = TX.set(tx);
    tauri::async_runtime::spawn(run(rx));
}

fn frame(op: u32, body: &Value) -> Vec<u8> {
    let json = serde_json::to_vec(body).unwrap_or_default();
    let mut out = Vec::with_capacity(8 + json.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out
}

// Discord rejects text outside 2 to 128 characters.
fn fit(text: Option<&str>) -> Option<String> {
    let t = text?.trim();
    if t.chars().count() >= 2 {
        Some(t.chars().take(128).collect())
    } else {
        None
    }
}

fn activity(p: &Presence) -> Value {
    let mut act = serde_json::Map::new();
    if let Some(d) = fit(Some(&p.details)) {
        act.insert("details".into(), Value::String(d));
    }
    if let Some(s) = fit(p.state.as_deref()) {
        act.insert("state".into(), Value::String(s));
    }
    act.insert("timestamps".into(), json!({ "start": p.since }));
    // Shows once an image named "orion" is uploaded under Rich Presence, Art Assets.
    act.insert(
        "assets".into(),
        json!({ "large_image": "orion", "large_text": "Orion" }),
    );
    json!({
        "cmd": "SET_ACTIVITY",
        "nonce": Uuid::new_v4().to_string(),
        "args": { "pid": std::process::id(), "activity": Value::Object(act) },
    })
}

fn publish_frame(p: &Presence) -> Vec<u8> {
    frame(OP_FRAME, &activity(p))
}

#[cfg(windows)]
fn connect_pipe(n: u8) -> Option<tokio::net::windows::named_pipe::NamedPipeClient> {
    if n > 9 {
        return None;
    }
    let name = format!(r"\\?\pipe\discord-ipc-{n}");
    match tokio::net::windows::named_pipe::ClientOptions::new().open(name) {
        Ok(pipe) => Some(pipe),
        Err(_) => connect_pipe(n + 1),
    }
}

async fn wait_for_change(rx: &mut UnboundedReceiver<Option<Presence>>, wanted: &mut Option<Presence>) -> bool {
    tokio::select! {
        msg = rx.recv() => {
            match msg {
                Some(p) => { *wanted = p; true }
                None => false,
            }
        }
        _ = tokio::time::sleep(RETRY) => true,
    }
}

#[cfg(windows)]
async fn run(mut rx: UnboundedReceiver<Option<Presence>>) {
    let mut wanted: Option<Presence> = None;
    loop {
        if wanted.is_none() {
            match rx.recv().await {
                Some(p) => wanted = p,
                None => return,
            }
            if wanted.is_none() {
                continue;
            }
        }
        // Discord is not running, or presence was turned off while connecting.
        let Some(pipe) = connect_pipe(0) else {
            if !wait_for_change(&mut rx, &mut wanted).await {
                return;
            }
            continue;
        };
        let (mut reader, mut writer) = tokio::io::split(pipe);
        let handshake = frame(
            OP_HANDSHAKE,
            &json!({ "v": 1, "client_id": APPLICATION_ID }),
        );
        if writer.write_all(&handshake).await.is_err() {
            if !wait_for_change(&mut rx, &mut wanted).await {
                return;
            }
            continue;
        }

        let mut pending: Vec<u8> = Vec::new();
        let mut buf = [0u8; 4096];
        let mut ready = false;

        'conn: loop {
            tokio::select! {
                msg = rx.recv() => {
                    match msg {
                        Some(p) => {
                            wanted = p;
                            if wanted.is_none() {
                                break 'conn;
                            }
                            if ready {
                                if let Some(w) = &wanted {
                                    if writer.write_all(&publish_frame(w)).await.is_err() {
                                        break 'conn;
                                    }
                                }
                            }
                        }
                        None => return,
                    }
                }
                read = reader.read(&mut buf) => {
                    match read {
                        Ok(0) | Err(_) => break 'conn,
                        Ok(n) => {
                            pending.extend_from_slice(&buf[..n]);
                            while pending.len() >= 8 {
                                let size = u32::from_le_bytes([pending[4], pending[5], pending[6], pending[7]]) as usize;
                                if pending.len() < 8 + size {
                                    break;
                                }
                                let op = u32::from_le_bytes([pending[0], pending[1], pending[2], pending[3]]);
                                let text = String::from_utf8_lossy(&pending[8..8 + size]).to_string();
                                pending.drain(..8 + size);
                                if op == OP_CLOSE {
                                    break 'conn;
                                }
                                let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                                if op == OP_PING {
                                    if writer.write_all(&frame(OP_PONG, &body)).await.is_err() {
                                        break 'conn;
                                    }
                                } else if body.get("evt").and_then(|e| e.as_str()) == Some("READY") {
                                    ready = true;
                                    if let Some(w) = &wanted {
                                        if writer.write_all(&publish_frame(w)).await.is_err() {
                                            break 'conn;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Wait before trying the pipe again, unless presence changes first.
        if wanted.is_some() && !wait_for_change(&mut rx, &mut wanted).await {
            return;
        }
    }
}

#[cfg(not(windows))]
async fn run(_rx: UnboundedReceiver<Option<Presence>>) {}
