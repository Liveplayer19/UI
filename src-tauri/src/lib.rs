mod blocklist_data;
mod discord;
mod gates;
mod module_settings;
mod paths;
mod roblox;
mod sources;
mod updates;

use base64::Engine;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tauri::WebviewWindow;

const EXTERNAL_HOSTS: &[&str] = &["roblox.com", "scriptblox.com", "github.com", "discord.com", "discord.gg"];

fn main_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    app.get_webview_window("main").ok_or_else(|| "The Orion window is gone".into())
}

fn open_external(raw: &str) -> Result<(), String> {
    let url = reqwest::Url::parse(raw).map_err(|_| "That link is not on the allowed list".to_string())?;
    let host = url.host_str().unwrap_or("").to_lowercase();
    let allowed = EXTERNAL_HOSTS
        .iter()
        .any(|h| host == *h || host.ends_with(&format!(".{h}")));
    if url.scheme() == "https" && allowed {
        open::that(url.as_str()).map_err(|e| e.to_string())
    } else {
        Err("That link is not on the allowed list".into())
    }
}

fn wallpaper_path() -> std::path::PathBuf {
    paths::appdata().join("wallpaper")
}

async fn pick_wallpaper() -> Result<bool, String> {
    let picked = rfd::AsyncFileDialog::new()
        .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif", "avif"])
        .pick_file()
        .await;
    let Some(file) = picked else { return Ok(false) };
    std::fs::create_dir_all(paths::appdata()).map_err(|e| e.to_string())?;
    std::fs::copy(file.path(), wallpaper_path()).map_err(|e| e.to_string())?;
    Ok(true)
}

fn wallpaper_data() -> Option<String> {
    let path = wallpaper_path();
    let bytes = std::fs::read(&path).ok()?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        _ => "application/octet-stream",
    };
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

async fn open_file() -> Result<Value, String> {
    let picked = rfd::AsyncFileDialog::new()
        .add_filter("Lua scripts", &["lua", "luau", "txt"])
        .add_filter("All files", &["*"])
        .pick_file()
        .await;
    let Some(file) = picked else { return Ok(Value::Null) };
    let path = file.path().to_path_buf();
    let content = tokio::fs::read_to_string(&path).await.map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok(json!({ "name": name, "content": content }))
}

async fn save_file(p: &Value) -> Result<Value, String> {
    let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("script.lua");
    let content = p.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let picked = rfd::AsyncFileDialog::new()
        .add_filter("Lua scripts", &["lua", "luau", "txt"])
        .add_filter("All files", &["*"])
        .set_file_name(name)
        .save_file()
        .await;
    let Some(file) = picked else { return Ok(Value::Null) };
    let path = file.path().to_path_buf();
    tokio::fs::write(&path, content).await.map_err(|e| e.to_string())?;
    let saved = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok(json!(saved))
}

async fn scripts_fetch(p: &Value) -> Result<Value, String> {
    let query = p.get("query").and_then(|v| v.as_str()).unwrap_or("");
    let mut pairs: Vec<(String, String)> = p
        .get("params")
        .and_then(|v| v.as_object())
        .map(|obj| {
            obj.iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.as_str().map(String::from).unwrap_or_else(|| v.to_string()),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let base = if query.is_empty() {
        "https://scriptblox.com/api/script/fetch"
    } else {
        "https://scriptblox.com/api/script/search"
    };
    if !query.is_empty() {
        pairs.push(("q".into(), query.into()));
        pairs.push(("mode".into(), "free".into()));
    }
    let url = reqwest::Url::parse_with_params(base, &pairs).map_err(|e| e.to_string())?;
    let body = updates::get_json(url.as_str()).await?;
    let result = body.get("result").cloned().unwrap_or(Value::Null);
    if !result.get("scripts").map_or(false, |s| s.is_array()) {
        return Err("ScriptBlox returned no results".into());
    }
    Ok(result)
}

fn safe_int(v: &Value) -> Option<i64> {
    let n = v.as_i64()?;
    if (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&n) {
        Some(n)
    } else {
        None
    }
}

async fn pick_roblox_folder() -> Result<Value, String> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Choose your Roblox installation folder")
        .pick_folder()
        .await;
    let Some(folder) = picked else { return Ok(Value::Null) };
    let path = folder.path().to_path_buf();
    if !sources::contains_install(&path) {
        return Err("That folder does not contain RobloxPlayerBeta.exe. Pick the Roblox Versions folder or a version- folder inside it.".into());
    }
    sources::set_manual(Some(&path))?;
    Ok(json!(path.to_string_lossy()))
}

fn clear_roblox_folder() -> Result<(), String> {
    sources::set_manual(None)
}

async fn roblox_games(p: &Value) -> Result<Value, String> {    let ids: Vec<String> = p
        .as_array()
        .map(|list| list.iter().filter_map(safe_int).take(50).map(|n| n.to_string()).collect())
        .unwrap_or_default();
    if ids.is_empty() {
        return Ok(json!([]));
    }
    let list = ids.join(",");
    let games_url = format!("https://games.roblox.com/v1/games?universeIds={list}");
    let thumbs_url = format!(
        "https://thumbnails.roblox.com/v1/games/multiget/thumbnails?universeIds={list}&countPerUniverse=1&defaults=true&size=768x432&format=Png"
    );
    let (games, thumbs) = tokio::join!(updates::get_json(&games_url), updates::get_json(&thumbs_url));
    let games = games?;
    let thumbs = thumbs?;
    let empty: Vec<Value> = Vec::new();
    let thumbs_data = thumbs.get("data").and_then(|d| d.as_array()).unwrap_or(&empty);
    let out: Vec<Value> = games
        .get("data")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|g| {
            let uid = g.get("id").cloned().unwrap_or(Value::Null);
            let cover = thumbs_data
                .iter()
                .find(|t| t.get("universeId") == Some(&uid))
                .and_then(|t| t.get("thumbnails"))
                .and_then(|t| t.get(0))
                .and_then(|t| t.get("imageUrl"))
                .and_then(|u| u.as_str())
                .unwrap_or("");
            json!({
                "universeId": g.get("id").cloned().unwrap_or(Value::Null),
                "placeId": g.get("rootPlaceId").cloned().unwrap_or(Value::Null),
                "name": g.get("name").cloned().unwrap_or(Value::Null),
                "creator": g.get("creator").and_then(|c| c.get("name")).cloned().unwrap_or(json!("")),
                "playing": g.get("playing").cloned().unwrap_or(json!(0)),
                "cover": cover,
            })
        })
        .collect();
    Ok(Value::Array(out))
}

