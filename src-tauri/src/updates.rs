use crate::paths;
use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

const MODULE_REPO: &str = "Orion-Executor/Module";
const EMULATOR_REPO: &str = "Orion-Executor/Emulator";
const INJECTOR_REPO: &str = "Orion-Executor/Injector";
const INJECTOR_FILE: &str = "OrionInjector.exe";
const CDN: &str = "https://setup.rbxcdn.com";

const APP_SETTINGS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Settings>\n\t<ContentFolder>content</ContentFolder>\n\t<BaseUrl>http://www.roblox.com</BaseUrl>\n</Settings>\n";

/// %APPDATA%\Orion\bin — where the downloaded module files live.
fn folder() -> PathBuf {
    paths::bin_dir()
}
fn manifest() -> PathBuf {
    folder().join("installed.json")
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Installed {
    pub module: String,
    pub emulator: String,
    #[serde(default)]
    pub injector: String,
    pub client: String,
    /// The single Roblox folder Orion uses: the manual pick when there is one,
    /// otherwise Orion's own copy under LOCALAPPDATA.
    #[serde(default)]
    pub client_dir: String,
    pub files: HashMap<String, String>,
    #[serde(default)]
    pub injector_sha: String,
}

pub fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::new())
}

fn http() -> &'static reqwest::Client {
    http_client()
}

async fn check(res: reqwest::Response) -> Result<serde_json::Value, String> {
    if !res.status().is_success() {
        let host = res.url().host_str().unwrap_or("").to_string();
        return Err(format!("{host} answered {}", res.status().as_u16()));
    }
    res.json().await.map_err(|e| e.to_string())
}

pub async fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let res = http()
        .get(url)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    check(res).await
}

async fn get_json_ua(url: &str, ua: &str) -> Result<serde_json::Value, String> {
    let res = http()
        .get(url)
        .header("User-Agent", ua)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    check(res).await
}

/// What is on this PC, or None when a file is missing.
pub fn installed() -> Option<Installed> {
    let raw = std::fs::read_to_string(manifest()).ok()?;
    let mut state: Installed = serde_json::from_str(&raw).ok()?;
    if !state.files.keys().all(|name| folder().join(name).exists()) {
        return None;
    }
    if !state.injector.is_empty()
        && (state.injector_sha.is_empty() || !folder().join(INJECTOR_FILE).exists())
    {
        state.injector.clear();
        state.injector_sha.clear();
    }
    let dir = installed_dir(&state);
    let ready = !state.client.is_empty()
        && std::iter::once("RobloxPlayerBeta.exe".to_string())
            .chain(state.files.keys().cloned())
            .all(|name| dir.join(name).exists());
    if !ready {
        state.client.clear();
    }
    Some(state)
}

/// Where the installed client lives. Older manifests had no client_dir and
/// used Orion's own Versions folder.
pub fn installed_dir(state: &Installed) -> PathBuf {
    if state.client_dir.is_empty() {
        paths::clients().join(&state.client)
    } else {
        PathBuf::from(&state.client_dir)
    }
}

/// The installed client hash and folder, or None when nothing is installed.
pub fn active_client() -> Option<(String, PathBuf)> {
    let state = installed()?;
    if state.client.is_empty() {
        return None;
    }
    let dir = installed_dir(&state);
    Some((state.client, dir))
}

fn same_file(a: &Path, b: &Path) -> bool {
    let (Ok(mut left), Ok(mut right)) = (std::fs::File::open(a), std::fs::File::open(b)) else {
        return false;
    };
    if let (Ok(la), Ok(lb)) = (left.metadata(), right.metadata()) {
        if !la.is_file() || !lb.is_file() || la.len() != lb.len() {
            return false;
        }
    } else {
        return false;
    }
    let (mut ba, mut bb) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let (Ok(na), Ok(nb)) = (left.read(&mut ba), right.read(&mut bb)) else {
            return false;
        };
        if na != nb || ba[..na] != bb[..nb] {
            return false;
        }
        if na == 0 {
            return true;
        }
    }
}

/// Whether the active RobloxPlayerBeta.dll in a client folder is the emulator one.
pub fn emulator_dll_active(dir: &Path) -> bool {
    let active = dir.join("RobloxPlayerBeta.dll");
    let emulator = folder().join("RobloxPlayerBeta.dll");
    active.is_file() && emulator.is_file() && same_file(&active, &emulator)
}

/// Whether the active RobloxPlayerBeta.dll in a client folder is the stock one.
pub fn stock_dll_active(dir: &Path) -> bool {
    let active = dir.join("RobloxPlayerBeta.dll");
    let emulator = folder().join("RobloxPlayerBeta.dll");
    active.is_file() && emulator.is_file() && !same_file(&active, &emulator)
}

/// Release notes as short lines, without the commit hashes.
fn changes(body: &str) -> Vec<String> {
    static TRAILING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\(`[0-9a-f]+`\)\s*$").unwrap());
    static LEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^v?[\d.]+(:\s*|\s*$)").unwrap());
    fn bullet(line: &str) -> bool {
        let t = line.trim_start();
        let mut c = t.chars();
        match c.next() {
            Some('-') | Some('*') => {}
            _ => return false,
        }
        let rest = &t[1..];
        let after = rest.trim_start();
        after.len() < rest.len() && !after.is_empty()
    }
    let listed: Vec<&str> = body.lines().filter(|l| bullet(l)).collect();
    let lines: Vec<&str> = if !listed.is_empty() {
        listed
    } else {
        body.lines()
            .filter(|l| {
                let t = l.trim();
                !t.is_empty() && !t.starts_with('#')
            })
            .take(1)
            .collect()
    };
    lines
        .iter()
        .map(|l| {
            let t = l.trim_start();
            let t = t.strip_prefix('-').or_else(|| t.strip_prefix('*')).unwrap_or(t).trim();
            let t = TRAILING.replace(t, "");
            let t = LEADING.replace(&t, "");
            let t = t.replace(['*', '`'], "");
            t.trim().to_string()
        })
        .filter(|l| !l.is_empty())
        .collect()
}

fn pick(release: &serde_json::Value, name: &str) -> Option<serde_json::Value> {
    static SHA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^sha256:([0-9a-f]{64})$").unwrap());
    let assets = release.get("assets")?.as_array()?;
    let asset = assets
        .iter()
        .find(|a| a.get("name").and_then(|v| v.as_str()) == Some(name))?;
    let digest = asset.get("digest").and_then(|v| v.as_str()).unwrap_or("");
    let sha = SHA.captures(digest)?.get(1)?.as_str().to_string();
    Some(serde_json::json!({
        "name": name,
        "size": asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
        "sha256": sha,
        "url": asset.get("browser_download_url").and_then(|v| v.as_str()).unwrap_or(""),
    }))
}

#[derive(Clone)]
struct Package {
    name: String,
    md5: String,
    size: u64,
}

