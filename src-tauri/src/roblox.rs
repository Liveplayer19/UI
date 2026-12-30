use crate::paths;
use crate::updates;
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::process::{Child, Command, Stdio};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::Duration;

// Orion Module runs a small server on 127.0.0.1 inside each client. It leaves the port and a
// one-time token in %LOCALAPPDATA%\Orion\bridge-<pid>.json. The token never leaves this process.
#[derive(Clone)]
struct Bridge {
    pid: u32,
    port: u16,
    token: String,
}

/// Clients that answered, by process id.
static KNOWN: LazyLock<Mutex<HashMap<u32, Bridge>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Files left by clients that are gone. Windows reuses process ids, so a live id proves nothing.
static STALE: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
/// Clients this Orion started, the only ones it may close.
static STARTED: LazyLock<Mutex<HashMap<u32, Child>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(windows)]
pub fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    if pid == 0 {
        return false;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut code);
        CloseHandle(handle);
        ok != 0 && code == 259
    }
}

#[cfg(windows)]
fn kill(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !handle.is_null() {
            TerminateProcess(handle, 1);
            CloseHandle(handle);
        }
    }
}

#[cfg(not(windows))]
pub fn alive(_pid: u32) -> bool {
    false
}
#[cfg(not(windows))]
fn kill(_pid: u32) {}

#[cfg(windows)]
fn module_loaded(pid: u32, name: &str) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, MODULEENTRY32W, TH32CS_SNAPMODULE,
        TH32CS_SNAPMODULE32,
    };
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) };
    if snapshot == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut entry: MODULEENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
    let mut found = false;
    unsafe {
        let mut ok = Module32FirstW(snapshot, &mut entry);
        while ok != 0 {
            let len = entry
                .szModule
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szModule.len());
            let module = String::from_utf16_lossy(&entry.szModule[..len]);
            if module.eq_ignore_ascii_case(name) {
                found = true;
                break;
            }
            ok = Module32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    found
}

#[cfg(not(windows))]
fn module_loaded(_pid: u32, _name: &str) -> bool {
    false
}

#[cfg(windows)]
fn inject_elevated(pid: u32, injector: &std::path::Path, dll: &std::path::Path, cwd: &std::path::Path) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let wide = |text: &OsStr| -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    };
    let verb = wide(OsStr::new("runas"));
    let file = wide(injector.as_os_str());
    let params = wide(OsStr::new(&format!("\"{}\" \"{}\"", pid, dll.display())));
    let dir = wide(cwd.as_os_str());
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.lpDirectory = dir.as_ptr();
    info.nShow = SW_HIDE;
    let ok = unsafe { ShellExecuteExW(&mut info) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_CANCELLED {
            return Err("The injector needs administrator rights. Accept the prompt and try again.".into());
        }
        return Err(format!("Windows could not start the injector ({code})."));
    }
    if info.hProcess.is_null() {
        return Err("The injector did not start. Try again.".into());
    }
    let waited = unsafe { WaitForSingleObject(info.hProcess, 45_000) };
    let mut code: u32 = 1;
    let got = unsafe { GetExitCodeProcess(info.hProcess, &mut code) };
    unsafe { CloseHandle(info.hProcess) };
    if waited != WAIT_OBJECT_0 {
        return Err("The injector did not finish in time. Close Roblox and try again.".into());
    }
    if got != 0 && code == 0 {
        Ok(())
    } else {
        Err("The injector could not load Module.dll. Close Roblox and try again, or check that your antivirus did not remove Module.dll.".into())
    }
}

#[cfg(not(windows))]
fn inject_elevated(_pid: u32, _injector: &std::path::Path, _dll: &std::path::Path, _cwd: &std::path::Path) -> Result<(), String> {
    Err("Injection is only available on Windows".into())
}

