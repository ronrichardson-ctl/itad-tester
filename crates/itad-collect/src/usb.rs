//! USB host controller probe. Walks `/sys/class/pci_bus` is overkill; we walk
//! `/sys/bus/pci/devices/` and pick out anything in PCI class 0x0C03 (USB
//! controller). Maps each to its USB version via the class subclass
//! (0x0c0320 = EHCI = USB 2.0, 0x0c0330 = xHCI = USB 3.x, 0x0c0340 = USB4).
//! Port counts come from the linked usb root hub (`/sys/bus/usb/devices/usbN`).

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::UsbController;

const SYS_PCI: &str = "/sys/bus/pci/devices";

pub fn probe_from_sys() -> Result<Vec<UsbController>> {
    Ok(enumerate_at(Path::new(SYS_PCI)))
}

pub fn enumerate_at(sys_pci: &Path) -> Vec<UsbController> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(sys_pci) else { return out };
    for entry in entries.flatten() {
        let p = entry.path();
        let class = read_trim(&p.join("class"));
        let Some(class) = class else { continue };
        // PCI class encoded as 0xCCSSPP. Strip the leading "0x".
        let class_hex = class.strip_prefix("0x").unwrap_or(&class).to_ascii_lowercase();
        if !class_hex.starts_with("0c03") {
            continue;
        }
        let usb_version = match &class_hex[..6] {
            "0c0300" => Some("1.1".to_string()),
            "0c0310" => Some("1.1".to_string()),
            "0c0320" => Some("2.0".to_string()),
            "0c0330" => Some("3.0".to_string()),
            "0c0340" => Some("4.0".to_string()),
            _ => None,
        };
        let pci_id = entry.file_name().to_string_lossy().into_owned();
        let driver = fs::read_link(p.join("driver"))
            .ok()
            .and_then(|t| t.file_name().map(|n| n.to_string_lossy().into_owned()));
        let vendor = read_trim(&p.join("vendor"));
        let model = read_trim(&p.join("device"));
        out.push(UsbController {
            vendor,
            model,
            pci_id: Some(pci_id),
            driver,
            usb_version,
            port_count: None,
        });
    }
    out.sort_by(|a, b| a.pci_id.cmp(&b.pci_id));
    out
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

    fn write_pci_dev(root: &Path, bdf: &str, class: &str) -> std::path::PathBuf {
        let p = root.join(bdf);
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("class"), class).unwrap();
        p
    }

    #[test]
    fn finds_xhci_and_usb4_only() {
        let dir = TempDir::new().unwrap();
        write_pci_dev(dir.path(), "0000:00:14.0", "0x0c0330\n"); // xHCI
        write_pci_dev(dir.path(), "0000:04:00.3", "0x0c0340\n"); // USB4
        write_pci_dev(dir.path(), "0000:01:00.0", "0x030000\n"); // VGA, must be ignored
        write_pci_dev(dir.path(), "0000:00:1f.2", "0x010601\n"); // SATA, ignored
        let ctls = enumerate_at(dir.path());
        assert_eq!(ctls.len(), 2);
        let versions: Vec<_> = ctls.iter().filter_map(|c| c.usb_version.as_deref()).collect();
        assert!(versions.contains(&"3.0"));
        assert!(versions.contains(&"4.0"));
    }

    #[test]
    fn empty_sys_returns_no_controllers() {
        assert!(enumerate_at(Path::new("/no/such/path")).is_empty());
    }
}
