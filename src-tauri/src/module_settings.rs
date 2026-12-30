use crate::{blocklist_data, gates, paths, roblox};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

// The module places its shared data in %LOCALAPPDATA%\Roblox\Versions\Orion.
// Workspace, autoexec and every config file live beside the Roblox version folders,
// so they survive Roblox updates. The marker gates stay in %APPDATA%\Orion.
fn orion_root() -> PathBuf {
    paths::clients().join("Orion")
}

fn config_path(name: &str) -> PathBuf {
    orion_root().join(name)
}

fn autoexec_dir() -> PathBuf {
    orion_root().join("autoexec")
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, bytes).map_err(|e| e.to_string())
}

fn read_text(path: &Path) -> Option<String> {
    match fs::read(path) {
        Ok(bytes) => Some(String::from_utf8_lossy(&bytes).to_string()),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(_) => None,
    }
}

fn as_i64_loose(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().filter(|f| f.is_finite()).map(|f| f.round() as i64))
}

// ---- Theme -----------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct ThemeConfig {
    pub theme: i64,
    pub blur: i64,
    pub alpha: i64,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self { theme: 0, blur: 28, alpha: 76 }
    }
}

impl ThemeConfig {
    fn normalized(self) -> Self {
        Self {
            theme: self.theme.clamp(0, 11),
            blur: self.blur.clamp(10, 50),
            alpha: self.alpha.clamp(40, 100),
        }
    }

    fn to_json(self) -> Value {
        json!({ "theme": self.theme, "blur": self.blur, "alpha": self.alpha })
    }
}

pub fn load_theme() -> ThemeConfig {
    let mut cfg = ThemeConfig::default();
    let Some(text) = read_text(&config_path("ui_theme.cfg")) else {
        return cfg.normalized();
    };
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        let key = tokens[i];
        let Some(value) = tokens.get(i + 1) else { break };
        match key {
            "theme" => {
                if let Ok(n) = value.parse::<i64>() {
                    cfg.theme = n;
                }
            }
            "blur" => {
                if let Ok(n) = value.parse::<f32>() {
                    cfg.blur = (n.clamp(10.0, 50.0) + 0.5) as i64;
                }
            }
            "alpha" => {
                if let Ok(n) = value.parse::<i64>() {
                    cfg.alpha = n;
                }
            }
            _ => {}
        }
        i += 2;
    }
    cfg.normalized()
}

pub fn save_theme(cfg: ThemeConfig) -> Result<ThemeConfig, String> {
    let cfg = cfg.normalized();
    let text = format!("theme {}\nblur {}\nalpha {}\n", cfg.theme, cfg.blur, cfg.alpha);
    write_file(&config_path("ui_theme.cfg"), text.as_bytes())?;
    Ok(cfg)
}

pub fn theme_get() -> Value {
    load_theme().to_json()
}

pub fn theme_set(patch: &Value) -> Result<Value, String> {
    let mut cfg = load_theme();
    if let Some(n) = patch.get("theme").and_then(as_i64_loose) {
        cfg.theme = n;
    }
    if let Some(n) = patch.get("blur").and_then(as_i64_loose) {
        cfg.blur = n;
    }
    if let Some(n) = patch.get("alpha").and_then(as_i64_loose) {
        cfg.alpha = n;
    }
    Ok(save_theme(cfg)?.to_json())
}

// ---- SaveInstance ----------------------------------------------------------

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveInstanceConfig {
    pub use_game_name: bool,
    pub add_timestamp: bool,
    pub unique_file_names: bool,
    pub copy_to_clipboard: bool,
    pub open_folder_after_save: bool,
    pub custom_file_name: String,
    pub output_subfolder: String,
    pub output_format: String,
    pub resume: bool,

    pub skip_save_instance: bool,
    pub decompile_scripts: bool,
    pub decompile_limit: i64,
    pub decompiler_flags: String,
    pub save_players: bool,
    pub save_player_characters: bool,
    pub save_nil_instances: bool,
    pub ignore_archivable: bool,
    pub noscripts: bool,

    pub skip_derived_props: bool,
    pub skip_part_noise: bool,
    pub skip_legacy_noise: bool,
    pub skip_ui_noise: bool,
    pub skip_visual_extras: bool,
    pub ignore_names: String,
    pub ignore_classes: String,
    pub skip_properties: String,

    pub chunk_start_ms: i64,
    pub chunk_step_ms: i64,
    pub chunk_max_ms: i64,
    pub instance_timeout_ms: i64,
    pub show_progress_window: bool,
}