fn run_injector(pid: u32, injector: &std::path::Path, dll: &std::path::Path, cwd: &std::path::Path) -> Result<(), String> {
    let mut cmd = Command::new(injector);
    cmd.arg(pid.to_string())
        .arg(dll)
        .current_dir(cwd)
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = match cmd.output() {
        Ok(output) => output,
        Err(e) if e.raw_os_error() == Some(740) => return inject_elevated(pid, injector, dll, cwd),
        Err(e) => return Err(format!("Windows could not start the injector ({e})")),
    };
    if output.status.success() {
        return Ok(());
    }
    let text = format!(
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .to_lowercase();
    if text.contains("administrator") || text.contains("access is denied") {
        return inject_elevated(pid, injector, dll, cwd);
    }
    Err("The injector could not load Module.dll. Close Roblox and try again, or check that your antivirus did not remove Module.dll.".into())
}

/// Waits for the stock client to load its DLL, then runs the injector against it.
pub async fn inject(p: &Value) -> Result<Value, String> {
    let pid = p
        .get("pid")
        .and_then(|v| v.as_u64())
        .filter(|n| *n > 0 && *n <= u32::MAX as u64)
        .ok_or_else(|| "That is not a Roblox process".to_string())? as u32;
    let dir = paths::bin_dir();
    let injector = dir.join("OrionInjector.exe");
    let dll = dir.join("Module.dll");
    if !injector.exists() || !dll.exists() {
        return Err("The injector is not installed yet. Install or update Orion from Overview on Home.".into());
    }
    let end = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        if !alive(pid) {
            return Err("Roblox closed before Orion could inject the module.".into());
        }
        if module_loaded(pid, "RobloxPlayerBeta.dll") {
            break;
        }
        if tokio::time::Instant::now() >= end {
            return Err("Roblox did not finish starting, so the module could not be injected.".into());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let run = tokio::task::spawn_blocking(move || run_injector(pid, &injector, &dll, &dir));
    tokio::time::timeout(Duration::from_secs(45), run)
        .await
        .map_err(|_| "The injector did not finish in time. Close Roblox and try again.".to_string())?
        .map_err(|e| e.to_string())?
        .map(|_| json!({ "pid": pid }))
}

enum AskError {
    Bridge(String),
    Other(String),
}

impl AskError {
    fn is_refused(&self) -> bool {
        match self {
            AskError::Bridge(_) => true,
            AskError::Other(message) => {
                let text = message.to_lowercase();
                text.contains("refused") || text.contains("connect")
            }
        }
    }
}

fn ask_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::new())
}

async fn ask(bridge: &Bridge, method: &str, params: Value, timeout_ms: u64) -> Result<Value, AskError> {
    let url = format!("http://127.0.0.1:{}/bridge", bridge.port);
    let request = ask_client()
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {}", bridge.token))
        .body(json!({"method": method, "params": params}).to_string());
    let res = tokio::time::timeout(Duration::from_millis(timeout_ms), request.send())
        .await
        .map_err(|_| AskError::Other("The module did not answer in time".into()))?
        .map_err(|e| AskError::Other(e.to_string()))?;
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if body.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        let message = body
            .get("error")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| format!("The module answered {status}"));
        return Err(AskError::Bridge(message));
    }
    Ok(body.get("result").cloned().unwrap_or(json!({})))
}