/// Roblox's own list: a header line, then name, MD5, packed size and unpacked size for each file.
async fn packages(hash: &str) -> Result<Vec<Package>, String> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\w-]+\.zip$").unwrap());
    static MD5: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{32}$").unwrap());
    let res = http()
        .get(format!("{CDN}/{hash}-rbxPkgManifest.txt"))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("Roblox answered {}", res.status().as_u16()));
    }
    let text = res.text().await.map_err(|e| e.to_string())?;
    let lines: Vec<&str> = text.lines().skip(1).collect();
    let mut list = Vec::new();
    let mut i = 0;
    while i + 3 < lines.len() {
        let name = lines[i].to_string();
        let md5 = lines[i + 1].to_lowercase();
        let size: u64 = lines[i + 2].parse().unwrap_or(0);
        if NAME.is_match(&name) && MD5.is_match(&md5) && size > 0 {
            list.push(Package { name, md5, size });
        }
        i += 4;
    }
    Ok(list)
}

static CLIENT_PACKAGES: Mutex<Vec<Package>> = Mutex::new(Vec::new());

fn parse_iso_ms(s: &str) -> i64 {
    if s.len() < 20 {
        return 0;
    }
    let num = |a: usize, b: usize| s.get(a..b).and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
    let (y, mo, d, h, mi, se) = (num(0, 4), num(5, 7), num(8, 10), num(11, 13), num(14, 16), num(17, 19));
    let y = if mo <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    (days * 86400 + h * 3600 + mi * 60 + se) * 1000
}

/// GitHub allows 60 anonymous requests an hour for a whole network, so each answer is kept on disk:
/// for ten minutes instead of asking again, and after that for when GitHub does not answer.
async fn releases(repo: &str) -> Vec<serde_json::Value> {
    let slug = repo.split('/').nth(1).unwrap_or("").to_lowercase();
    let path = paths::appdata().join(format!("releases-{slug}.json"));
    let mut kept: Option<(u64, Vec<serde_json::Value>)> = None;
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            let at = v.get("at").and_then(|x| x.as_u64()).unwrap_or(0);
            let list = v
                .get("list")
                .and_then(|x| x.as_array())
                .cloned()
                .unwrap_or_default();
            kept = Some((at, list));
        }
    }
    if let Some((at, list)) = &kept {
        if paths::now_ms().saturating_sub(*at) < 600_000 {
            return list.clone();
        }
    }
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=10");
    let fetched = async {
        let res = http()
            .get(&url)
            .header("User-Agent", "Orion")
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let body = check(res).await?;
        let list: Vec<serde_json::Value> = body
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|r| {
                let assets: Vec<serde_json::Value> = r
                    .get("assets")
                    .and_then(|a| a.as_array())
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|a| {
                        serde_json::json!({
                            "name": a.get("name").cloned().unwrap_or(serde_json::Value::Null),
                            "size": a.get("size").cloned().unwrap_or(serde_json::Value::Null),
                            "digest": a.get("digest").cloned().unwrap_or(serde_json::Value::Null),
                            "browser_download_url": a.get("browser_download_url").cloned().unwrap_or(serde_json::Value::Null),
                        })
                    })
                    .collect();
                serde_json::json!({
                    "tag_name": r.get("tag_name").cloned().unwrap_or(serde_json::Value::Null),
                    "name": r.get("name").cloned().unwrap_or(serde_json::Value::Null),
                    "body": r.get("body").cloned().unwrap_or(serde_json::Value::Null),
                    "published_at": r.get("published_at").cloned().unwrap_or(serde_json::Value::Null),
                    "html_url": r.get("html_url").cloned().unwrap_or(serde_json::Value::Null),
                    "assets": assets,
                })
            })
            .collect();
        Ok::<Vec<serde_json::Value>, String>(list)
    }
    .await;
    match fetched {
        Ok(list) => {
            let _ = std::fs::create_dir_all(paths::appdata());
            let _ = std::fs::write(
                &path,
                serde_json::json!({"at": paths::now_ms(), "list": list}).to_string(),
            );
            list
        }
        Err(_) => kept.map(|(_, list)| list).unwrap_or_default(),
    }
}

fn tag_of(release: &serde_json::Value) -> &str {
    release.get("tag_name").and_then(|v| v.as_str()).unwrap_or("")
}

