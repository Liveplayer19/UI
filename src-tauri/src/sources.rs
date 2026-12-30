use crate::paths;
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// One Roblox build found on this PC: a folder holding RobloxPlayerBeta.exe.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Install {
    pub name: String,
    pub launcher: String,
    pub path: String,
    pub version: String,
    pub manual: bool,
}

fn manual_file() -> PathBuf {
    paths::appdata().join("roblox_source.txt")
}

pub fn manual_root() -> Option<PathBuf> {
    let raw = fs::read_to_string(manual_file()).ok()?;
    let line = raw.lines().map(str::trim).find(|l| !l.is_empty())?;
    let path = PathBuf::from(line);
    path.exists().then_some(path)
}

pub fn set_manual(path: Option<&Path>) -> Result<(), String> {
    let file = manual_file();
    match path {
        Some(path) => {
            fs::create_dir_all(paths::appdata()).map_err(|e| e.to_string())?;
            fs::write(&file, path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
        }
        None => match fs::remove_file(&file) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        },
    }
}

/// A version folder ready to be reused for Orion's copies.
pub fn ready(dir: &Path) -> bool {
    dir.join("RobloxPlayerBeta.exe").is_file()
        && dir.join("RobloxPlayerBeta.dll").is_file()
        && dir.join("content").is_dir()
}

/// The four-part version embedded in RobloxPlayerBeta.exe, not its folder name.
#[cfg(windows)]
fn version_of(dir: &Path) -> String {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };

    let exe = dir.join("RobloxPlayerBeta.exe");
    let wide: Vec<u16> = exe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return String::new();
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, data.as_mut_ptr() as *mut c_void) == 0 {
            return String::new();
        }

        let query = |key: &str| -> String {
            let key: Vec<u16> = key.encode_utf16().chain(std::iter::once(0)).collect();
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let mut len: u32 = 0;
            if VerQueryValueW(
                data.as_ptr() as *const c_void,
                key.as_ptr(),
                &mut ptr,
                &mut len,
            ) == 0
                || ptr.is_null()
            {
                return String::new();
            }
            let chars = std::slice::from_raw_parts(ptr as *const u16, len as usize);
            let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
            String::from_utf16_lossy(&chars[..end])
        };

        let mut langs = vec![(0x0409u16, 0x04b0u16), (0x0409, 0x04e4)];
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        let translation: Vec<u16> = "\\VarFileInfo\\Translation"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        if VerQueryValueW(
            data.as_ptr() as *const c_void,
            translation.as_ptr(),
            &mut ptr,
            &mut len,
        ) != 0
            && !ptr.is_null()
            && len >= 2
        {
            let pair = ptr as *const u16;
            let lang = *pair;
            let codepage = *pair.add(1);
            langs.insert(0, (lang, codepage));
        }

        for (lang, codepage) in langs {
            for field in ["FileVersion", "ProductVersion"] {
                let raw = query(&format!("\\StringFileInfo\\{lang:04x}{codepage:04x}\\{field}"));
                let parts: Vec<&str> = raw
                    .split(|c: char| !c.is_ascii_digit())
                    .filter(|s| !s.is_empty())
                    .collect();
                if parts.len() >= 4 {
                    return parts[..4].join(".");
                }
            }
        }
        String::new()
    }
}

#[cfg(not(windows))]
fn version_of(_dir: &Path) -> String {
    String::new()
}

fn collect_exe_dirs(root: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let mut visited = 0usize;
    collect_exe_dirs_inner(root, depth, out, &mut visited);
}

fn collect_exe_dirs_inner(root: &Path, depth: usize, out: &mut Vec<PathBuf>, visited: &mut usize) {
    if depth == 0 || out.len() >= 200 || *visited >= 4000 || !root.is_dir() {
        return;
    }
    *visited += 1;
    if root.join("RobloxPlayerBeta.exe").is_file() {
        out.push(root.to_path_buf());
        return;
    }
    let Ok(entries) = fs::read_dir(root) else { return };
    let mut children: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.path())
        .collect();
    children.sort();
    for child in children {
        collect_exe_dirs_inner(&child, depth - 1, out, visited);
    }
}

