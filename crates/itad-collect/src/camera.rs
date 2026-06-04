//! Webcam / v4l2 capture device probe. Enumerates `/sys/class/video4linux/*`
//! and reads each device's `name` + driver. The interactive `webcam` test's
//! `applicable()` previously had to runtime-check this; with the inventory
//! field populated it can be a pure read off `Inventory.cameras`.

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::CameraInfo;

const SYS_V4L: &str = "/sys/class/video4linux";

pub fn probe_from_sys() -> Result<Vec<CameraInfo>> {
    Ok(enumerate_at(Path::new(SYS_V4L)))
}

pub fn enumerate_at(sys_v4l: &Path) -> Vec<CameraInfo> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(sys_v4l) else { return out };
    for entry in entries.flatten() {
        let dirname = entry.file_name();
        let dirname = dirname.to_string_lossy();
        // We only want video capture nodes, not encoders/decoders. Filter on
        // device_caps (bit 0x00000001 = V4L2_CAP_VIDEO_CAPTURE).
        let caps = fs::read_to_string(entry.path().join("device_caps"))
            .ok()
            .and_then(|s| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok());
        if let Some(c) = caps {
            if c & 0x0000_0001 == 0 {
                continue;
            }
        }
        let name = read_trim(&entry.path().join("name"));
        let driver = fs::read_link(entry.path().join("device/driver"))
            .ok()
            .and_then(|t| t.file_name().map(|n| n.to_string_lossy().into_owned()));
        out.push(CameraInfo {
            device: format!("/dev/{dirname}"),
            name,
            driver,
        });
    }
    out.sort_by(|a, b| a.device.cmp(&b.device));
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

    #[test]
    fn enumerates_capture_device() {
        let dir = TempDir::new().unwrap();
        let v0 = dir.path().join("video0");
        fs::create_dir_all(&v0).unwrap();
        fs::write(v0.join("name"), "HP Wide Vision HD Camera: HP\n").unwrap();
        fs::write(v0.join("device_caps"), "0x84a00001\n").unwrap();
        let cams = enumerate_at(dir.path());
        assert_eq!(cams.len(), 1);
        assert_eq!(cams[0].device, "/dev/video0");
        assert_eq!(cams[0].name.as_deref(), Some("HP Wide Vision HD Camera: HP"));
    }

    #[test]
    fn skips_non_capture_node() {
        let dir = TempDir::new().unwrap();
        let v1 = dir.path().join("video1");
        fs::create_dir_all(&v1).unwrap();
        // Caps with no CAPTURE bit set — pure metadata sink.
        fs::write(v1.join("device_caps"), "0x00400000\n").unwrap();
        let cams = enumerate_at(dir.path());
        assert!(cams.is_empty());
    }

    #[test]
    fn empty_sys_yields_no_cameras() {
        assert!(enumerate_at(Path::new("/no/such")).is_empty());
    }
}