async fn load() -> serde_json::Value {
    let (weao, modules, emulators, injectors) = tokio::join!(
        get_json_ua("https://weao.xyz/api/versions/current", "WEAO-3PService"),
        releases(MODULE_REPO),
        releases(EMULATOR_REPO),
        releases(INJECTOR_REPO),
    );
    let weao = weao.ok();

    let roblox = weao.as_ref().and_then(|w| {
        let wr = w.get("WindowsResponse")?;
        if wr.is_null() {
            return None;
        }
        Some(serde_json::json!({
            "version": wr.get("version").cloned().unwrap_or(serde_json::Value::Null),
            "hash": w.get("Windows").cloned().unwrap_or(serde_json::Value::Null),
            "at": wr.get("timestamp").and_then(|t| t.as_f64()).map(|t| (t * 1000.0) as i64).unwrap_or(0),
        }))
    });

    let module = modules.iter().find(|r| pick(r, "Module.dll").is_some());
    let injector = injectors.iter().find(|r| pick(r, "Orion.exe").is_some());
    let usable: Vec<&serde_json::Value> = emulators
        .iter()
        .filter(|r| pick(r, "RobloxPlayerBeta.dll").is_some())
        .collect();
    let roblox_version = roblox
        .as_ref()
        .and_then(|r| r.get("version"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let emulator = usable
        .iter()
        .find(|r| !roblox_version.is_empty() && tag_of(r).contains(roblox_version))
        .or_else(|| usable.first())
        .copied();
    let built = emulator
        .and_then(|e| {
            static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(\.\d+){3}").unwrap());
            VERSION.find(tag_of(e)).map(|m| m.as_str().to_string())
        })
        .unwrap_or_default();
    let hash: Option<String> = emulator
        .and_then(|e| {
            static HASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"version-[0-9a-f]{16}").unwrap());
            let text = format!(
                "{} {}",
                e.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                e.get("body").and_then(|v| v.as_str()).unwrap_or("")
            );
            HASH.find(&text).map(|m| m.as_str().to_string())
        })
        .or_else(|| {
            if !built.is_empty() && roblox_version == built {
                roblox
                    .as_ref()
                    .and_then(|r| r.get("hash"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            } else {
                None
            }
        });

    let pkgs = match &hash {
        Some(h) => packages(h).await.unwrap_or_default(),
        None => Vec::new(),
    };
    *CLIENT_PACKAGES.lock().unwrap() = pkgs.clone();

    let client_file = if !pkgs.is_empty() {
        Some(serde_json::json!({
            "name": "Roblox",
            "size": pkgs.iter().map(|p| p.size).sum::<u64>(),
            "sha256": "",
            "url": "",
        }))
    } else {
        None
    };
    let client_top = if !pkgs.is_empty() {
        hash.as_ref().map(|h| serde_json::json!({"hash": h, "version": built}))
    } else {
        None
    };

    let modules_out: Vec<serde_json::Value> = modules
        .iter()
        .take(6)
        .map(|r| {
            serde_json::json!({
                "version": tag_of(r).trim_start_matches('v'),
                "at": parse_iso_ms(r.get("published_at").and_then(|v| v.as_str()).unwrap_or("")),
                "url": r.get("html_url").cloned().unwrap_or(serde_json::Value::Null),
                "changes": changes(r.get("body").and_then(|v| v.as_str()).unwrap_or("")),
            })
        })
        .collect();

    let mut files: Vec<serde_json::Value> = Vec::new();
    if let Some(c) = &client_file {
        files.push(c.clone());
    }
    if let Some(m) = module.and_then(|r| pick(r, "Module.dll")) {
        files.push(m);
    }
    if let Some(e) = emulator {
        if let Some(f) = pick(e, "RobloxPlayerBeta.dll") {
            files.push(f);
        }
        if let Some(f) = pick(e, "emu.ini") {
            files.push(f);
        }
    }
    if let Some(i) = injector.and_then(|r| pick(r, "Orion.exe")) {
        let mut entry = i;
        if let Some(obj) = entry.as_object_mut() {
            obj.insert("name".into(), serde_json::json!(INJECTOR_FILE));
        }
        files.push(entry);
    }

    serde_json::json!({
        "roblox": roblox,
        "client": client_top,
        "modules": modules_out,
        "emulator": emulator.map(|e| serde_json::json!({
            "tag": tag_of(e),
            "roblox": built,
            "url": e.get("html_url").cloned().unwrap_or(serde_json::Value::Null),
        })),
        "injector": injector.map(|i| serde_json::json!({
            "tag": tag_of(i),
            "url": i.get("html_url").cloned().unwrap_or(serde_json::Value::Null),
        })),
        "module": module.map(|r| tag_of(r).trim_start_matches('v').to_string()),
        "files": files,
        "installed": serde_json::Value::Null,
    })
}

static CACHE: Mutex<Option<(u64, serde_json::Value)>> = Mutex::new(None);

pub async fn versions() -> serde_json::Value {
    let mut cached: Option<serde_json::Value> = None;
    {
        let guard = CACHE.lock().unwrap();
        if let Some((at, value)) = &*guard {
            if paths::now_ms().saturating_sub(*at) <= 600_000 {
                cached = Some(value.clone());
            }
        }
    }
    let mut value = match cached {
        Some(v) => v,
        None => {
            let v = load().await;
            let files_len = v.get("files").and_then(|f| f.as_array()).map_or(0, |a| a.len());
            let has_roblox = v.get("roblox").map_or(false, |r| !r.is_null());
            if files_len >= 5 && has_roblox {
                *CACHE.lock().unwrap() = Some((paths::now_ms(), v.clone()));
            }
            v
        }
    };
    let installs = crate::sources::scan();
    let version = value
        .get("client")
        .and_then(|c| c.get("version"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let source = installs
        .iter()
        .find(|i| {
            !version.is_empty()
                && i.version.eq_ignore_ascii_case(&version)
                && crate::sources::ready(std::path::Path::new(&i.path))
        })
        .cloned();
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "installed".into(),
            serde_json::to_value(installed()).unwrap_or(serde_json::Value::Null),
        );
        obj.insert(
            "installations".into(),
            serde_json::to_value(&installs).unwrap_or(serde_json::Value::Null),
        );
        obj.insert(
            "source".into(),
            serde_json::to_value(source).unwrap_or(serde_json::Value::Null),
        );
    }
    value
}

enum Check {
    Sha256(String),
    Md5(String),
}

fn side_path(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_owned();
    os.push(suffix);
    PathBuf::from(os)
}

/// One TCP connection per worker, reused across chunks. HTTP/2 multiplexes every
/// range over a single socket, which the CDN throttles — the classic slow tail.
fn range_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .http1_only()
            .pool_max_idle_per_host(RANGE_WORKERS)
            .connect_timeout(Duration::from_secs(15))
            .build()
            .expect("range client")
    })
}

const CHUNK_BYTES: u64 = 128 * 1024;
const RANGE_WORKERS: usize = 12;
const CHUNK_ATTEMPTS: u32 = 5;

async fn range_probe(url: &str) -> Option<(String, u64)> {
    let res = range_client()
        .get(url)
        .header("Range", "bytes=0-0")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .ok()?;
    if res.status().as_u16() != 206 {
        return None;
    }
    let total = res
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit('/').next())
        .and_then(|v| v.trim().parse::<u64>().ok())?;
    Some((res.url().to_string(), total))
}

#[allow(clippy::too_many_arguments)]
async fn fetch_chunk(
    url: &str,
    file: &mut tokio::fs::File,
    start: u64,
    end: u64,
    name: &str,
    received: &AtomicU64,
    on_bytes: &(dyn Fn(u64) + Send + Sync),
    cancelled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), String> {
    let mut got: u64 = 0;
    let result: Result<(), String> = async {
        let started = Instant::now();
        let request = range_client()
            .get(url)
            .header("Range", format!("bytes={start}-{end}"));
        let res = tokio::time::timeout(Duration::from_secs(12), request.send())
            .await
            .map_err(|_| format!("Connecting for {name} timed out"))?
            .map_err(|e| e.to_string())?;
        if res.status().as_u16() != 206 {
            return Err(format!("The server refused to send {name} in pieces"));
        }
        file.seek(std::io::SeekFrom::Start(start))
            .await
            .map_err(|e| e.to_string())?;
        let mut stream = res.bytes_stream();
        loop {
            let next = tokio::time::timeout(Duration::from_secs(10), stream.next())
                .await
                .map_err(|_| format!("Downloading {name} stalled"))?;
            let Some(chunk) = next else { break };
            if cancelled() {
                return Err("Aborted".into());
            }
            if started.elapsed() > Duration::from_secs(12) {
                return Err(format!("Downloading {name} was too slow"));
            }
            let chunk = chunk.map_err(|e| e.to_string())?;
            file.write_all(&chunk).await.map_err(|e| e.to_string())?;
            got += chunk.len() as u64;
            let done = received.fetch_add(chunk.len() as u64, Ordering::Relaxed)
                + chunk.len() as u64;
            on_bytes(done);
        }
        file.flush().await.map_err(|e| e.to_string())?;
        if got != end - start + 1 {
            return Err(format!("Downloading {name} stopped early"));
        }
        Ok(())
    }
    .await;
    if result.is_err() {
        received.fetch_sub(got, Ordering::Relaxed);
    }
    result
}