async fn state_of(bridge: &Bridge) -> Result<Value, AskError> {
    let out = ask(bridge, "state", json!({}), 4000).await?;
    let pid = out.get("pid").and_then(|v| v.as_u64());
    if pid != Some(bridge.pid as u64) {
        return Err(AskError::Bridge("That is another client".into()));
    }
    let self_ = out.get("self");
    let place_id = self_
        .and_then(|s| s.get("placeId"))
        .and_then(|v| v.as_f64())
        .map(|n| n as u64)
        .unwrap_or(0);
    let job_id = self_
        .and_then(|s| s.get("jobId"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Ok(json!({ "pid": bridge.pid, "placeId": place_id, "jobId": job_id }))
}

fn bridge_file_name(name: &str) -> bool {
    if let Some(rest) = name.strip_prefix("bridge-").and_then(|n| n.strip_suffix(".json")) {
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
    } else {
        false
    }
}

struct Reg {
    at: u64,
    key: String,
    bridge: Bridge,
}

/// Registrations whose process id is in use, newest first.
fn registered(after: u64) -> Vec<Reg> {
    let mut names: Vec<String> = Vec::new();
    if let Ok(dir) = std::fs::read_dir(paths::localdata()) {
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if bridge_file_name(&name) {
                names.push(name);
            }
        }
    }
    let mut out: Vec<Reg> = Vec::new();
    for name in names {
        let path = paths::localdata().join(&name);
        let at = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let key = format!("{name}:{at}");
        if at < after || STALE.lock().unwrap().contains(&key) {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue };
        let Some(port) = v.get("port").and_then(|p| p.as_u64()).filter(|p| (1..=65535).contains(p)) else {
            continue;
        };
        let Some(token) = v.get("token").and_then(|t| t.as_str()).filter(|t| !t.is_empty()) else {
            continue;
        };
        let Some(pid) = v.get("pid").and_then(|p| p.as_u64()).filter(|p| *p <= u32::MAX as u64) else {
            continue;
        };
        let pid = pid as u32;
        if !alive(pid) {
            STALE.lock().unwrap().insert(key);
            continue;
        }
        out.push(Reg {
            at,
            key,
            bridge: Bridge {
                pid,
                port: port as u16,
                token: token.to_string(),
            },
        });
    }
    out.sort_by(|a, b| b.at.cmp(&a.at));
    out
}

fn pick_bridge(pid: Option<u32>) -> Option<Bridge> {
    if let Some(pid) = pid {
        return KNOWN.lock().unwrap().get(&pid).cloned().filter(|_| alive(pid));
    }
    let known = KNOWN
        .lock()
        .unwrap()
        .iter()
        .filter(|(pid, _)| alive(**pid))
        .max_by_key(|(pid, _)| **pid)
        .map(|(_, b)| b.clone());
    if known.is_some() {
        return known;
    }
    let mut guard = KNOWN.lock().unwrap();
    for reg in registered(0) {
        if !alive(reg.bridge.pid) {
            continue;
        }
        guard.insert(reg.bridge.pid, reg.bridge.clone());
        return Some(reg.bridge);
    }
    None
}

/// Whether a live client is registered for the module bridge.
pub fn bridge_attached(pid: Option<u32>) -> bool {
    pick_bridge(pid).is_some()
}

/// Calls a module bridge method on the attached client. `pid` pins the call to one client.
pub async fn bridge_call(pid: Option<u32>, method: &str, params: Value, timeout_ms: u64) -> Result<Value, String> {
    let bridge = pick_bridge(pid).ok_or_else(|| "No Roblox client is attached".to_string())?;
    ask(&bridge, method, params, timeout_ms)
        .await
        .map_err(|e| match e {
            AskError::Bridge(m) | AskError::Other(m) => m,
        })
}

/// The newest client that really answers. `after` skips the ones that were there before a launch.
pub async fn find_client(p: &Value) -> Result<Value, String> {
    let after = p.get("after").and_then(|v| v.as_u64()).unwrap_or(0);
    let skip: Vec<u32> = p
        .get("skip")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_u64().map(|n| n as u32)).collect())
        .unwrap_or_default();
    let candidates: Vec<Reg> = registered(after)
        .into_iter()
        .filter(|r| !skip.contains(&r.bridge.pid))
        .collect();
    for reg in candidates {
        match state_of(&reg.bridge).await {
            Ok(state) => {
                KNOWN.lock().unwrap().insert(reg.bridge.pid, reg.bridge.clone());
                return Ok(state);
            }
            Err(e) => {
                let refused = e.is_refused();
                if refused && paths::now_ms().saturating_sub(reg.at) > 60_000 {
                    STALE.lock().unwrap().insert(reg.key);
                }
            }
        }
    }
    Ok(Value::Null)
}

