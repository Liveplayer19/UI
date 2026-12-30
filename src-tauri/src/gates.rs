use crate::paths;
use serde_json::{Map, Value};

// Orion Module looks for these empty files in %APPDATA%\Orion, which is also this app's data folder.
// "x.on" turns something on that is off by default, "x.off" the other way around.
const MARKERS: &[(&str, &str)] = &[
    ("oth", "oth.off"),
    // The module now enables RakNet by default; raknet.off disables it.
    ("raknet", "raknet.off"),
    ("net", "net.on"),
    ("autoexec", "autoexec.off"),
    ("internal-ui", "internal-ui.off"),
    ("fps-overlay", "fps-overlay.on"),
    ("mcp", "mcp.on"),
    ("logs", "logs.on"),
    ("auto-update", "auto-update.on"),
];

pub fn gates() -> Value {
    let mut map = Map::new();
    for (gate, marker) in MARKERS {
        let exists = paths::appdata().join(marker).exists();
        map.insert(gate.to_string(), Value::Bool(exists == marker.ends_with(".on")));
    }
    Value::Object(map)
}

pub fn set_gate(gate: &str, on: bool) -> Result<(), String> {
    let marker = MARKERS
        .iter()
        .find(|(g, _)| *g == gate)
        .map(|(_, m)| *m)
        .ok_or_else(|| format!("Unknown switch {gate}"))?;
    let path = paths::appdata().join(marker);
    if on == marker.ends_with(".on") {
        std::fs::write(&path, "").map_err(|e| e.to_string())
    } else {
        let _ = std::fs::remove_file(&path);
        Ok(())
    }
}