async fn roblox_universe(p: &Value) -> Result<Value, String> {
    let place_id = safe_int(p).ok_or_else(|| "That is not a place ID".to_string())?;
    let body = updates::get_json(&format!(
        "https://apis.roblox.com/universes/v1/places/{place_id}/universe"
    ))
    .await?;
    Ok(body.get("universeId").cloned().unwrap_or(Value::Null))
}

async fn roblox_user(p: &Value) -> Result<Value, String> {
    let username = p.as_str().unwrap_or("");
    let res = updates::http_client()
        .post("https://users.roblox.com/v1/usernames/users")
        .header("Content-Type", "application/json")
        .json(&json!({ "usernames": [username], "excludeBannedUsers": true }))
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let found: Value = res.json().await.map_err(|e| e.to_string())?;
    let Some(user) = found
        .get("data")
        .and_then(|d| d.as_array())
        .and_then(|d| d.first())
        .cloned()
    else {
        return Ok(Value::Null);
    };
    let id = user.get("id").cloned().unwrap_or(Value::Null);
    let heads = updates::get_json(&format!(
        "https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds={}&size=150x150&format=Png&isCircular=false",
        id.as_i64().map(|n| n.to_string()).unwrap_or_default()
    ))
    .await
    .ok();
    let avatar = heads
        .and_then(|h| {
            h.get("data")
                .and_then(|d| d.as_array())
                .and_then(|d| d.first())
                .and_then(|u| u.get("imageUrl"))
                .and_then(|u| u.as_str())
                .map(String::from)
        })
        .unwrap_or_default();
    Ok(json!({
        "id": id,
        "name": user.get("name").cloned().unwrap_or(Value::Null),
        "displayName": user.get("displayName").cloned().unwrap_or(Value::Null),
        "avatar": avatar,
    }))
}

fn pid_of(p: &Value) -> Option<u32> {
    p.get("pid").and_then(|v| v.as_u64()).map(|n| n as u32)
}

fn initial_kind() -> &'static str {
    match updates::installed() {
        Some(i) if !i.client.is_empty() => "app",
        _ => "setup",
    }
}