fn roblox_paths(pids: &[u32]) -> HashMap<u32, String> {
    if pids.is_empty() {
        return HashMap::new();
    }
    let shell = std::path::Path::new(&std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()))
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    let ids = pids
        .iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let script = format!(
        "Get-Process -Id {ids} -ErrorAction SilentlyContinue | ForEach-Object {{ \"$($_.Id)|$($_.Path)\" }}"
    );
    let mut cmd = Command::new(shell);
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = cmd.output();
    let stdout = output
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let mut map = HashMap::new();
    for line in stdout.lines() {
        let line = line.trim();
        if let Some((id, path)) = line.split_once('|') {
            if let Ok(pid) = id.parse::<u32>() {
                let base = std::path::Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if base == "robloxplayerbeta.exe" {
                    map.insert(pid, path.to_string());
                }
            }
        }
    }
    map
}

async fn stop(pid: u32) -> Result<(), String> {
    kill(pid);
    for _ in 0..50 {
        if !alive(pid) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if alive(pid) {
        return Err("The other Roblox could not be closed. Close it from the tray and try again.".into());
    }
    Ok(())
}

/**
 * Every client's module uses the same port, so only the first one can be reached. Roblox also stays in the
 * tray after its window is closed. Orion's own leftovers are closed here, any other one only after asking.
 */
async fn clear_the_way(replace: Option<u32>, allowed: &[u32]) -> Result<Option<Value>, String> {
    let open: Vec<Bridge> = registered(0).into_iter().map(|r| r.bridge).collect();
    let pids: Vec<u32> = open.iter().map(|b| b.pid).collect();
    let paths_map = roblox_paths(&pids);
    let clients_prefix = format!(
        "{}{}",
        paths::clients().to_string_lossy().to_lowercase(),
        std::path::MAIN_SEPARATOR
    );
    let installed_prefix = updates::active_client()
        .map(|(_, dir)| {
            format!(
                "{}{}",
                dir.to_string_lossy().to_lowercase(),
                std::path::MAIN_SEPARATOR
            )
        })
        .unwrap_or_default();
    for bridge in open {
        let Some(path) = paths_map.get(&bridge.pid) else { continue };
        let pid = bridge.pid;
        let lower = path.to_lowercase();
        let ours = STARTED.lock().unwrap().contains_key(&pid)
            || lower.starts_with(&clients_prefix)
            || (!installed_prefix.is_empty() && lower.starts_with(&installed_prefix));
        let in_game = state_of(&bridge).await.ok().map_or(false, |s| {
            s.get("placeId").and_then(|v| v.as_u64()).unwrap_or(0) != 0
        });
        if !allowed.contains(&pid) && !(ours && (Some(pid) == replace || !in_game)) {
            return Ok(Some(json!({ "pid": pid, "inGame": in_game })));
        }
        stop(pid).await?;
    }
    Ok(None)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LaunchArgs {
    #[serde(default)]
    place_id: Option<i64>,
    #[serde(default)]
    job_id: Option<String>,
    #[serde(default)]
    replace: Option<u32>,
    #[serde(default)]
    close: Option<Vec<u32>>,
    #[serde(default)]
    method: Option<String>,
}

fn is_uuid(s: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-fA-F-]{36}$").unwrap());
    RE.is_match(s)
}

/// Starts Orion's own Roblox copy. Roblox signs in with the session it already has.
pub async fn launch(p: &Value) -> Result<Value, String> {
    let args: LaunchArgs = serde_json::from_value(p.clone()).map_err(|e| e.to_string())?;
    let (client_hash, dir) = updates::active_client()
        .ok_or_else(|| "Roblox is not installed in Orion yet. Install it from Overview on Home.".to_string())?;

    let mut link_args: Vec<String> = Vec::new();
    if let Some(place_id) = args.place_id {
        if place_id <= 0 || place_id > 9_007_199_254_740_991 {
            return Err("That is not a place ID".into());
        }
        let mut link = format!("roblox://experiences/start?placeId={place_id}");
        if let Some(job) = &args.job_id {
            if is_uuid(job) {
                link.push_str(&format!("&gameInstanceId={job}"));
            }
        }
        link_args.push(link);
    }

    if let Some(blocked) = clear_the_way(args.replace, &args.close.unwrap_or_default()).await? {
        return Ok(json!({ "blocked": blocked }));
    }

    let method = args.method.as_deref().unwrap_or("emulator");
    let injection = match method {
        "emulator" => false,
        "injection" => true,
        _ => return Err("Unknown launch method".into()),
    };
    let at = paths::now_ms();
    updates::activate_client(&dir, &client_hash, method)?;
    if injection && !updates::stock_dll_active(&dir) {
        return Err(
            "The stock RobloxPlayerBeta.dll could not be prepared for injection. Reinstall files in Settings."
                .into(),
        );
    }
    if !injection && !updates::emulator_dll_active(&dir) {
        return Err(
            "The emulator RobloxPlayerBeta.dll could not be prepared. Reinstall files in Settings."
                .into(),
        );
    }
    let exe = dir.join("RobloxPlayerBeta.exe");
    let mut cmd = Command::new(&exe);
    cmd.args(&link_args)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008 | 0x0000_0200); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    }
    let child = cmd.spawn().map_err(|e| {
        format!(
            "Windows could not start Roblox ({}). Install it again from Overview on Home.",
            e.raw_os_error().map(|c| c.to_string()).unwrap_or_else(|| "unknown error".into())
        )
    })?;
    let pid = child.id();
    STARTED.lock().unwrap().insert(pid, child);
    Ok(json!({ "pid": pid, "at": at }))
}

