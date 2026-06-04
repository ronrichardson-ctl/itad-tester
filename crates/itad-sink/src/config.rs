//! Deployment configuration loaded from `ITAD-DATA/config/config.json`. Missing
//! config -> agent runs anyway, writes to USB only. Malformed config -> the TUI
//! shows the failing field; tests are not run.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("config file not found: {0}")]
    NotFound(String),
    #[error("config file unreadable: {0}")]
    Io(#[from] std::io::Error),
    #[error("config file malformed: {0}")]
    Parse(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    /// Free-form identifier for the deployment (e.g. "facility-acme-bench-3").
    /// Recorded in the result document for downstream filtering.
    pub deployment_id: Option<String>,
    /// Default technician name if the TUI doesn't prompt.
    pub technician: Option<String>,
    /// API target for the best-effort POST. If missing, no POST is attempted.
    pub api: Option<ApiConfig>,
    /// Pre-submit network bring-up. If absent, the agent leaves the radio
    /// alone and relies on whatever NetworkManager's default profile does
    /// (which is DHCP on any wired link).
    pub network: Option<NetworkConfig>,
    /// Per-test tuning overrides, keyed by test name.
    #[serde(default)]
    pub tests: BTreeMap<String, TestTuning>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetworkConfig {
    /// WiFi credentials to associate before submitting results. Open networks
    /// are supported by omitting `psk`.
    pub wifi: Option<WifiConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WifiConfig {
    pub ssid: String,
    /// WPA(2/3)-PSK passphrase. Omit for open networks.
    pub psk: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiConfig {
    pub url: String,
    pub auth: ApiAuth,
    #[serde(default = "default_api_timeout_ms")]
    pub timeout_ms: u64,
}

impl ApiConfig {
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}

fn default_api_timeout_ms() -> u64 {
    10_000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ApiAuth {
    Bearer { token: String },
    Basic { user: String, password: String },
    None,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TestTuning {
    pub enabled: Option<bool>,
    pub duration_secs: Option<u64>,
    pub sample_count: Option<u32>,
}

impl Config {
    /// Load from a file. `ConfigError::NotFound` is distinguished from genuine
    /// errors so the agent can degrade gracefully.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        if !path.exists() {
            return Err(ConfigError::NotFound(path.display().to_string()));
        }
        let text = std::fs::read_to_string(path)?;
        let cfg: Config = serde_json::from_str(&text)?;
        Ok(cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn loads_complete_config() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{
            "deployment_id": "lab-1",
            "technician": "alice",
            "api": {
                "url": "https://example.com/api",
                "auth": {"kind": "bearer", "token": "abc"},
                "timeout_ms": 5000
            },
            "tests": {
                "ram_quick": {"enabled": true, "duration_secs": 45}
            }
        }"#,
        )
        .unwrap();
        let cfg = Config::load(&path).unwrap();
        assert_eq!(cfg.deployment_id.as_deref(), Some("lab-1"));
        let api = cfg.api.unwrap();
        assert_eq!(api.url, "https://example.com/api");
        assert_eq!(api.timeout(), Duration::from_millis(5000));
        match api.auth {
            ApiAuth::Bearer { token } => assert_eq!(token, "abc"),
            _ => panic!("expected bearer auth"),
        }
        assert_eq!(cfg.tests.get("ram_quick").unwrap().duration_secs, Some(45));
    }

    #[test]
    fn missing_file_returns_not_found() {
        let err = Config::load(Path::new("/no/such/file")).unwrap_err();
        assert!(matches!(err, ConfigError::NotFound(_)));
    }

    #[test]
    fn malformed_json_returns_parse_error() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, "{not json").unwrap();
        let err = Config::load(&path).unwrap_err();
        assert!(matches!(err, ConfigError::Parse(_)));
    }

    #[test]
    fn minimal_config_with_no_api_works() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, "{}").unwrap();
        let cfg = Config::load(&path).unwrap();
        assert!(cfg.api.is_none());
        assert!(cfg.network.is_none());
        assert!(cfg.tests.is_empty());
    }

    #[test]
    fn loads_wifi_block() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{
            "network": { "wifi": { "ssid": "bench-vlan", "psk": "hunter2" } }
        }"#,
        )
        .unwrap();
        let cfg = Config::load(&path).unwrap();
        let wifi = cfg.network.unwrap().wifi.unwrap();
        assert_eq!(wifi.ssid, "bench-vlan");
        assert_eq!(wifi.psk.as_deref(), Some("hunter2"));
    }

    #[test]
    fn loads_open_wifi_with_no_psk() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{ "network": { "wifi": { "ssid": "guest" } } }"#,
        )
        .unwrap();
        let cfg = Config::load(&path).unwrap();
        let wifi = cfg.network.unwrap().wifi.unwrap();
        assert_eq!(wifi.ssid, "guest");
        assert!(wifi.psk.is_none());
    }
}
