//! The bass-led app that `board install app` puts on the board. The files
//! are built into the binary, so the host always installs the firmware it
//! was made with, from any folder.

pub const BOOT_PY: &str = include_str!("../../../firmware/boot.py");
pub const MAIN_PY: &str = include_str!("../../../firmware/main.py");

/// Files that belong to the app on the board (config.py holds Wi-Fi details).
pub const APP_FILES: [&str; 3] = ["boot.py", "main.py", "config.py"];

/// FW_VERSION from a main.py, e.g. `FW_VERSION = "0.3.0"` → "0.3.0".
pub fn version_in(main_py: &str) -> Option<String> {
    main_py.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("FW_VERSION")?.trim_start();
        let value = rest.strip_prefix('=')?.trim();
        Some(value.trim_matches(['"', '\'']).to_string())
    })
}

/// The firmware version built into this host.
pub fn version() -> String {
    version_in(MAIN_PY).unwrap_or_else(|| "unknown".into())
}