/// Fetches the file over several connections, like a download manager. Small chunks
/// keep every worker busy and shrink the slow tail at the end of a file.
async fn download_ranges(
    url: &str,
    path: &Path,
    check: &Check,
    total: u64,
    on_bytes: &(dyn Fn(u64) + Send + Sync),
    cancelled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let ranges: Vec<(u64, u64)> = (0..total.div_ceil(CHUNK_BYTES))
        .map(|i| {
            let start = i * CHUNK_BYTES;
            (start, (start + CHUNK_BYTES).min(total) - 1)
        })
        .collect();
    let part = side_path(path, ".part");
    let fresh = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&part)
        .await
        .map_err(|e| e.to_string())?;
    fresh.set_len(total).await.map_err(|e| e.to_string())?;
    drop(fresh);

    let next = std::sync::atomic::AtomicUsize::new(0);
    let received = AtomicU64::new(0);
    let outcome: Result<(), String> = async {
        let part_path = part.as_path();
        let tasks = (0..RANGE_WORKERS.min(ranges.len())).map(|_| {
            let next = &next;
            let received = &received;
            let ranges = &ranges;
            let name = name.as_str();
            async move {
                let mut file = tokio::fs::OpenOptions::new()
                    .write(true)
                    .open(part_path)
                    .await
                    .map_err(|e| e.to_string())?;
                loop {
                    if cancelled() {
                        return Err("Aborted".to_string());
                    }
                    let idx = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(start, end)) = ranges.get(idx) else {
                        return Ok(());
                    };
                    let mut attempt = 0u32;
                    loop {
                        if cancelled() {
                            return Err("Aborted".to_string());
                        }
                        match fetch_chunk(
                            url, &mut file, start, end, name, received, on_bytes, cancelled,
                        )
                        .await
                        {
                            Ok(()) => break,
                            Err(e) => {
                                attempt += 1;
                                if attempt >= CHUNK_ATTEMPTS || cancelled() {
                                    return Err(e);
                                }
                                tokio::time::sleep(Duration::from_millis(250 * attempt as u64))
                                    .await;
                            }
                        }
                    }
                }
            }
        });
        futures_util::future::try_join_all(tasks).await.map(|_| ())
    }
    .await;

    if let Err(e) = outcome {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e);
    }

    let mut sha = Sha256::new();
    let mut md5 = md5::Md5::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut file = tokio::fs::File::open(&part)
        .await
        .map_err(|e| e.to_string())?;
    loop {
        let n = file.read(&mut buf).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        match check {
            Check::Sha256(_) => sha.update(&buf[..n]),
            Check::Md5(_) => md5.update(&buf[..n]),
        }
    }
    drop(file);
    let digest = match check {
        Check::Sha256(_) => hex::encode(sha.finalize()),
        Check::Md5(_) => hex::encode(md5.finalize()),
    };
    let expected = match check {
        Check::Sha256(v) | Check::Md5(v) => v,
    };
    if &digest != expected {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(format!(
            "{name} does not match its checksum, so it was not installed"
        ));
    }
    tokio::fs::rename(&part, path).await.map_err(|_| {
        format!("{name} is in use. Close Roblox and try again.")
    })?;
    on_bytes(total);
    Ok(())
}

async fn download(
    url: &str,
    path: &Path,
    check: Check,
    on_bytes: &(dyn Fn(u64) + Send + Sync),
    cancelled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if let Some((final_url, total)) = range_probe(url).await {
        if total >= 1_500_000 {
            return download_ranges(&final_url, path, &check, total, on_bytes, cancelled).await;
        }
    }
    let res = http().get(url).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() || res.status().is_client_error() {
        let host = res.url().host_str().unwrap_or("").to_string();
        return Err(format!("{host} answered {} for {name}", res.status().as_u16()));
    }
    let mut part_os = path.as_os_str().to_owned();
    part_os.push(".part");
    let part = PathBuf::from(part_os);
    let mut stream = res.bytes_stream();
    let mut file = tokio::fs::File::create(&part).await.map_err(|e| e.to_string())?;
    let mut sha = Sha256::new();
    let mut md5 = md5::Md5::new();
    let mut bytes: u64 = 0;
    let result: Result<(), String> = async {
        while let Some(chunk) = stream.next().await {
            if cancelled() {
                return Err("Aborted".into());
            }
            let chunk = chunk.map_err(|e| e.to_string())?;
            match &check {
                Check::Sha256(_) => sha.update(&chunk),
                Check::Md5(_) => md5.update(&chunk),
            }
            file.write_all(&chunk).await.map_err(|e| e.to_string())?;
            bytes += chunk.len() as u64;
            on_bytes(bytes);
        }
        file.flush().await.map_err(|e| e.to_string())?;
        Ok(())
    }
    .await;
    drop(file);
    if let Err(e) = result {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e);
    }
    let digest = match &check {
        Check::Sha256(_) => hex::encode(sha.finalize()),
        Check::Md5(_) => hex::encode(md5.finalize()),
    };
    let expected = match &check {
        Check::Sha256(v) | Check::Md5(v) => v,
    };
    if &digest != expected {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(format!("{name} does not match its checksum, so it was not installed"));
    }
    tokio::fs::rename(&part, path).await.map_err(|_| {
        format!("{name} is in use. Close Roblox and try again.")
    })?;
    Ok(())
}

const DLL_BACKUP: &str = "RobloxPlayerBeta.dll.bak";
const DLL_EMU: &str = "RobloxPlayerBeta.dll.emu";
const LEGACY_BACKUP_DIR: &str = "OrionBackup";

fn link_file_or_copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.exists() {
        std::fs::remove_file(to)?;
    }
    if std::fs::hard_link(from, to).is_err() {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

fn link_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let label = name.to_string_lossy();
        if label == LEGACY_BACKUP_DIR || label == DLL_BACKUP || label == DLL_EMU {
            continue;
        }
        let target = to.join(&name);
        if entry.file_type()?.is_dir() {
            link_tree(&entry.path(), &target)?;
        } else {
            link_file_or_copy(&entry.path(), &target)?;
        }
    }
    Ok(())
}

fn dll_in_use(name: &str) -> String {
    format!("{name} is in use. Close Roblox and try again.")
}

fn file_label(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("RobloxPlayerBeta.dll")
}

fn remove_dll(path: &Path) -> Result<(), String> {
    if path.exists() {
        std::fs::remove_file(path).map_err(|_| dll_in_use(file_label(path)))?;
    }
    Ok(())
}

fn rename_dll(from: &Path, to: &Path) -> Result<(), String> {
    if !from.is_file() {
        return Err(format!("{} is missing. Reinstall files in Settings.", file_label(from)));
    }
    if to.exists() {
        remove_dll(to)?;
    }
    std::fs::rename(from, to).map_err(|_| dll_in_use(file_label(from)))
}

fn copy_dll(from: &Path, to: &Path) -> Result<(), String> {
    if !from.is_file() {
        return Err(format!("{} is missing. Reinstall files in Settings.", file_label(from)));
    }
    remove_dll(to)?;
    std::fs::copy(from, to).map_err(|_| dll_in_use(file_label(to)))?;
    Ok(())
}