impl Default for SaveInstanceConfig {
    fn default() -> Self {
        Self {
            use_game_name: true,
            add_timestamp: true,
            unique_file_names: false,
            copy_to_clipboard: false,
            open_folder_after_save: false,
            custom_file_name: String::new(),
            output_subfolder: String::new(),
            output_format: "rbxl".into(),
            resume: true,

            skip_save_instance: false,
            decompile_scripts: true,
            decompile_limit: 1000,
            decompiler_flags: String::new(),
            save_players: false,
            save_player_characters: false,
            save_nil_instances: false,
            ignore_archivable: false,
            noscripts: false,

            skip_derived_props: true,
            skip_part_noise: true,
            skip_legacy_noise: true,
            skip_ui_noise: true,
            skip_visual_extras: false,
            ignore_names: String::new(),
            ignore_classes: String::new(),
            skip_properties: String::new(),

            chunk_start_ms: 10,
            chunk_step_ms: 2,
            chunk_max_ms: 56,
            instance_timeout_ms: 1000,
            show_progress_window: true,
        }
    }
}

impl SaveInstanceConfig {
    fn normalize(&mut self) {
        if self.output_format != "rbxl" && self.output_format != "rbxmx" {
            self.output_format = "rbxl".into();
        }
        self.chunk_start_ms = self.chunk_start_ms.clamp(4, 200);
        self.chunk_step_ms = self.chunk_step_ms.clamp(0, 32);
        self.chunk_max_ms = self.chunk_max_ms.clamp(8, 300);
        self.instance_timeout_ms = self.instance_timeout_ms.clamp(50, 30000);
        self.decompile_limit = self.decompile_limit.clamp(0, 1000);
    }
}

fn load_saveinstance_local() -> SaveInstanceConfig {
    let defaults = SaveInstanceConfig::default();
    let mut cfg = defaults.clone();
    if let Some(text) = read_text(&config_path("saveinstance.json")) {
        if let Ok(root) = serde_json::from_str::<Value>(&text) {
            if root.is_object() {
                // The module reads each field independently; one bad value
                // must not reset every other choice the user made.
                cfg = merge_saveinstance(&defaults, &root);
            }
        }
    }
    cfg.normalize();
    cfg
}

fn save_saveinstance_local(cfg: &SaveInstanceConfig) -> Result<SaveInstanceConfig, String> {
    let mut cfg = cfg.clone();
    cfg.normalize();
    let pretty = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    write_file(&config_path("saveinstance.json"), pretty.as_bytes())?;
    Ok(cfg)
}

fn merge_saveinstance(base: &SaveInstanceConfig, patch: &Value) -> SaveInstanceConfig {
    let Ok(mut base_val) = serde_json::to_value(base) else {
        return base.clone();
    };
    if let (Some(base_obj), Some(patch_obj)) = (base_val.as_object_mut(), patch.as_object()) {
        for (key, value) in patch_obj {
            let compatible = match base_obj.get(key) {
                Some(Value::Bool(_)) => value.is_boolean(),
                Some(Value::Number(_)) => value.is_i64() || value.is_u64(),
                Some(Value::String(_)) => value.is_string(),
                _ => false,
            };
            if compatible {
                base_obj.insert(key.clone(), value.clone());
            }
        }
    }
    serde_json::from_value::<SaveInstanceConfig>(base_val)
        .map(|mut cfg| {
            cfg.normalize();
            cfg
        })
        .unwrap_or_else(|_| base.clone())
}

pub async fn saveinstance_get(pid: Option<u32>) -> Value {
    if roblox::bridge_attached(pid) {
        if let Ok(v) = roblox::bridge_call(pid, "saveinstance.get", json!({}), 4000).await {
            return v;
        }
    }
    serde_json::to_value(load_saveinstance_local()).unwrap_or_else(|_| json!({}))
}

pub async fn saveinstance_set(pid: Option<u32>, payload: &Value) -> Result<Value, String> {
    let patch = payload.get("config").unwrap_or(payload);
    if roblox::bridge_attached(pid) {
        let res = roblox::bridge_call(pid, "saveinstance.set", json!({ "config": patch }), 4000).await?;
        return Ok(res);
    }
    let merged = merge_saveinstance(&load_saveinstance_local(), patch);
    let cfg = save_saveinstance_local(&merged)?;
    serde_json::to_value(cfg).map_err(|e| e.to_string())
}