pub fn contains_install(root: &Path) -> bool {
    let mut dirs = Vec::new();
    collect_exe_dirs(root, 4, &mut dirs);
    !dirs.is_empty()
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

fn own_copy(path: &Path) -> bool {
    path_key(path).starts_with(&format!("{}\\", path_key(&paths::localdata())))
}

fn push(out: &mut Vec<Install>, seen: &mut HashSet<String>, dir: &Path, launcher: &str, manual: bool) {
    if own_copy(dir) {
        return;
    }
    let key = path_key(dir);
    if !seen.insert(key) {
        return;
    }
    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("Roblox")
        .to_string();
    out.push(Install {
        name,
        launcher: launcher.to_string(),
        path: dir.to_string_lossy().to_string(),
        version: version_of(dir),
        manual,
    });
}

fn pretty_launcher(name: &str) -> String {
    match name.to_lowercase().as_str() {
        "roblox" => "Roblox".into(),
        "bloxstrap" => "Bloxstrap".into(),
        "fishstrap" => "Fishstrap".into(),
        "exploitstrap" => "ExploitStrap".into(),
        "froststrap" => "Froststrap".into(),
        "voidstrap" => "Voidstrap".into(),
        "wingstrap" => "Wingstrap".into(),
        "corestrap" => "Corestrap".into(),
        _ => name.to_string(),
    }
}

fn scan_launcher(base: &Path, launcher: &str, out: &mut Vec<Install>, seen: &mut HashSet<String>) {
    let versions = base.join("Versions");
    let root = if versions.is_dir() { versions } else { base.to_path_buf() };
    let mut dirs = Vec::new();
    collect_exe_dirs(&root, 4, &mut dirs);
    dirs.sort();
    for dir in dirs {
        push(out, seen, &dir, launcher, false);
    }
}

/// Every Roblox installation Orion can find, manual folder first.
pub fn scan() -> Vec<Install> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    if let Some(root) = manual_root() {
        let mut dirs = Vec::new();
        collect_exe_dirs(&root, 4, &mut dirs);
        dirs.sort();
        for dir in dirs {
            push(&mut out, &mut seen, &dir, "Manual folder", true);
        }
    }

    let local = paths::local_appdata();
    let Ok(entries) = fs::read_dir(&local) else { return out };
    let mut launchers: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            name == "roblox" || name.ends_with("strap")
        })
        .map(|e| e.path())
        .collect();
    launchers.sort();
    for base in launchers {
        let raw = base.file_name().and_then(|n| n.to_str()).unwrap_or("Roblox");
        let launcher = pretty_launcher(raw);
        scan_launcher(&base, &launcher, &mut out, &mut seen);
    }
    out
}

/// Every version folder under the manually picked Roblox folder.
pub fn manual_dirs() -> Vec<PathBuf> {
    let Some(root) = manual_root() else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    collect_exe_dirs(&root, 4, &mut dirs);
    dirs.sort();
    dirs
}

/// The manually picked Roblox folder for a build version, if one matches.
pub fn manual_for(version: &str) -> Option<PathBuf> {
    if version.is_empty() {
        return None;
    }
    manual_root()?;
    manual_dirs()
        .into_iter()
        .filter(|dir| !own_copy(dir) && ready(dir))
        .find(|dir| version_of(dir).eq_ignore_ascii_case(version))
}

/// The best local source for a Roblox version, preferring the manual folder.
pub fn best_for(version: &str) -> Option<PathBuf> {
    if version.is_empty() {
        return None;
    }
    scan()
        .into_iter()
        .filter(|i| i.version.eq_ignore_ascii_case(version))
        .map(|i| PathBuf::from(i.path))
        .find(|dir| ready(dir))
}

#[cfg(test)]
mod tests {
    use super::version_of;
    use std::path::Path;

    #[test]
    fn missing_client_has_no_version() {
        assert_eq!(version_of(Path::new(r"Z:\orion-no-such-client")), "");
    }


}