fn emulate_matches(path: &Path, emulator: &Path) -> bool {
    path.is_file() && emulator.is_file() && same_file(path, emulator)
}

fn legacy_stock_dll(hash: &str, emulator: &Path) -> Option<PathBuf> {
    let path = paths::stock_client(hash).join("RobloxPlayerBeta.dll");
    (path.is_file() && !emulate_matches(&path, emulator)).then_some(path)
}

/// Puts the installed folder into the emulator state: active emulator DLL and
/// the stock DLL saved as RobloxPlayerBeta.dll.bak.
fn prepare_install_dll(dir: &Path, emulator_src: &Path, hash: &str) -> Result<(), String> {
    let active = dir.join("RobloxPlayerBeta.dll");
    let backup = dir.join(DLL_BACKUP);
    let saved = dir.join(DLL_EMU);
    let legacy_backup = dir.join(LEGACY_BACKUP_DIR).join("RobloxPlayerBeta.dll");
    if backup.is_file() && same_file(&backup, emulator_src) {
        remove_dll(&backup)?;
    }
    if !backup.is_file() {
        if legacy_backup.is_file() && !same_file(&legacy_backup, emulator_src) {
            std::fs::copy(&legacy_backup, &backup).map_err(|_| dll_in_use(DLL_BACKUP))?;
        } else if active.is_file() && !same_file(&active, emulator_src) {
            rename_dll(&active, &backup)?;
        } else if let Some(legacy) = legacy_stock_dll(hash, emulator_src) {
            std::fs::copy(&legacy, &backup).map_err(|_| dll_in_use(DLL_BACKUP))?;
        } else {
            return Err(
                "The original RobloxPlayerBeta.dll is missing. Pick the Roblox folder again or restore Roblox."
                    .into(),
            );
        }
    }
    if saved.exists() {
        remove_dll(&saved)?;
    }
    copy_dll(emulator_src, &active)?;
    Ok(())
}

/// Swaps the two DLL flavors inside the single client folder.
/// Emulator state: active = emulator, .bak = stock.
/// Injection state: active = stock, .emu = emulator.
pub fn activate_client(dir: &Path, hash: &str, method: &str) -> Result<(), String> {
    let active = dir.join("RobloxPlayerBeta.dll");
    let backup = dir.join(DLL_BACKUP);
    let saved = dir.join(DLL_EMU);
    let emulator = folder().join("RobloxPlayerBeta.dll");
    let missing = || "RobloxPlayerBeta.dll is missing. Reinstall files in Settings.".to_string();
    match method {
        "emulator" => {
            if saved.is_file() {
                if !active.is_file() {
                    return Err(missing());
                }
                if emulate_matches(&active, &emulator) {
                    // Active is already the emulator; keep the stock copy as .bak.
                    if !backup.is_file() {
                        if let Some(legacy) = legacy_stock_dll(hash, &emulator) {
                            copy_dll(&legacy, &backup)?;
                        }
                    }
                    remove_dll(&saved)?;
                    return Ok(());
                }
                rename_dll(&active, &backup)?;
                if let Err(e) = rename_dll(&saved, &active) {
                    let _ = std::fs::rename(&backup, &active);
                    return Err(e);
                }
                return Ok(());
            }
            if backup.is_file() {
                if emulate_matches(&backup, &emulator) {
                    // .bak is the emulator DLL, so it is not a valid stock copy.
                    if active.is_file() && !emulate_matches(&active, &emulator) {
                        rename_dll(&active, &backup)?;
                        copy_dll(&emulator, &active)?;
                        return Ok(());
                    }
                    let Some(legacy) = legacy_stock_dll(hash, &emulator) else {
                        return Err(
                            "The stock RobloxPlayerBeta.dll is missing. Reinstall files in Settings."
                                .into(),
                        );
                    };
                    copy_dll(&legacy, &backup)?;
                    copy_dll(&emulator, &active)?;
                    return Ok(());
                }
                if !active.is_file() || !emulate_matches(&active, &emulator) {
                    copy_dll(&emulator, &active)?;
                }
                return Ok(());
            }
            if !active.is_file() {
                return Err(missing());
            }
            if emulate_matches(&active, &emulator) {
                if let Some(legacy) = legacy_stock_dll(hash, &emulator) {
                    copy_dll(&legacy, &backup)?;
                }
                return Ok(());
            }
            rename_dll(&active, &backup)?;
            if let Err(e) = copy_dll(&emulator, &active) {
                let _ = std::fs::rename(&backup, &active);
                return Err(e);
            }
            Ok(())
        }
        "injection" => {
            if saved.is_file() {
                if !active.is_file() {
                    return Err(missing());
                }
                if !emulate_matches(&active, &emulator) {
                    return Ok(());
                }
                // Active is still the emulator: recover the stock copy.
                if backup.is_file() && !emulate_matches(&backup, &emulator) {
                    remove_dll(&saved)?;
                    rename_dll(&active, &saved)?;
                    if let Err(e) = rename_dll(&backup, &active) {
                        let _ = std::fs::rename(&saved, &active);
                        return Err(e);
                    }
                    return Ok(());
                }
                let Some(legacy) = legacy_stock_dll(hash, &emulator) else {
                    return Err(
                        "The stock RobloxPlayerBeta.dll is missing. Reinstall files in Settings."
                            .into(),
                    );
                };
                remove_dll(&saved)?;
                rename_dll(&active, &saved)?;
                if let Err(e) = copy_dll(&legacy, &active) {
                    let _ = std::fs::rename(&saved, &active);
                    return Err(e);
                }
                return Ok(());
            }
            if backup.is_file() {
                if emulate_matches(&backup, &emulator) {
                    if active.is_file() && !emulate_matches(&active, &emulator) {
                        remove_dll(&backup)?;
                        copy_dll(&emulator, &saved)?;
                        return Ok(());
                    }
                    let Some(legacy) = legacy_stock_dll(hash, &emulator) else {
                        return Err(
                            "The stock RobloxPlayerBeta.dll is missing. Reinstall files in Settings."
                                .into(),
                        );
                    };
                    copy_dll(&emulator, &saved)?;
                    if active.is_file() {
                        remove_dll(&active)?;
                    }
                    copy_dll(&legacy, &active)?;
                    remove_dll(&backup)?;
                    return Ok(());
                }
                if !active.is_file() {
                    rename_dll(&backup, &active)?;
                    copy_dll(&emulator, &saved)?;
                    return Ok(());
                }
                if emulate_matches(&active, &emulator) {
                    rename_dll(&active, &saved)?;
                    if let Err(e) = rename_dll(&backup, &active) {
                        let _ = std::fs::rename(&saved, &active);
                        return Err(e);
                    }
                    return Ok(());
                }
                // Active is already stock; the backup is a duplicate.
                copy_dll(&emulator, &saved)?;
                remove_dll(&backup)?;
                return Ok(());
            }
            if !active.is_file() {
                return Err(missing());
            }
            if emulate_matches(&active, &emulator) {
                let Some(legacy) = legacy_stock_dll(hash, &emulator) else {
                    return Err(
                        "The stock RobloxPlayerBeta.dll is missing. Reinstall files in Settings."
                            .into(),
                    );
                };
                rename_dll(&active, &saved)?;
                if let Err(e) = copy_dll(&legacy, &active) {
                    let _ = std::fs::rename(&saved, &active);
                    return Err(e);
                }
                return Ok(());
            }
            copy_dll(&emulator, &saved)?;
            Ok(())
        }
        _ => Err("Unknown launch method".into()),
    }
}