pub fn close_client(pid: u32) {
    if let Some(child) = STARTED.lock().unwrap().get_mut(&pid) {
        let _ = child.kill();
    }
}

pub fn running(pid: u32) -> bool {
    alive(pid)
}

/// Where the client is and what its console printed since `since`. null once it is gone.
pub async fn poll(p: &Value) -> Result<Value, String> {
    let pid = p.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let since = p.get("since").and_then(|v| v.as_u64()).unwrap_or(0);
    let bridge = KNOWN.lock().unwrap().get(&pid).cloned();
    let Some(bridge) = bridge.filter(|_| alive(pid)) else {
        KNOWN.lock().unwrap().remove(&pid);
        return Ok(Value::Null);
    };
    let state = state_of(&bridge).await.map_err(|e| match e {
        AskError::Bridge(m) | AskError::Other(m) => m,
    })?;
    let place_id = state.get("placeId").and_then(|v| v.as_u64()).unwrap_or(0);
    if place_id == 0 {
        return Ok(json!({ "state": state, "ready": false, "entries": [], "latest": since }));
    }
    match ask(
        &bridge,
        "game.console",
        json!({ "since": since, "limit": 200 }),
        4000,
    )
    .await
    {
        Ok(out) => {
            let entries: Vec<Value> = out
                .get("entries")
                .and_then(|e| e.as_array())
                .map(|list| {
                    list.iter()
                        .map(|e| {
                            json!({
                                "type": e.get("type").map(|t| t.as_str().map(String::from).unwrap_or_default()).unwrap_or_default(),
                                "text": e.get("text").map(|t| t.as_str().map(String::from).unwrap_or_default()).unwrap_or_default(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let latest = out
                .get("latest_seq")
                .and_then(|v| v.as_u64())
                .filter(|v| *v > 0)
                .unwrap_or(since);
            Ok(json!({ "state": state, "ready": true, "entries": entries, "latest": latest }))
        }
        // "Game is not loaded yet"
        Err(AskError::Bridge(_)) => Ok(json!({ "state": state, "ready": false, "entries": [], "latest": since })),
        Err(AskError::Other(m)) => Err(m),
    }
}

pub async fn execute(p: &Value) -> Result<(), String> {
    let pid = p.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let source = p.get("source").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let bridge = KNOWN
        .lock()
        .unwrap()
        .get(&pid)
        .cloned()
        .filter(|_| alive(pid))
        .ok_or_else(|| "Roblox is not open anymore".to_string())?;
    ask(
        &bridge,
        "dispatch.exec",
        json!({ "code": source, "mode": "current" }),
        30_000,
    )
    .await
    .map_err(|e| match e {
        AskError::Bridge(m) => m,
        AskError::Other(_) => "Roblox did not answer".into(),
    })?;
    Ok(())
}
