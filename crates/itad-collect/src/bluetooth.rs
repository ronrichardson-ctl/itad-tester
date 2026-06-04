//! Bluetooth adapter probe. Reads `/sys/class/bluetooth/hci*` for the
//! controller's BD_ADDR and name. We track adapter presence — paired devices
//! are irrelevant on a freshly-booted live image.

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::BluetoothAdapter;

const SYS_BT: &str = "/sys/class/bluetooth";

pub fn probe_from_sys() -> Result<Option<BluetoothAdapter>> {
    Ok(probe_at(Path::new(SYS_BT)))
}

pub fn probe_at(sys_bt: &Path) -> Option<BluetoothAdapter> {
    let entries = fs::read_dir(sys_bt).ok()?;
    for entry in entries.flatten() {
        let dirname = entry.file_name();
        let dirname = dirname.to_string_lossy();
        if !dirname.starts_with("hci") {
            continue;
        }
        let p = entry.path();
        let name = read_trim(&p.join("name")).filter(|s| !s.is_empty());
        // address sysfs node has the BD_ADDR, lowercase colon-separated.
        let address = read_trim(&p.join("address"));
        let manufacturer = read_trim(&p.join("manufacturer"));
        return Some(BluetoothAdapter {
            name,
            address,
            manufacturer,
        });
    }
    None
}

fn read_trim(p: &Path) -> Option<String> {
    let raw = fs::read_to_string(p).ok()?;
    let t = raw.trim();
    if t.is_empty() { None } else { Some(t.to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn finds_hci0_adapter() {
        let dir = TempDir::new().unwrap();
        let hci = dir.path().join("hci0");
        fs::create_dir_all(&hci).unwrap();
        fs::write(hci.join("address"), "38:8d:3d:15:49:18\n").unwrap();
        fs::write(hci.join("name"), "hci0\n").unwrap();
        let bt = probe_at(dir.path()).unwrap();
        assert_eq!(bt.address.as_deref(), Some("38:8d:3d:15:49:18"));
        assert_eq!(bt.name.as_deref(), Some("hci0"));
    }

    #[test]
    fn no_adapter_yields_none() {
        let dir = TempDir::new().unwrap();
        // empty bluetooth class dir, no hci*
        assert!(probe_at(dir.path()).is_none());
    }

    #[test]
    fn missing_dir_yields_none() {
        assert!(probe_at(Path::new("/nope")).is_none());
    }
}