/// Applies the selected exploit method to the installed client folder immediately.
pub fn set_method(method: &str) -> Result<(), String> {
    if method != "emulator" && method != "injection" {
        return Err("Unknown launch method".into());
    }
    let Some((hash, dir)) = active_client() else {
        return Ok(());
    };
    activate_client(&dir, &hash, method)
}

#[cfg(windows)]
fn free_space(path: &Path) -> u64 {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok != 0 { free } else { 0 }
}
#[cfg(not(windows))]
fn free_space(_path: &Path) -> u64 {
    u64::MAX
}

fn extract_zip(zip: &Path, into: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    archive.extract(into).map_err(|e| e.to_string())
}

async fn remove_path(path: &Path) {
    for _ in 0..8 {
        match tokio::fs::remove_dir_all(path).await {
            Ok(_) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => tokio::time::sleep(Duration::from_millis(150)).await,
        }
    }
}

type OnBytes = Arc<dyn Fn(u64) + Send + Sync>;
type CancelFn = Arc<dyn Fn() -> bool + Send + Sync>;

/// Downloads and unpacks one Roblox build beside its final place, then moves it in.
async fn install_client(
    hash: &str,
    version: &str,
    target: PathBuf,
    on_bytes: OnBytes,
    cancelled: CancelFn,
) -> Result<(), String> {
    // A build already installed by Roblox or a launcher can be linked directly.
    if let Some(src) = crate::sources::best_for(version) {
        let total: u64 = CLIENT_PACKAGES.lock().unwrap().iter().map(|p| p.size).sum();
        if total > 0 {
            on_bytes(total);
        }
        if src == target {
            if !target.join("AppSettings.xml").exists() {
                let _ = std::fs::write(target.join("AppSettings.xml"), APP_SETTINGS);
            }
            return Ok(());
        }
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            link_tree(&src, &target)?;
            let _ = std::fs::write(target.join("AppSettings.xml"), APP_SETTINGS);
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        return Ok(());
    }

    let work = paths::clients().join(format!(".download-{hash}"));
    let stage = work.join("client");
    remove_path(&work).await;
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    if free_space(&work) < 1_500_000_000 {
        return Err("Roblox needs 1.5 GB of free space".into());
    }

    // One failure stops the other downloads too.
    let inner = Arc::new(AtomicBool::new(false));
    let mut pkgs = CLIENT_PACKAGES.lock().unwrap().clone();
    pkgs.sort_by(|a, b| b.size.cmp(&a.size));
    let queue = Arc::new(Mutex::new(VecDeque::from(pkgs)));
    let got: Arc<Mutex<HashMap<String, u64>>> = Arc::new(Mutex::new(HashMap::new()));
    let first_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    let outcome: Result<(), String> = async {
        let workers: Vec<_> = (0..4)
            .map(|_| {
                let queue = queue.clone();
                let got = got.clone();
                let first_err = first_err.clone();
                let inner = inner.clone();
                let outer = cancelled.clone();
                let on_bytes = on_bytes.clone();
                let work = work.clone();
                let stage = stage.clone();
                let hash = hash.to_string();
                async move {
                    loop {
                        if outer() || inner.load(Ordering::SeqCst) {
                            break;
                        }
                        let next = queue.lock().unwrap().pop_front();
                        let Some(p) = next else { break };
                        let zip = work.join(&p.name);
                        let stop = {
                            let inner = inner.clone();
                            let outer = outer.clone();
                            move || outer() || inner.load(Ordering::SeqCst)
                        };
                        let result = download(
                            &format!("{CDN}/{hash}-{}", p.name),
                            &zip,
                            Check::Md5(p.md5.clone()),
                            &|n| {
                                let total = {
                                    let mut g = got.lock().unwrap();
                                    g.insert(p.name.clone(), n);
                                    g.values().sum::<u64>()
                                };
                                on_bytes(total);
                            },
                            &stop,
                        )
                        .await;
                        if let Err(e) = result {
                            if e != "Aborted" {
                                let mut slot = first_err.lock().unwrap();
                                if slot.is_none() {
                                    *slot = Some(e);
                                }
                            }
                            inner.store(true, Ordering::SeqCst);
                            break;
                        }
                        let into = stage.join(crate::updates::place_of(&p.name));
                        let zipz = zip.clone();
                        let unzip = match tokio::task::spawn_blocking(move || -> Result<(), String> {
                            std::fs::create_dir_all(&into).map_err(|e| e.to_string())?;
                            extract_zip(&zipz, &into)
                        })
                        .await
                        {
                            Ok(r) => r,
                            Err(e) => Err(e.to_string()),
                        };
                        if let Err(e) = unzip {
                            let mut slot = first_err.lock().unwrap();
                            if slot.is_none() {
                                *slot = Some(e);
                            }
                            inner.store(true, Ordering::SeqCst);
                            break;
                        }
                        let _ = tokio::fs::remove_file(&zip).await;
                    }
                }
            })
            .collect();
        futures_util::future::join_all(workers).await;

        if let Some(e) = first_err.lock().unwrap().take() {
            return Err(e);
        }
        if cancelled() || inner.load(Ordering::SeqCst) {
            return Err("Aborted".into());
        }
        tokio::fs::write(stage.join("AppSettings.xml"), APP_SETTINGS)
            .await
            .map_err(|e| e.to_string())?;
        if !stage.join("RobloxPlayerBeta.exe").exists() {
            return Err("The Roblox download is incomplete".into());
        }
        let (from, into) = (stage.clone(), target.clone());
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            link_tree(&from, &into)?;
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        Ok(())
    }
    .await;

    inner.store(true, Ordering::SeqCst);
    remove_path(&work).await;
    outcome
}

fn remove_install_dir(path: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Orion files are in use. Close Roblox and try again.".into()),
    }
}

fn remove_for_reinstall(client_hash: &str) -> Result<(), String> {
    remove_install_dir(&paths::clients().join(client_hash))?;
    remove_install_dir(&paths::stock_client(client_hash))?;
    remove_install_dir(&folder())?;
    Ok(())
}