pub async fn saveinstance_run(pid: Option<u32>) -> Result<Value, String> {
    roblox::bridge_call(pid, "saveinstance.run", json!({}), 6000).await
}

// ---- Toggle key ------------------------------------------------------------

pub fn toggle_key_vk() -> u32 {
    let default = 0x2D; // VK_INSERT
    let Some(text) = read_text(&config_path("toggle_key.txt")) else {
        return default;
    };
    let first = text.split_whitespace().next().unwrap_or("");
    match first.parse::<u32>() {
        Ok(v) if (0x08..=0xFE).contains(&v) => v,
        _ => default,
    }
}

#[cfg(windows)]
fn native_key_name(vk: u32) -> Option<String> {
    #[link(name = "user32")]
    extern "system" {
        fn MapVirtualKeyA(code: u32, map_type: u32) -> u32;
        fn GetKeyNameTextA(lparam: i32, buffer: *mut u8, size: i32) -> i32;
    }
    unsafe {
        let scan = MapVirtualKeyA(vk, 0);
        if scan == 0 {
            return None;
        }
        let mut buffer = [0u8; 64];
        let len = GetKeyNameTextA((scan << 16) as i32, buffer.as_mut_ptr(), buffer.len() as i32);
        if len > 0 {
            return Some(String::from_utf8_lossy(&buffer[..len as usize]).to_string());
        }
    }
    None
}

pub fn toggle_key_name(vk: u32) -> String {
    let special = match vk {
        0x2D => Some("Insert"),
        0x2E => Some("Delete"),
        0x24 => Some("Home"),
        0x23 => Some("End"),
        0x21 => Some("PageUp"),
        0x22 => Some("PageDown"),
        0xA1 => Some("Right Shift"),
        0xA0 => Some("Left Shift"),
        0x10 => Some("Shift"),
        0xA3 => Some("Right Ctrl"),
        0x11 => Some("Ctrl"),
        0xA5 => Some("Right Alt"),
        0x12 => Some("Alt"),
        0x09 => Some("Tab"),
        0xC0 => Some("~"),
        _ => None,
    };
    if let Some(name) = special {
        return name.to_string();
    }
    if (0x70..=0x7B).contains(&vk) {
        return format!("F{}", vk - 0x70 + 1);
    }
    #[cfg(windows)]
    if let Some(name) = native_key_name(vk) {
        return name;
    }
    if (0x41..=0x5A).contains(&vk) {
        return ((vk as u8) as char).to_string();
    }
    if (0x30..=0x39).contains(&vk) {
        return ((vk as u8) as char).to_string();
    }
    match vk {
        0x20 => "Space".into(),
        0x0D => "Enter".into(),
        0x1B => "Escape".into(),
        0x25 | 0x26 | 0x27 | 0x28 => ["Left", "Up", "Right", "Down"][(vk - 0x25) as usize].into(),
        _ => format!("VK 0x{vk:02X}"),
    }
}

fn write_toggle_key(vk: u32) -> Result<(), String> {
    if !(0x08..=0xFE).contains(&vk) {
        return Err("That key cannot be used".into());
    }
    write_file(&config_path("toggle_key.txt"), vk.to_string().as_bytes())
}

// ---- Fallback settings without an attached module --------------------------

