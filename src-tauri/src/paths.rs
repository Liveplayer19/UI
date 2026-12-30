use std::path::PathBuf;

fn env_dir(key: &str) -> PathBuf {
    PathBuf::from(std::env::var(key).unwrap_or_else(|_| ".".into()))
}

/// %APPDATA%\Orion — same folder the module reads its markers from.
pub fn appdata() -> PathBuf {
    env_dir("APPDATA").join("Orion")
}

/// %LOCALAPPDATA% — where Roblox and the launchers keep their installs.
pub fn local_appdata() -> PathBuf {
    env_dir("LOCALAPPDATA")
}

/// %LOCALAPPDATA%\Orion — bridge registrations and Orion's own Roblox copy.
pub fn localdata() -> PathBuf {
    local_appdata().join("Orion")
}

pub fn bin_dir() -> PathBuf {
    appdata().join("bin")
}

pub fn clients() -> PathBuf {
    localdata().join("Roblox").join("Versions")
}

/// Unmodified copy of a Roblox client, used by the injection method.
pub fn stock_client(hash: &str) -> PathBuf {
    clients().join(format!("{hash}-stock"))
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