/// Removes downloaded files, Orion's copies of Roblox and the install manifest.
/// The manually picked Roblox folder and Orion's own settings are left alone.
pub fn delete_files() -> Result<(), String> {
    remove_install_dir(&folder())?;
    let versions = paths::clients();
    let entries = match std::fs::read_dir(&versions) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err("Orion files are in use. Close Roblox and try again.".into()),
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy() == "Orion" {
            continue;
        }
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            remove_install_dir(&entry.path())?;
        }
    }
    Ok(())
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    };
    key(a) == key(b)
}

/// Restores the original RobloxPlayerBeta.dll from .bak (or keeps the stock
/// DLL that injection left active), removes the emulator copy and strips the
/// Orion files from the Roblox folder.
pub fn restore_roblox() -> Result<usize, String> {
    let active = active_client();
    let mut dirs = crate::sources::manual_dirs();
    if let Some((_, dir)) = &active {
        if !dirs.iter().any(|d| same_dir(d, dir)) {
            dirs.push(dir.clone());
        }
    }
    if dirs.is_empty() {
        return if crate::sources::manual_root().is_none() {
            Err("Pick a Roblox folder first.".into())
        } else {
            Err("No Roblox installation was found.".into())
        };
    }
    let emulator = folder().join("RobloxPlayerBeta.dll");
    let mut restored = 0usize;
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let dll = dir.join("RobloxPlayerBeta.dll");
        let backup = dir.join(DLL_BACKUP);
        let saved = dir.join(DLL_EMU);
        let legacy_dir = dir.join(LEGACY_BACKUP_DIR);
        let legacy = legacy_dir.join("RobloxPlayerBeta.dll");
        let backup_ok = backup.is_file() && !emulate_matches(&backup, &emulator);
        let legacy_ok = legacy.is_file() && !emulate_matches(&legacy, &emulator);
        if backup_ok || legacy_ok {
            let source = if backup_ok { &backup } else { &legacy };
            if !dll.is_file() || !same_file(&dll, source) {
                remove_dll(&dll)?;
                std::fs::copy(source, &dll).map_err(|_| dll_in_use("RobloxPlayerBeta.dll"))?;
            }
            restored += 1;
        } else if saved.is_file() {
            if !dll.is_file() {
                return Err("RobloxPlayerBeta.dll is missing. Reinstall files in Settings.".into());
            }
            if emulate_matches(&dll, &emulator) {
                return Err(
                    "The original RobloxPlayerBeta.dll is missing. Reinstall Roblox or pick the Roblox folder again."
                        .into(),
                );
            }
            restored += 1;
        } else if dll.is_file() && emulate_matches(&dll, &emulator) {
            let legacy_stock = active
                .as_ref()
                .filter(|(_, d)| same_dir(d, &dir))
                .map(|(h, _)| paths::stock_client(h).join("RobloxPlayerBeta.dll"))
                .filter(|p| p.is_file() && !emulate_matches(p, &emulator));
            let Some(source) = legacy_stock else {
                return Err(
                    "The original RobloxPlayerBeta.dll is missing. Reinstall Roblox or pick the Roblox folder again."
                        .into(),
                );
            };
            remove_dll(&dll)?;
            std::fs::copy(&source, &dll).map_err(|_| dll_in_use("RobloxPlayerBeta.dll"))?;
            restored += 1;
        }
        if backup.is_file() {
            std::fs::remove_file(&backup).map_err(|_| dll_in_use(DLL_BACKUP))?;
        }
        if saved.is_file() {
            std::fs::remove_file(&saved).map_err(|_| dll_in_use(DLL_EMU))?;
        }
        if legacy_dir.is_dir() {
            let _ = std::fs::remove_dir_all(&legacy_dir);
        }
        for name in ["Module.dll", "emu.ini", INJECTOR_FILE] {
            let path = dir.join(name);
            if path.is_file() {
                std::fs::remove_file(&path).map_err(|_| {
                    format!("{name} is in use. Close Roblox and try again.")
                })?;
            }
        }
    }
    Ok(restored)
}

fn place_of(name: &str) -> &'static str {
    match name {
        "shaders.zip" => "shaders",
        "ssl.zip" => "ssl",
        "WebView2RuntimeInstaller.zip" => "WebView2RuntimeInstaller",
        "content-avatar.zip" => "content/avatar",
        "content-configs.zip" => "content/configs",
        "content-fonts.zip" => "content/fonts",
        "content-models.zip" => "content/models",
        "content-sky.zip" => "content/sky",
        "content-sounds.zip" => "content/sounds",
        "content-textures2.zip" => "content/textures",
        "content-textures3.zip" => "PlatformContent/pc/textures",
        "content-terrain.zip" => "PlatformContent/pc/terrain",
        "content-platform-fonts.zip" => "PlatformContent/pc/fonts",
        "content-platform-dictionaries.zip" => "PlatformContent/pc/shared_compression_dictionaries",
        "extracontent-places.zip" => "ExtraContent/places",
        "extracontent-luapackages.zip" => "ExtraContent/LuaPackages",
        "extracontent-translations.zip" => "ExtraContent/translations",
        "extracontent-models.zip" => "ExtraContent/models",
        "extracontent-textures.zip" => "ExtraContent/textures",
        _ => "",
    }
}

static CANCEL: AtomicBool = AtomicBool::new(false);

pub fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

struct Reporter {
    app: AppHandle,
    sizes: Vec<u64>,
    received: Mutex<Vec<u64>>,
    last: Mutex<Instant>,
}

impl Reporter {
    fn report(&self, i: usize, n: u64) {
        let mut r = self.received.lock().unwrap();
        r[i] = n.max(r[i]);
        let mut last = self.last.lock().unwrap();
        let now = Instant::now();
        if n < self.sizes[i] && now.duration_since(*last).as_millis() < 60 {
            return;
        }
        *last = now;
        let _ = self.app.emit("install-progress", r.clone());
    }
    fn initial(&self) {
        let r = self.received.lock().unwrap().clone();
        let _ = self.app.emit("install-progress", r);
    }
}

/// Downloads what is missing or out of date and puts it together. Nothing is run or loaded.
pub async fn install(app: AppHandle) -> Result<(), String> {
    install_inner(app, false, None).await
}

/// Re-downloads every Orion file and rebuilds Orion's client copies.
pub async fn reinstall(app: AppHandle, method: Option<String>) -> Result<(), String> {
    install_inner(app, true, method.as_deref()).await
}