fn gate_value(gates: &Value, key: &str) -> bool {
    gates.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

pub fn fallback_settings() -> Value {
    let g = gates::gates();
    let vk = toggle_key_vk();
    json!({
        "antiAfk": false,
        "autoExec": gate_value(&g, "autoexec"),
        "internalUI": gate_value(&g, "internal-ui"),
        "fpsOverlay": gate_value(&g, "fps-overlay"),
        "mcp": gate_value(&g, "mcp"),
        "logs": gate_value(&g, "logs"),
        "oth": gate_value(&g, "oth"),
        "raknet": gate_value(&g, "raknet"),
        "net": gate_value(&g, "net"),
        "autoUpdate": gate_value(&g, "auto-update"),
        "toggleKey": toggle_key_name(vk),
        "toggleKeyVk": vk,
    })
}

const SETTING_GATES: &[(&str, &str)] = &[
    ("autoExec", "autoexec"),
    ("internalUI", "internal-ui"),
    ("fpsOverlay", "fps-overlay"),
    ("mcp", "mcp"),
    ("logs", "logs"),
    ("oth", "oth"),
    ("raknet", "raknet"),
    ("net", "net"),
    ("autoUpdate", "auto-update"),
];

pub async fn settings_set(pid: Option<u32>, key: &str, value: &Value) -> Result<Value, String> {
    if key == "toggleKeyVk" {
        let vk = value
            .as_u64()
            .filter(|v| (0x08..=0xFE).contains(v))
            .ok_or_else(|| "That key cannot be used".to_string())? as u32;
        write_toggle_key(vk)?;
        if roblox::bridge_attached(pid) {
            let out = roblox::bridge_call(
                pid,
                "settings.set",
                json!({ "key": "toggleKeyVk", "value": vk }),
                4000,
            )
            .await?;
            return Ok(out);
        }
        return Ok(fallback_settings());
    }

    let gate_id = SETTING_GATES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, g)| *g);

    if let Some(gate) = gate_id {
        let on = value.as_bool().ok_or_else(|| "The switch needs true or false".to_string())?;
        if roblox::bridge_attached(pid) {
            let out = roblox::bridge_call(
                pid,
                "settings.set",
                json!({ "key": key, "value": on }),
                4000,
            )
            .await;
            gates::set_gate(gate, on)?;
            if let Ok(mut settings) = out {
                if let Some(obj) = settings.as_object_mut() {
                    obj.insert(key.to_string(), Value::Bool(on));
                }
                return Ok(settings);
            }
            return Ok(fallback_settings());
        }
        gates::set_gate(gate, on)?;
        return Ok(fallback_settings());
    }

    if key == "antiAfk" {
        let on = value.as_bool().ok_or_else(|| "The switch needs true or false".to_string())?;
        if !roblox::bridge_attached(pid) {
            return Err("Attach Roblox to change Anti-AFK".into());
        }
        return roblox::bridge_call(
            pid,
            "settings.set",
            json!({ "key": "antiAfk", "value": on }),
            4000,
        )
        .await;
    }

    Err(format!("Unknown setting {key}"))
}

pub async fn module_state(pid: Option<u32>) -> Value {
    if roblox::bridge_attached(pid) {
        if let Ok(state) = roblox::bridge_call(pid, "state", json!({}), 4000).await {
            let mcp = roblox::bridge_call(pid, "mcp.info", json!({}), 2500)
                .await
                .unwrap_or(Value::Null);
            let settings = state.get("settings").cloned().unwrap_or_else(fallback_settings);
            return json!({
                "attached": true,
                "state": state,
                "mcp": mcp,
                "settings": settings,
            });
        }
    }
    json!({
        "attached": false,
        "state": Value::Null,
        "mcp": Value::Null,
        "settings": fallback_settings(),
    })
}

pub async fn dispatch(pid: Option<u32>, payload: &Value) -> Result<Value, String> {
    let code = payload
        .get("code")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Nothing to execute".to_string())?;
    let mode = payload.get("mode").and_then(|v| v.as_str()).unwrap_or("current");
    roblox::bridge_call(
        pid,
        "dispatch.exec",
        json!({ "code": code, "mode": mode }),
        30_000,
    )
    .await
}

pub async fn updater_check(pid: Option<u32>) -> Result<Value, String> {
    if roblox::bridge_attached(pid) {
        return roblox::bridge_call(pid, "updater.check", json!({}), 8000).await;
    }
    Ok(json!({
        "message": "Attach Roblox to check for module updates",
        "available": false,
        "updating": false,
        "availableVersion": "",
    }))
}

pub async fn updater_trigger(pid: Option<u32>, apply: bool) -> Result<Value, String> {
    if !roblox::bridge_attached(pid) {
        return Err("Attach Roblox to update the module".into());
    }
    roblox::bridge_call(pid, "updater.trigger", json!({ "apply": apply }), 8000).await
}

pub async fn unload(pid: Option<u32>) -> Result<Value, String> {
    if !roblox::bridge_attached(pid) {
        return Err("No Roblox client is attached".into());
    }
    let out = roblox::bridge_call(pid, "unload", json!({}), 4000).await?;
    Ok(out)
}

// ---- Auto-Exec -------------------------------------------------------------

fn is_script_ext(ext: &str) -> bool {
    matches!(ext, ".txt" | ".lua" | ".luau")
}

fn lower_ext(path: &Path) -> String {
    path.extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default()
}

fn is_script_file(path: &Path) -> bool {
    is_script_ext(&lower_ext(path))
}

