//! Wi-Fi details for the board's config.py, from environment variables or a
//! `.env` file. The password is never printed.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};

use super::raw_repl::py_str;

pub struct WifiConfig {
    pub ssid: String,
    password: String,
    pub udp_port: u16,
    /// Where the values came from, for messages.
    pub source: String,
}

impl std::fmt::Debug for WifiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WifiConfig")
            .field("ssid", &self.ssid)
            .field("password", &"<hidden>")
            .field("udp_port", &self.udp_port)
            .finish()
    }
}

impl WifiConfig {
    /// WIFI_SSID / WIFI_PASSWORD / UDP_PORT from the environment, otherwise
    /// from the first `.env` found in `start` or a folder above it.
    pub fn load(start: &Path) -> anyhow::Result<WifiConfig> {
        let get = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        if let (Some(ssid), Some(password)) = (get("WIFI_SSID"), get("WIFI_PASSWORD")) {
            return WifiConfig::new(ssid, password, get("UDP_PORT"), "environment".into());
        }
        let Some(path) = find_env_file(start) else {
            bail!(
                "no Wi-Fi details. Set WIFI_SSID and WIFI_PASSWORD, or put them in a .env \
                 file (see .env.example in the repo)"
            );
        };
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("could not read {}", path.display()))?;
        let vars = parse_env(&text);
        let get = |k: &str| {
            vars.iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
                .filter(|v| !v.is_empty())
        };
        match (get("WIFI_SSID"), get("WIFI_PASSWORD")) {
            (Some(ssid), Some(password)) => {
                WifiConfig::new(ssid, password, get("UDP_PORT"), path.display().to_string())
            }
            _ => bail!("{} has no WIFI_SSID and WIFI_PASSWORD", path.display()),
        }
    }

    pub fn new(
        ssid: String,
        password: String,
        udp_port: Option<String>,
        source: String,
    ) -> anyhow::Result<WifiConfig> {
        let udp_port = match udp_port {
            Some(p) => p
                .trim()
                .parse()
                .with_context(|| format!("UDP_PORT is not a port number: {p}"))?,
            None => 4210,
        };
        Ok(WifiConfig {
            ssid,
            password,
            udp_port,
            source,
        })
    }

    /// The board's config.py.
    pub fn config_py(&self) -> String {
        format!(
            "# Written by bass-led board install app.\n\
             WIFI_SSID = {}\n\
             WIFI_PASSWORD = {}\n\
             UDP_PORT = {}\n",
            py_str(&self.ssid),
            py_str(&self.password),
            self.udp_port
        )
    }
}

/// The first `.env` in `start` or the folders above it.
pub fn find_env_file(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .map(|dir| dir.join(".env"))
        .find(|p| p.is_file())
}

/// KEY=VALUE lines; blank lines, `#` comments and an `export ` prefix are
/// allowed, and values may be wrapped in single or double quotes.
pub fn parse_env(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let line = line.strip_prefix("export ").unwrap_or(line);
            let (key, value) = line.split_once('=')?;
            let value = value.trim();
            let value = if value.len() >= 2
                && ((value.starts_with('"') && value.ends_with('"'))
                    || (value.starts_with('\'') && value.ends_with('\'')))
            {
                &value[1..value.len() - 1]
            } else {
                value
            };
            Some((key.trim().to_string(), value.to_string()))
        })
        .collect()
}
