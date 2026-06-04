//! Pre-submit network bring-up and link check. Wraps `nmcli` for WiFi
//! association; reads `/sys/class/net/*/operstate` for the link-up check that
//! gates the HTTP POST. Ethernet doesn't need bring-up — NetworkManager's
//! default profile DHCPs any wired link automatically; the same operstate
//! check covers it.

use std::fs;
use std::path::Path;
use std::process::Command;

use thiserror::Error;
use tracing::info;

use crate::config::WifiConfig;

#[derive(Debug, Error)]
pub enum NetworkError {
    #[error("nmcli not found on PATH (NetworkManager missing?)")]
    NmcliMissing,
    #[error("nmcli failed: {0}")]
    NmcliFailed(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Associate to a WiFi network via NetworkManager. Blocks up to 20 s waiting
/// for the association to complete (`nmcli --wait 20`). Open networks are
/// supported by leaving `psk` unset on the config. 802.1X / EAP / hidden
/// SSIDs are not handled in v1.
pub fn bring_up_wifi(cfg: &WifiConfig) -> Result<(), NetworkError> {
    let mut args: Vec<&str> = vec!["--wait", "20", "device", "wifi", "connect", &cfg.ssid];
    if let Some(psk) = cfg.psk.as_deref() {
        args.push("password");
        args.push(psk);
    }
    info!("bringing up WiFi ssid={}", cfg.ssid);
    let out = match Command::new("nmcli").args(&args).output() {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(NetworkError::NmcliMissing);
        }
        Err(e) => return Err(e.into()),
    };
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(NetworkError::NmcliFailed(stderr));
    }
    info!("WiFi associated to {}", cfg.ssid);
    Ok(())
}

/// True if any non-loopback interface is in operstate "up". This gates the
/// HTTP POST so we skip the 10 s API timeout when there's clearly no link
/// (USB-only mode). It's deliberately permissive: a link with no DHCP lease
/// still reads as up, and the POST will then fail on the actual request —
/// fine, the local file is the durable record.
pub fn is_connected() -> bool {
    is_connected_under(Path::new("/sys/class/net"))
}

fn is_connected_under(sys_class_net: &Path) -> bool {
    let Ok(entries) = fs::read_dir(sys_class_net) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == "lo" {
            continue;
        }
        let state_path = entry.path().join("operstate");
        if let Ok(state) = fs::read_to_string(&state_path) {
            if state.trim() == "up" {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn iface(root: &Path, name: &str, state: &str) {
        let p = root.join(name);
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("operstate"), state).unwrap();
    }

    #[test]
    fn link_up_on_ethernet_reads_as_connected() {
        let d = TempDir::new().unwrap();
        iface(d.path(), "lo", "unknown");
        iface(d.path(), "eth0", "up");
        assert!(is_connected_under(d.path()));
    }

    #[test]
    fn only_loopback_is_not_connected() {
        let d = TempDir::new().unwrap();
        iface(d.path(), "lo", "unknown");
        assert!(!is_connected_under(d.path()));
    }

    #[test]
    fn all_ifaces_down_is_not_connected() {
        let d = TempDir::new().unwrap();
        iface(d.path(), "eth0", "down");
        iface(d.path(), "wlan0", "down");
        assert!(!is_connected_under(d.path()));
    }

    #[test]
    fn wifi_associated_counts_as_connected() {
        let d = TempDir::new().unwrap();
        iface(d.path(), "eth0", "down");
        iface(d.path(), "wlan0", "up");
        assert!(is_connected_under(d.path()));
    }

    #[test]
    fn missing_sysfs_is_not_connected() {
        assert!(!is_connected_under(Path::new("/no/such/sysfs")));
    }
}
