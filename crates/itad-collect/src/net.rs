//! Network probe. Enumerates interfaces from `/sys/class/net`, classifies kind,
//! and reads MAC / speed / link state from sysfs. Cross-references with `lspci`
//! through the driver name where possible.

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::{NetIface, NetKind};

const SYS_NET: &str = "/sys/class/net";

pub fn enumerate() -> Result<Vec<NetIface>> {
    enumerate_at(Path::new(SYS_NET))
}

pub fn enumerate_at(sys_net: &Path) -> Result<Vec<NetIface>> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(sys_net) else {
        return Ok(out);
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy().to_string();
        let p = entry.path();
        // Virtual ifaces (bridges, veth, dummy, tap) are kept in inventory but
        // flagged via `is_virtual`. Downstream consumers can filter rather than
        // losing topology entirely.
        let is_virtual = fs::read_link(&p)
            .ok()
            .map(|t| t.to_string_lossy().contains("/virtual/"))
            .unwrap_or(false);
        let internal = name == "lo";
        out.push(read_iface(&p, &name, is_virtual, internal));
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn read_iface(sys_path: &Path, name: &str, is_virtual: bool, internal: bool) -> NetIface {
    let mac = read_trim(&sys_path.join("address"));
    let speed_mbps = read_trim(&sys_path.join("speed"))
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|n| *n > 0)
        .map(|n| n as u32);
    let link_up = read_trim(&sys_path.join("operstate")).map(|s| s == "up");
    let driver = read_link_basename(&sys_path.join("device/driver"));
    let kind = if internal {
        NetKind::Other
    } else {
        classify_kind(sys_path, name, driver.as_deref())
    };
    let mtu = read_trim(&sys_path.join("mtu")).and_then(|s| s.parse::<u32>().ok());
    let duplex = read_trim(&sys_path.join("duplex"))
        .filter(|s| s != "unknown");

    NetIface {
        name: name.to_string(),
        mac,
        kind,
        speed_mbps,
        link_up,
        driver,
        vendor: read_trim(&sys_path.join("device/vendor")),
        model: read_trim(&sys_path.join("device/device")),
        is_virtual,
        internal,
        mtu,
        duplex,
    }
}

fn classify_kind(sys_path: &Path, name: &str, driver: Option<&str>) -> NetKind {
    if sys_path.join("wireless").exists() || sys_path.join("phy80211").exists() {
        return NetKind::Wifi;
    }
    if name.starts_with("wl") || matches!(driver, Some(d) if d.contains("wifi") || d.contains("wireless")) {
        return NetKind::Wifi;
    }
    if name.starts_with("bnep") || name.starts_with("bt") {
        return NetKind::Bluetooth;
    }
    if name.starts_with("wwan") {
        return NetKind::Cellular;
    }
    if name.starts_with("en") || name.starts_with("eth") {
        return NetKind::Ethernet;
    }
    NetKind::Other
}

fn read_trim(p: &Path) -> Option<String> {
    let raw = fs::read_to_string(p).ok()?;
    let t = raw.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn read_link_basename(p: &Path) -> Option<String> {
    let target = fs::read_link(p).ok()?;
    target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write(p: &Path, s: &str) {
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(p, s).unwrap();
    }

    #[test]
    fn enumerates_a_fake_ethernet() {
        let dir = TempDir::new().unwrap();
        let eth = dir.path().join("enp0s31f6");
        fs::create_dir_all(&eth).unwrap();
        write(&eth.join("address"), "a0:b1:c2:d3:e4:f5\n");
        write(&eth.join("speed"), "1000\n");
        write(&eth.join("operstate"), "up\n");
        write(&eth.join("mtu"), "1500\n");
        write(&eth.join("duplex"), "full\n");

        let ifaces = enumerate_at(dir.path()).unwrap();
        assert_eq!(ifaces.len(), 1);
        assert_eq!(ifaces[0].name, "enp0s31f6");
        assert_eq!(ifaces[0].mac.as_deref(), Some("a0:b1:c2:d3:e4:f5"));
        assert_eq!(ifaces[0].speed_mbps, Some(1000));
        assert_eq!(ifaces[0].link_up, Some(true));
        assert_eq!(ifaces[0].kind, NetKind::Ethernet);
        assert_eq!(ifaces[0].mtu, Some(1500));
        assert_eq!(ifaces[0].duplex.as_deref(), Some("full"));
        assert!(!ifaces[0].is_virtual);
        assert!(!ifaces[0].internal);
    }

    #[test]
    fn loopback_is_kept_with_internal_flag() {
        let dir = TempDir::new().unwrap();
        let lo = dir.path().join("lo");
        fs::create_dir_all(&lo).unwrap();
        write(&lo.join("address"), "00:00:00:00:00:00\n");
        write(&lo.join("operstate"), "unknown\n");
        let ifaces = enumerate_at(dir.path()).unwrap();
        assert_eq!(ifaces.len(), 1);
        assert_eq!(ifaces[0].name, "lo");
        assert!(ifaces[0].internal);
    }

    #[test]
    fn classifies_wifi_when_wireless_dir_present() {
        let dir = TempDir::new().unwrap();
        let wifi = dir.path().join("wlp3s0");
        fs::create_dir_all(wifi.join("wireless")).unwrap();
        write(&wifi.join("address"), "11:22:33:44:55:66\n");

        let ifaces = enumerate_at(dir.path()).unwrap();
        assert_eq!(ifaces.len(), 1);
        assert_eq!(ifaces[0].kind, NetKind::Wifi);
    }

    #[test]
    fn classify_kind_by_name_prefix() {
        let dir = TempDir::new().unwrap();
        assert_eq!(classify_kind(dir.path(), "eth0", None), NetKind::Ethernet);
        assert_eq!(classify_kind(dir.path(), "wlan0", None), NetKind::Wifi);
        assert_eq!(classify_kind(dir.path(), "wwan0", None), NetKind::Cellular);
        assert_eq!(classify_kind(dir.path(), "bnep0", None), NetKind::Bluetooth);
    }

}