fn is_disabled_script_file(path: &Path) -> bool {
    if lower_ext(path) != ".disabled" {
        return false;
    }
    let Some(stem) = path.file_stem() else { return false };
    is_script_ext(&lower_ext(Path::new(stem)))
}

fn collect_scripts_in_dir(dir: &Path, place_id: u64, out: &mut Vec<Value>) {
    let Ok(read_dir) = fs::read_dir(dir) else { return };
    let mut local: Vec<(String, Value)> = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let Some(file_name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
            continue;
        };
        if is_script_file(&path) {
            local.push((
                file_name.clone(),
                json!({
                    "name": file_name,
                    "fullPath": path.to_string_lossy(),
                    "placeId": place_id,
                    "enabled": true,
                }),
            ));
        } else if is_disabled_script_file(&path) {
            let Some(stem) = path.file_stem() else { continue };
            let name = stem.to_string_lossy().to_string();
            local.push((
                name.clone(),
                json!({
                    "name": name,
                    "fullPath": path.to_string_lossy(),
                    "placeId": place_id,
                    "enabled": false,
                }),
            ));
        }
    }
    local.sort_by(|a, b| a.0.cmp(&b.0));
    out.extend(local.into_iter().map(|(_, v)| v));
}

fn list_autoexec_local(place_id: u64) -> Value {
    let mut scripts = Vec::new();
    let root = autoexec_dir();
    collect_scripts_in_dir(&root, 0, &mut scripts);
    if place_id != 0 {
        collect_scripts_in_dir(&root.join(place_id.to_string()), place_id, &mut scripts);
    }
    json!({ "placeId": place_id, "scripts": scripts })
}

pub async fn autoexec_list(pid: Option<u32>) -> Value {
    if roblox::bridge_attached(pid) {
        if let Ok(v) = roblox::bridge_call(pid, "autoexec.list", json!({}), 4000).await {
            return v;
        }
    }
    list_autoexec_local(0)
}

fn resolve_contained(root: &Path, candidate: &Path) -> Option<PathBuf> {
    let _ = fs::create_dir_all(root);
    let root = fs::canonicalize(root).ok()?;
    let candidate = fs::canonicalize(candidate).ok()?;
    if candidate == root || !candidate.starts_with(&root) {
        return None;
    }
    Some(candidate)
}

pub async fn autoexec_toggle(pid: Option<u32>, payload: &Value) -> Result<Value, String> {
    let full = payload
        .get("fullPath")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing script path".to_string())?;
    let enabled = payload.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
    if roblox::bridge_attached(pid) {
        let res = roblox::bridge_call(
            pid,
            "autoexec.toggle",
            json!({ "fullPath": full, "enabled": enabled }),
            4000,
        )
        .await?;
        if res.get("ok").and_then(|v| v.as_bool()) == Some(false) {
            return Err("Could not update the autoexec script".into());
        }
        return Ok(res);
    }
    let root = autoexec_dir();
    let src = resolve_contained(&root, Path::new(full))
        .ok_or_else(|| "That script is outside the autoexec folder".to_string())?;
    if !src.is_file() {
        return Err("The autoexec script no longer exists".into());
    }
    if enabled {
        if !is_disabled_script_file(&src) {
            return Ok(json!({ "ok": true }));
        }
        let stem = src.file_stem().ok_or_else(|| "Bad script name".to_string())?;
        let dst = src.with_file_name(stem);
        fs::rename(&src, &dst).map_err(|e| e.to_string())?;
    } else {
        if is_disabled_script_file(&src) {
            return Ok(json!({ "ok": true }));
        }
        if !is_script_file(&src) {
            return Err("Not an autoexec script".into());
        }
        let mut name = src.as_os_str().to_os_string();
        name.push(".disabled");
        fs::rename(&src, PathBuf::from(name)).map_err(|e| e.to_string())?;
    }
    Ok(json!({ "ok": true }))
}

fn sanitize_autoexec_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            out.push('_');
        } else {
            out.push(c);
        }
    }
    if out.is_empty() {
        "script.lua".into()
    } else {
        out
    }
}