async fn install_inner(app: AppHandle, fresh: bool, method: Option<&str>) -> Result<(), String> {
    let v = versions().await;
    let files = v.get("files").and_then(|f| f.as_array()).cloned().unwrap_or_default();
    let module = v.get("module").and_then(|m| m.as_str()).map(String::from);
    let emulator = v
        .get("emulator")
        .and_then(|e| e.get("tag"))
        .and_then(|t| t.as_str())
        .map(String::from);
    let injector = v
        .get("injector")
        .and_then(|e| e.get("tag"))
        .and_then(|t| t.as_str())
        .map(String::from);
    let injector_sha = files
        .iter()
        .find(|f| f.get("name").and_then(|n| n.as_str()) == Some(INJECTOR_FILE))
        .and_then(|f| f.get("sha256"))
        .and_then(|s| s.as_str())
        .map(String::from);
    let client = v.get("client").cloned().unwrap_or(serde_json::Value::Null);
    let client_hash = client.get("hash").and_then(|h| h.as_str()).map(String::from);
    let client_version = client
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let (Some(module), Some(emulator), Some(injector), Some(injector_sha), Some(client_hash)) = (
        module,
        emulator,
        injector,
        injector_sha,
        client_hash.filter(|h| !h.is_empty()),
    ) else {
        return Err("The downloads could not be found. Check your connection and try again.".into());
    };
    if files.len() < 5 {
        return Err("The downloads could not be found. Check your connection and try again.".into());
    }

    let manual_dir = crate::sources::manual_for(&client_version);
    let target = manual_dir
        .clone()
        .unwrap_or_else(|| paths::clients().join(&client_hash));
    CANCEL.store(false, Ordering::SeqCst);
    if fresh {
        remove_for_reinstall(&client_hash)?;
    }
    std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
    let have = if fresh { None } else { installed() };
    let sizes: Vec<u64> = files
        .iter()
        .map(|f| f.get("size").and_then(|s| s.as_u64()).unwrap_or(0))
        .collect();
    let received: Vec<u64> = files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let name = f.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let done = if name == "Roblox" {
                have.as_ref().map_or(false, |h| {
                    h.client == client_hash && installed_dir(h) == target
                })
            } else if name == INJECTOR_FILE {
                have.as_ref().map_or(false, |h| {
                    h.injector_sha == injector_sha && folder().join(INJECTOR_FILE).exists()
                })
            } else {
                let sha = f.get("sha256").and_then(|s| s.as_str()).unwrap_or("");
                have.as_ref()
                    .and_then(|h| h.files.get(name))
                    .map_or(false, |got| got == sha)
            };
            if done { sizes[i] } else { 0 }
        })
        .collect();
    let reporter = Arc::new(Reporter {
        app: app.clone(),
        sizes: sizes.clone(),
        received: Mutex::new(received),
        last: Mutex::new(Instant::now() - Duration::from_secs(1)),
    });
    reporter.initial();

    let cancel_flag = || CANCEL.load(Ordering::SeqCst);

    // The small files first, so a blocked GitHub shows before the long download.
    for i in (0..files.len()).rev() {
        if reporter.received.lock().unwrap()[i] == sizes[i] {
            continue;
        }
        let f = &files[i];
        let name = f.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
        if name == "Roblox" {
            let rep = reporter.clone();
            let cb: OnBytes = Arc::new(move |n| rep.report(i, n));
            let cancelled: CancelFn = Arc::new(cancel_flag);
            install_client(
                &client_hash,
                &client_version,
                target.clone(),
                cb,
                cancelled,
            )
            .await?;
            continue;
        }
        let url = f.get("url").and_then(|u| u.as_str()).unwrap_or("").to_string();
        let sha = f.get("sha256").and_then(|s| s.as_str()).unwrap_or("").to_string();
        let path = folder().join(&name);
        let rep = reporter.clone();
        let result = download(
            &url,
            &path,
            Check::Sha256(sha),
            &|n| rep.report(i, n),
            &cancel_flag,
        )
        .await;
        if result.is_err() {
            let mut part = path.as_os_str().to_owned();
            part.push(".part");
            let _ = std::fs::remove_file(PathBuf::from(part));
        }
        result?;
    }

    for f in files.iter().skip(1) {
        let name = f.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let placed = target.join(name);
        // emu.ini holds settings, so one that is already there stays.
        if name == "emu.ini" && placed.exists() {
            continue;
        }
        let src = folder().join(name);
        if !src.exists() {
            return Err(format!(
                "{name} was removed right after the download, most likely by your antivirus"
            ));
        }
        if name == "RobloxPlayerBeta.dll" {
            prepare_install_dll(&target, &src, &client_hash)?;
            continue;
        }
        if placed.exists() {
            std::fs::remove_file(&placed)
                .map_err(|_| format!("{name} is in use. Close Roblox and try again."))?;
        }
        std::fs::copy(&src, &placed)
            .map_err(|_| format!("{name} is in use. Close Roblox and try again."))?;
    }

    let mut file_map = serde_json::Map::new();
    for f in files.iter().skip(1) {
        let name = f.get("name").and_then(|n| n.as_str()).unwrap_or("");
        if name == INJECTOR_FILE {
            continue;
        }
        file_map.insert(
            name.to_string(),
            f.get("sha256").cloned().unwrap_or(serde_json::Value::Null),
        );
    }
    let state = serde_json::json!({
        "module": module,
        "emulator": emulator,
        "injector": injector,
        "client": client_hash,
        "client_dir": target.to_string_lossy(),
        "files": file_map,
        "injector_sha": injector_sha,
    });
    let pretty = serde_json::to_string_pretty(&state).map_err(|e| e.to_string())?;
    std::fs::write(manifest(), pretty).map_err(|e| e.to_string())?;
    let own_copy = paths::clients().join(&client_hash);
    if target != own_copy {
        let _ = std::fs::remove_dir_all(&own_copy);
    }
    let _ = std::fs::remove_dir_all(paths::stock_client(&client_hash));
    let _ = ensure_compat(&target.join("RobloxPlayerBeta.exe"));
    if let Some(method) = method {
        activate_client(&target, &client_hash, method)?;
    }
    Ok(())
}

/// Sets the same Windows compatibility flags the other Roblox installs use: Windows 8 mode,
/// fullscreen optimizations off, and run as administrator.
#[cfg(windows)]
pub fn ensure_compat(exe: &Path) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, REG_SZ,
    };
    const ERROR_SUCCESS: u32 = 0;
    const FLAGS: &str = "~ DISABLEDXMAXIMIZEDWINDOWEDMODE RUNASADMIN WIN8RTM";
    let wide = |text: &OsStr| -> Vec<u16> { text.encode_wide().chain(std::iter::once(0)).collect() };
    let subkey = wide(OsStr::new(
        r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
    ));
    let name = wide(exe.as_os_str());
    let value = wide(OsStr::new(FLAGS));
    let mut key: HKEY = std::ptr::null_mut();
    let rc = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut key) };
    if rc != ERROR_SUCCESS {
        return Err(format!("Windows could not open Roblox compatibility settings ({rc})"));
    }
    let bytes = (value.len() * std::mem::size_of::<u16>()) as u32;
    let rc = unsafe {
        RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            REG_SZ,
            value.as_ptr() as *const u8,
            bytes,
        )
    };
    unsafe { RegCloseKey(key) };
    if rc != ERROR_SUCCESS {
        return Err(format!("Windows could not save Roblox compatibility settings ({rc})"));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn ensure_compat(_exe: &Path) -> Result<(), String> {
    Ok(())
}