#[tauri::command]
async fn orion(app: AppHandle, channel: String, payload: Option<Value>) -> Result<Value, String> {
    let p = payload.unwrap_or(Value::Null);
    match channel.as_str() {
        "window:minimize" => {
            main_window(&app)?.minimize().map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "window:maximize" => {
            let win = main_window(&app)?;
            if win.is_maximized().unwrap_or(false) {
                win.unmaximize().map_err(|e| e.to_string())?;
            } else {
                win.maximize().map_err(|e| e.to_string())?;
            }
            Ok(Value::Null)
        }
        "window:close" => {
            main_window(&app)?.close().map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "window:kind" => Ok(json!(initial_kind())),
        "versions" => Ok(updates::versions().await),
        "install:start" => {
            updates::install(app.clone()).await?;
            Ok(Value::Null)
        }
        "install:reinstall" => {
            let method = p.get("method").and_then(|v| v.as_str()).map(String::from);
            updates::reinstall(app.clone(), method).await?;
            Ok(Value::Null)
        }
        "install:delete" => {
            updates::delete_files()?;
            Ok(Value::Null)
        }
        "install:method" => {
            let method = p.get("method").and_then(|v| v.as_str()).unwrap_or("");
            updates::set_method(method)?;
            Ok(Value::Null)
        }
        "install:cancel" => {
            updates::cancel();
            Ok(Value::Null)
        }
        "gates:get" => Ok(gates::gates()),
        "gates:set" => {
            let gate = p.get("gate").and_then(|v| v.as_str()).unwrap_or("");
            let on = p.get("on").and_then(|v| v.as_bool()).unwrap_or(false);
            gates::set_gate(gate, on)?;
            Ok(Value::Null)
        }
        "client:launch" => roblox::launch(&p).await,
        "client:inject" => roblox::inject(&p).await,
        "client:inject-cancel" => {
            roblox::cancel_inject(p.as_u64().unwrap_or(0) as u32);
            Ok(Value::Null)
        }
        "client:find" => roblox::find_client(&p).await,
        "client:running" => Ok(json!(roblox::running(p.as_u64().unwrap_or(0) as u32))),
        "client:close" => {
            roblox::close_client(p.as_u64().unwrap_or(0) as u32);
            Ok(Value::Null)
        }
        "client:poll" => roblox::poll(&p).await,
        "client:execute" => {
            roblox::execute(&p).await?;
            Ok(Value::Null)
        }
        "discord:presence" => {
            let presence: Option<discord::Presence> =
                serde_json::from_value(p).map_err(|e| e.to_string())?;
            discord::set_presence(presence);
            Ok(Value::Null)
        }
        "browser:open" => {
            open_external(p.as_str().unwrap_or(""))?;
            Ok(Value::Null)
        }
        "wallpaper:pick" => Ok(json!(pick_wallpaper().await?)),
        "wallpaper:data" => Ok(wallpaper_data().map(Value::String).unwrap_or(Value::Null)),
        "file:open" => open_file().await,
        "file:save" => save_file(&p).await,
        "scripts:fetch" => scripts_fetch(&p).await,
        "roblox:games" => roblox_games(&p).await,
        "roblox:universe" => roblox_universe(&p).await,
        "roblox:user" => roblox_user(&p).await,
        "roblox:pick" => pick_roblox_folder().await,
        "roblox:source-clear" => {
            clear_roblox_folder()?;
            Ok(Value::Null)
        }
        "roblox:restore" => Ok(json!(updates::restore_roblox()?)),
        "module:state" => Ok(module_settings::module_state(pid_of(&p)).await),
        "module:settings-set" => {
            let key = p.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let value = p.get("value").cloned().unwrap_or(Value::Null);
            module_settings::settings_set(pid_of(&p), key, &value).await
        }
        "module:dispatch" => module_settings::dispatch(pid_of(&p), &p).await,
        "module:unload" => module_settings::unload(pid_of(&p)).await,
        "theme:get" => Ok(module_settings::theme_get()),
        "theme:set" => module_settings::theme_set(&p),
        "saveinstance:get" => Ok(module_settings::saveinstance_get(pid_of(&p)).await),
        "saveinstance:set" => module_settings::saveinstance_set(pid_of(&p), &p).await,
        "saveinstance:run" => module_settings::saveinstance_run(pid_of(&p)).await,
        "autoexec:list" => Ok(module_settings::autoexec_list(pid_of(&p)).await),
        "autoexec:toggle" => module_settings::autoexec_toggle(pid_of(&p), &p).await,
        "autoexec:save" => module_settings::autoexec_save(pid_of(&p), &p).await,
        "autoexec:read" => module_settings::autoexec_read(pid_of(&p), &p).await,
        "blocklist:get" => Ok(module_settings::blocklist_get(pid_of(&p)).await),
        "blocklist:set" => module_settings::blocklist_set(pid_of(&p), &p).await,
        "emulator:state" => Ok(module_settings::emulator_state(pid_of(&p)).await),
        "emulator:setflag" => {
            module_settings::emulator_action(
                pid_of(&p),
                "emulator.setflag",
                json!({
                    "name": p.get("name").cloned().unwrap_or(Value::Null),
                    "value": p.get("value").cloned().unwrap_or(json!(0)),
                }),
            )
            .await
        }
        "emulator:console" => {
            module_settings::emulator_action(
                pid_of(&p),
                "emulator.console",
                json!({ "open": p.get("open").cloned().unwrap_or(json!(1)) }),
            )
            .await
        }
        "emulator:seed" => {
            module_settings::emulator_action(
                pid_of(&p),
                "emulator.seed",
                json!({ "profile": p.get("profile").cloned().unwrap_or(json!("")) }),
            )
            .await
        }
        "updater:check" => module_settings::updater_check(pid_of(&p)).await,
        "updater:trigger" => {
            let apply = p.get("apply").and_then(|v| v.as_bool()).unwrap_or(true);
            module_settings::updater_trigger(pid_of(&p), apply).await
        }
        _ => Err(format!("Unknown channel {channel}")),
    }
}

pub fn run() {
    tauri::Builder::default()
        .setup(|_app| {
            discord::init();
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Resized(_) = event {
                use std::sync::atomic::{AtomicBool, Ordering};
                static MAXIMIZED: AtomicBool = AtomicBool::new(false);
                let max = window.is_maximized().unwrap_or(false);
                if max != MAXIMIZED.swap(max, Ordering::SeqCst) {
                    let _ = window.emit("window-state", max);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![orion])
        .run(tauri::generate_context!())
        .expect("error while running Orion");
}