pub async fn autoexec_save(pid: Option<u32>, payload: &Value) -> Result<Value, String> {
    let name = payload
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "The script needs a name".to_string())?;
    let content = payload.get("content").and_then(|v| v.as_str()).unwrap_or("");
    let place_id = payload.get("placeId").and_then(|v| v.as_u64()).unwrap_or(0);
    if roblox::bridge_attached(pid) {
        let res = roblox::bridge_call(
            pid,
            "autoexec.save",
            json!({ "name": name, "content": content, "placeId": place_id }),
            5000,
        )
        .await?;
        if res.get("ok").and_then(|v| v.as_bool()) == Some(false) {
            return Err("Could not save the autoexec script".into());
        }
        return Ok(res);
    }
    let safe = sanitize_autoexec_name(name);
    let dir = if place_id != 0 {
        autoexec_dir().join(place_id.to_string())
    } else {
        autoexec_dir()
    };
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut file_path = dir.join(&safe);
    if !is_script_file(&file_path) {
        let mut os = file_path.as_os_str().to_os_string();
        os.push(".lua");
        file_path = PathBuf::from(os);
    }
    write_file(&file_path, content.as_bytes())?;
    Ok(json!({ "ok": true, "name": name, "placeId": place_id }))
}

pub async fn autoexec_read(pid: Option<u32>, payload: &Value) -> Result<Value, String> {
    let full = payload
        .get("fullPath")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing script path".to_string())?;
    if roblox::bridge_attached(pid) {
        return roblox::bridge_call(pid, "autoexec.read", json!({ "fullPath": full }), 4000).await;
    }
    let src = resolve_contained(&autoexec_dir(), Path::new(full))
        .ok_or_else(|| "That script is outside the autoexec folder".to_string())?;
    let mut bytes = fs::read(&src).map_err(|_| "Could not read autoexec script".to_string())?;
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        bytes.drain(..3);
    }
    let source = String::from_utf8_lossy(&bytes).to_string();
    if source.is_empty() {
        return Err("Could not read autoexec script".into());
    }
    Ok(json!({ "content": source }))
}

// ---- Blocklist -------------------------------------------------------------

struct BlocklistData {
    allowed_functions: BTreeSet<String>,
    allowed_services: BTreeSet<String>,
    schema: i64,
    migrated: bool,
    had_invalid: bool,
    incompatible: bool,
    note: String,
    unknown_functions: Vec<String>,
    unknown_services: Vec<String>,
}

fn lower_names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| n.to_ascii_lowercase()).collect()
}

fn save_blocklist_local(allowed_functions: &BTreeSet<String>, allowed_services: &BTreeSet<String>) -> Result<(), String> {
    let value = json!({
        "schema": 4,
        "disabled_functions": allowed_functions.iter().collect::<Vec<_>>(),
        "disabled_services": allowed_services.iter().collect::<Vec<_>>(),
    });
    let pretty = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    write_file(&config_path("blocklist.json"), pretty.as_bytes())
}

fn default_blocklist_sets() -> (BTreeSet<String>, BTreeSet<String>) {
    // The file stores entries whose block is disabled (allowed). Everything
    // except the default-dangerous set starts out unblocked.
    let blocked_by_default = lower_names(blocklist_data::DEFAULT_DISABLED_FUNCTIONS);
    let functions = lower_names(blocklist_data::FUNCTIONS)
        .into_iter()
        .filter(|name| !blocked_by_default.contains(name))
        .collect();
    let blocked_services = lower_names(blocklist_data::DEFAULT_DISABLED_SERVICES);
    let services = lower_names(blocklist_data::SERVICES)
        .into_iter()
        .filter(|name| !blocked_services.contains(name))
        .collect();
    (functions, services)
}

fn load_blocklist_local() -> BlocklistData {
    let (default_funcs, default_services) = default_blocklist_sets();
    let mut data = BlocklistData {
        allowed_functions: default_funcs,
        allowed_services: default_services,
        schema: 4,
        migrated: false,
        had_invalid: false,
        incompatible: false,
        note: String::new(),
        unknown_functions: Vec::new(),
        unknown_services: Vec::new(),
    };
    let path = config_path("blocklist.json");
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(_) => {
            let _ = save_blocklist_local(&data.allowed_functions, &data.allowed_services);
            data.note = "schema 4 ok".into();
            return data;
        }
    };
    let root: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(_) => Value::Null,
    };
    let obj = match root {
        Value::Object(obj) => obj,
        _ => {
            data.had_invalid = true;
            data.migrated = false;
            data.schema = 4;
            let _ = save_blocklist_local(&data.allowed_functions, &data.allowed_services);
            data.note = "invalid entries repaired".into();
            return data;
        }
    };

    let loaded_schema = obj.get("schema").and_then(as_i64_loose).unwrap_or(0);
    if !(0..=4).contains(&loaded_schema) {
        data.incompatible = true;
        data.had_invalid = true;
        data.schema = loaded_schema;
        data.note = format!("unsupported schema {loaded_schema} (supported 4); file left untouched");
        return data;
    }

    let mut load_list = |key: &str, target: &mut BTreeSet<String>, had_key: &mut bool| {
        let Some(value) = obj.get(key) else { return };
        let Some(list) = value.as_array() else {
            data.had_invalid = true;
            target.clear();
            return;
        };
        *had_key = true;
        target.clear();
        for item in list {
            let Some(text) = item.as_str() else {
                data.had_invalid = true;
                continue;
            };
            let lower = text.to_ascii_lowercase();
            if !lower.is_empty() && lower.len() <= 128 {
                target.insert(lower);
            } else {
                data.had_invalid = true;
            }
        }
    };
    let mut has_funcs = false;
    let mut has_services = false;
    load_list("disabled_functions", &mut data.allowed_functions, &mut has_funcs);
    load_list("disabled_services", &mut data.allowed_services, &mut has_services);
    if !has_funcs || !has_services {
        let (default_funcs, default_services) = default_blocklist_sets();
        if !has_funcs {
            data.allowed_functions = default_funcs;
        }
        if !has_services {
            data.allowed_services = default_services;
        }
    }

    let defaults_funcs = lower_names(blocklist_data::DEFAULT_DISABLED_FUNCTIONS);
    let defaults_services = lower_names(blocklist_data::DEFAULT_DISABLED_SERVICES);
    if loaded_schema < 4 {
        for name in &defaults_funcs {
            data.allowed_functions.remove(name);
        }
        for name in &defaults_services {
            data.allowed_services.remove(name);
        }
    }

    let known_funcs = lower_names(blocklist_data::FUNCTIONS);
    let known_services = lower_names(blocklist_data::SERVICES);
    let unknown_funcs: Vec<String> = data
        .allowed_functions
        .iter()
        .filter(|n| !known_funcs.contains(*n))
        .cloned()
        .collect();
    for name in &unknown_funcs {
        data.allowed_functions.remove(name);
    }
    let unknown_services: Vec<String> = data
        .allowed_services
        .iter()
        .filter(|n| !known_services.contains(*n))
        .cloned()
        .collect();
    for name in &unknown_services {
        data.allowed_services.remove(name);
    }
    data.unknown_functions = unknown_funcs;
    data.unknown_services = unknown_services;

    let migrated = loaded_schema < 4;
    if migrated || data.had_invalid || !data.unknown_functions.is_empty() || !data.unknown_services.is_empty() {
        data.migrated = migrated;
        data.schema = 4;
        let _ = save_blocklist_local(&data.allowed_functions, &data.allowed_services);
        let mut note = String::new();
        if migrated {
            note = format!("migrated from schema {loaded_schema} to 4");
        }
        if data.had_invalid {
            if !note.is_empty() {
                note.push_str("; ");
            }
            note.push_str("invalid entries repaired");
        }
        let unknown_count = data.unknown_functions.len() + data.unknown_services.len();
        if unknown_count > 0 {
            if !note.is_empty() {
                note.push_str("; ");
            }
            note.push_str(&format!(
                "removed {} unknown {}",
                unknown_count,
                if unknown_count == 1 { "entry" } else { "entries" }
            ));
            let names_iter = data.unknown_functions.iter().chain(data.unknown_services.iter());
            let shown: Vec<String> = names_iter.take(4).cloned().collect();
            if !shown.is_empty() {
                let mut list = shown.join(", ");
                if unknown_count > 4 {
                    list.push_str(&format!(", +{} more", unknown_count - 4));
                }
                note.push_str(&format!(" ({list})"));
            }
        }
        data.note = note;
    } else if data.note.is_empty() {
        data.note = "schema 4 ok".into();
    }
    data
}

fn blocklist_state_json(data: &BlocklistData, functions: &[(&str, bool)], services: &[(&str, bool)]) -> Value {
    let notice = data.migrated
        || data.had_invalid
        || data.incompatible
        || !data.unknown_functions.is_empty()
        || !data.unknown_services.is_empty();
    json!({
        "schema": data.schema,
        "migrated": data.migrated,
        "hadInvalid": data.had_invalid,
        "incompatible": data.incompatible,
        "notice": notice,
        "note": data.note,
        "unknownFunctions": data.unknown_functions,
        "unknownServices": data.unknown_services,
        "services": services.iter().map(|(name, blocked)| json!({"name": name, "blocked": blocked})).collect::<Vec<_>>(),
        "functions": functions.iter().map(|(name, blocked)| json!({"name": name, "blocked": blocked})).collect::<Vec<_>>(),
    })
}

fn local_blocklist_json(data: &BlocklistData) -> Value {
    let functions: Vec<(&str, bool)> = blocklist_data::FUNCTIONS
        .iter()
        .map(|name| {
            let lower = name.to_ascii_lowercase();
            (*name, !data.allowed_functions.contains(&lower))
        })
        .collect();
    let services: Vec<(&str, bool)> = blocklist_data::SERVICES
        .iter()
        .map(|name| {
            let lower = name.to_ascii_lowercase();
            (*name, !data.allowed_services.contains(&lower))
        })
        .collect();
    blocklist_state_json(data, &functions, &services)
}

pub async fn blocklist_get(pid: Option<u32>) -> Value {
    if roblox::bridge_attached(pid) {
        if let Ok(mut bridge) = roblox::bridge_call(pid, "blocklist.get", json!({}), 4000).await {
            let local = load_blocklist_local();
            let local_json = local_blocklist_json(&local);
            let local_note = local_json.get("note").and_then(|v| v.as_str()).unwrap_or("");
            let bridge_note = bridge.get("note").and_then(|v| v.as_str()).unwrap_or("");
            let custom_note = if !bridge_note.is_empty() && bridge_note != local_note {
                bridge_note.to_string()
            } else {
                local.note.clone()
            };
            let notice = bridge.get("migrated").and_then(|v| v.as_bool()).unwrap_or(false)
                || (!custom_note.is_empty() && custom_note != "schema 4 ok")
                || local_json.get("notice").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(obj) = bridge.as_object_mut() {
                obj.insert("note".into(), Value::String(custom_note));
                obj.insert("notice".into(), Value::Bool(notice));
                obj.entry("hadInvalid").or_insert(json!(local.had_invalid));
                obj.entry("incompatible").or_insert(json!(local.incompatible));
                obj.entry("unknownFunctions").or_insert(json!(local.unknown_functions));
                obj.entry("unknownServices").or_insert(json!(local.unknown_services));
            }
            return bridge;
        }
    }
    local_blocklist_json(&load_blocklist_local())
}

pub async fn blocklist_set(pid: Option<u32>, payload: &Value) -> Result<Value, String> {
    let kind = payload.get("kind").and_then(|v| v.as_str()).unwrap_or("function");
    let name = payload
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Missing name".to_string())?;
    let blocked = payload.get("blocked").and_then(|v| v.as_bool()).unwrap_or(true);
    let lower = name.to_ascii_lowercase();
    if kind == "service" {
        if !blocklist_data::SERVICES.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return Err("Unknown service".into());
        }
    } else if !blocklist_data::FUNCTIONS.iter().any(|n| n.eq_ignore_ascii_case(name)) {
        return Err("Unknown function".into());
    }

    if roblox::bridge_attached(pid) {
        roblox::bridge_call(
            pid,
            "blocklist.set",
            json!({ "kind": kind, "name": name, "blocked": blocked }),
            4000,
        )
        .await?;
        return Ok(blocklist_get(pid).await);
    }

    let mut data = load_blocklist_local();
    if kind == "service" {
        if blocked {
            data.allowed_services.remove(&lower);
        } else {
            data.allowed_services.insert(lower);
        }
    } else if blocked {
        data.allowed_functions.remove(&lower);
    } else {
        data.allowed_functions.insert(lower);
    }
    save_blocklist_local(&data.allowed_functions, &data.allowed_services)?;
    let fresh = load_blocklist_local();
    Ok(local_blocklist_json(&fresh))
}

// ---- Emulator --------------------------------------------------------------

pub async fn emulator_state(pid: Option<u32>) -> Value {
    if !roblox::bridge_attached(pid) {
        return json!({ "attached": false });
    }
    roblox::bridge_call(pid, "emulator.state", json!({}), 4000)
        .await
        .unwrap_or_else(|_| json!({ "attached": false }))
}

pub async fn emulator_action(pid: Option<u32>, method: &str, params: Value) -> Result<Value, String> {
    if !roblox::bridge_attached(pid) {
        return Err("Emulator not attached".into());
    }
    roblox::bridge_call(pid, method, params, 5000).await
}
