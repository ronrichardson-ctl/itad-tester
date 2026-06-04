//! GPU probe. Enumerates display adapters via `lspci -mmnnv` (parsing the
//! VGA/3D controller entries) and optionally augments with EDID parsing from
//! `/sys/class/drm/*/edid` for the native resolution + monitor manufacturer.

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::{DisplayInfo, EdidInfo, GpuInfo};

/// Parse the output of `lspci -mmnnv` and return GPU entries (VGA + 3D controller).
pub fn parse_lspci(text: &str) -> Vec<GpuInfo> {
    let mut out = Vec::new();
    let mut current: Option<LspciBlock> = None;
    for line in text.lines() {
        if line.trim().is_empty() {
            if let Some(b) = current.take() {
                if b.is_gpu() {
                    out.push(b.into_gpu());
                }
            }
            continue;
        }
        let Some((k, v)) = line.split_once(':') else { continue };
        let k = k.trim();
        let v = v.trim();
        let block = current.get_or_insert_with(LspciBlock::default);
        match k {
            "Class" => block.class = v.to_string(),
            "Vendor" => block.vendor = Some(strip_pci_id(v)),
            "Device" => block.device = Some(strip_pci_id(v)),
            "Driver" => block.driver = Some(v.to_string()),
            "Slot" => block.slot = Some(v.to_string()),
            "SVendor" => block.subsystem_vendor = extract_pci_id(v),
            "SDevice" => block.subsystem_device = extract_pci_id(v),
            _ => {}
        }
        // Extract PCI ID `[1002:73df]` from Class line if present.
        if k == "Class" {
            if let Some(id) = extract_pci_id(v) {
                block.class_id = Some(id);
            }
        }
    }
    if let Some(b) = current {
        if b.is_gpu() {
            out.push(b.into_gpu());
        }
    }
    out
}

#[derive(Default)]
struct LspciBlock {
    class: String,
    class_id: Option<String>,
    vendor: Option<String>,
    device: Option<String>,
    driver: Option<String>,
    slot: Option<String>,
    subsystem_vendor: Option<String>,
    subsystem_device: Option<String>,
}

impl LspciBlock {
    fn is_gpu(&self) -> bool {
        let lc = self.class.to_ascii_lowercase();
        lc.contains("vga compatible controller")
            || lc.contains("3d controller")
            || lc.contains("display controller")
    }
    fn into_gpu(self) -> GpuInfo {
        let pci_id = self.slot;
        let subsystem_id = match (self.subsystem_vendor, self.subsystem_device) {
            (Some(v), Some(d)) => Some(format!("{v}:{d}")),
            _ => None,
        };
        GpuInfo {
            vendor: self.vendor,
            model: self.device,
            pci_id,
            driver: self.driver,
            vram_bytes: None,
            // Left None at parse time; iGPU detection needs a sysfs follow-up
            // (PCI bus 00:02.x for Intel, AMD APU chipset detection) which lspci
            // alone can't reliably do. Filled in by `probe_via_lspci_and_drm`.
            vram_dynamic: None,
            subsystem_id,
            edid: None,
        }
    }
}

fn strip_pci_id(s: &str) -> String {
    // "Advanced Micro Devices, Inc. [AMD/ATI] [1002]" -> strip trailing [xxxx]
    let trimmed = s.trim();
    if let Some(idx) = trimmed.rfind('[') {
        if trimmed.ends_with(']') {
            return trimmed[..idx].trim().to_string();
        }
    }
    trimmed.to_string()
}

fn extract_pci_id(s: &str) -> Option<String> {
    let start = s.rfind('[')?;
    let end = s.rfind(']')?;
    if end > start + 1 {
        Some(s[start + 1..end].to_string())
    } else {
        None
    }
}

/// Parse a raw EDID byte stream. Returns None on too-short / unreadable input;
/// the EDID spec is well-defined for the first 128 bytes which is what we use.
pub fn parse_edid(bytes: &[u8]) -> Option<EdidInfo> {
    if bytes.len() < 128 {
        return None;
    }
    // Header magic: 00 FF FF FF FF FF FF 00
    let magic = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
    if bytes[..8] != magic {
        return None;
    }

    // Manufacturer (bytes 8-9): three 5-bit letters offset by 'A'-1
    let m_raw = u16::from_be_bytes([bytes[8], bytes[9]]);
    let c1 = (((m_raw >> 10) & 0x1F) as u8 + b'A').saturating_sub(1);
    let c2 = (((m_raw >> 5) & 0x1F) as u8 + b'A').saturating_sub(1);
    let c3 = ((m_raw & 0x1F) as u8 + b'A').saturating_sub(1);
    let manufacturer = String::from_utf8(vec![c1, c2, c3]).ok();

    // Manufacture year = bytes[17] + 1990 (if byte != 0xff which means model year)
    let year = if bytes[17] != 0xFF {
        Some(bytes[17] as u16 + 1990)
    } else {
        None
    };

    // First detailed timing descriptor at bytes 54-71 contains preferred (native) resolution.
    let h_active = ((bytes[58] as u32 & 0xF0) << 4) | bytes[56] as u32;
    let v_active = ((bytes[61] as u32 & 0xF0) << 4) | bytes[59] as u32;
    let native_resolution = if h_active > 0 && v_active > 0 {
        Some((h_active, v_active))
    } else {
        None
    };

    // Try to find "Display Product Name" descriptor (type 0xFC) in 18-byte blocks 54-125.
    let mut model: Option<String> = None;
    let mut serial: Option<String> = None;
    for block_start in [54usize, 72, 90, 108] {
        let block = &bytes[block_start..block_start + 18];
        if block[0] == 0 && block[1] == 0 && block[2] == 0 {
            match block[3] {
                0xFC => {
                    model = Some(read_edid_text(&block[5..18]));
                }
                0xFF => {
                    serial = Some(read_edid_text(&block[5..18]));
                }
                _ => {}
            }
        }
    }

    Some(EdidInfo {
        manufacturer,
        model,
        serial,
        year,
        native_resolution,
    })
}

fn read_edid_text(b: &[u8]) -> String {
    b.iter()
        .take_while(|&&c| c != 0x0A)
        .map(|&c| c as char)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Walk `/sys/class/drm` looking for connected outputs and attach their EDID
/// to the first GPU (good enough for v1 — most ITAD units have one GPU).
pub fn attach_edids(gpus: &mut [GpuInfo], drm_root: &Path) {
    let Ok(entries) = fs::read_dir(drm_root) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("card") || !name.contains('-') {
            continue;
        }
        let status_path = entry.path().join("status");
        let connected = fs::read_to_string(&status_path)
            .map(|s| s.trim() == "connected")
            .unwrap_or(false);
        if !connected {
            continue;
        }
        let edid_path = entry.path().join("edid");
        if let Ok(bytes) = fs::read(&edid_path) {
            if let Some(edid) = parse_edid(&bytes) {
                if let Some(gpu) = gpus.first_mut() {
                    gpu.edid = Some(edid);
                    return;
                }
            }
        }
    }
}

/// Enumerate every connected DRM connector as a typed `DisplayInfo`. One entry
/// per attached display. Built-in panel detection is name-based (eDP/LVDS/DSI).
pub fn enumerate_displays(drm_root: &Path) -> Vec<DisplayInfo> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(drm_root) else { return out };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy().to_string();
        if !name.starts_with("card") || !name.contains('-') {
            continue;
        }
        let status_path = entry.path().join("status");
        let connected = fs::read_to_string(&status_path)
            .map(|s| s.trim() == "connected")
            .unwrap_or(false);
        if !connected {
            continue;
        }
        // Connector name is everything after the first dash: "card0-eDP-1" → "eDP-1".
        let connector = name.split_once('-').map(|(_, c)| c.to_string()).unwrap_or(name);
        let builtin = is_builtin_connector(&connector);
        let edid_bytes = fs::read(entry.path().join("edid")).ok();
        let edid = edid_bytes.as_deref().and_then(parse_edid);

        // First line of `modes` is the kernel's preferred mode (usually current).
        let current = fs::read_to_string(entry.path().join("modes"))
            .ok()
            .and_then(|s| s.lines().next().map(parse_mode_string))
            .flatten();

        let mut info = DisplayInfo {
            connector,
            builtin,
            ..DisplayInfo::default()
        };
        if let Some(e) = edid {
            info.manufacturer = e.manufacturer;
            info.model = e.model;
            info.serial = e.serial;
            info.year = e.year;
            info.native_resolution = e.native_resolution;
        }
        info.current_resolution = current;
        out.push(info);
    }
    out.sort_by(|a, b| a.connector.cmp(&b.connector));
    out
}

fn is_builtin_connector(connector: &str) -> bool {
    let c = connector.to_ascii_lowercase();
    c.starts_with("edp") || c.starts_with("lvds") || c.starts_with("dsi") || c.starts_with("dpi")
}

fn parse_mode_string(s: &str) -> Option<(u32, u32)> {
    // Format examples: "1920x1080", "2880x1800@120".
    let s = s.trim();
    let dims = s.split('@').next().unwrap_or(s);
    let (w, h) = dims.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// Mark each GPU with `vram_dynamic` based on whether the matching DRM card
/// exposes `device/mem_info_vram_total`. Absent file → iGPU (true). Non-zero
/// total → dGPU (false). Best-effort; leaves None when the heuristic can't
/// run (e.g., NVIDIA, where the file doesn't exist but the card is discrete).
pub fn populate_vram_info(gpus: &mut [GpuInfo], drm_root: &Path) {
    let Ok(entries) = fs::read_dir(drm_root) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy().to_string();
        // Match only the cardN top-level entries (without a "-connector" suffix).
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let dev_path = entry.path().join("device");
        // Match by PCI BDF: `device` symlinks to /sys/devices/pci.../<bdf>/drm/cardN.
        let bdf = fs::read_link(&dev_path)
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        let Some(bdf) = bdf else { continue };
        let total = fs::read_to_string(dev_path.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok());
        for gpu in gpus.iter_mut() {
            if gpu.pci_id.as_deref().map(|s| s.ends_with(&bdf)).unwrap_or(false) {
                match total {
                    Some(0) | None => {
                        // amdgpu/i915 with no/zero dedicated VRAM = shared.
                        // For NVIDIA, mem_info_vram_total is absent — we can't tell, leave None.
                        if dev_path.join("mem_info_vram_total").exists() {
                            gpu.vram_dynamic = Some(true);
                        }
                    }
                    Some(n) => {
                        gpu.vram_dynamic = Some(false);
                        gpu.vram_bytes = Some(n);
                    }
                }
            }
        }
    }
}

pub fn probe_via_lspci_and_drm() -> Result<Vec<GpuInfo>> {
    use crate::cmd;
    let mut gpus = match cmd::run_optional("lspci", &["-mmnnv"])? {
        Some(output) => parse_lspci(&output),
        None => Vec::new(),
    };
    let drm = Path::new("/sys/class/drm");
    attach_edids(&mut gpus, drm);
    populate_vram_info(&mut gpus, drm);
    Ok(gpus)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lspci_gpu_block() {
        let text = "\
Slot:\t01:00.0
Class:\tVGA compatible controller [0300]
Vendor:\tAdvanced Micro Devices, Inc. [AMD/ATI] [1002]
Device:\tNavi 33 [Radeon RX 7600] [7480]
Driver:\tamdgpu
ProgIf:\t00

Slot:\t02:00.0
Class:\tNon-Volatile memory controller [0108]
Vendor:\tSamsung Electronics [144d]
Device:\tNVMe SSD Controller [a808]
Driver:\tnvme
";
        let gpus = parse_lspci(text);
        assert_eq!(gpus.len(), 1);
        assert!(gpus[0].vendor.as_deref().unwrap().contains("Advanced Micro Devices"));
        assert!(gpus[0].model.as_deref().unwrap().contains("Radeon RX 7600"));
        assert_eq!(gpus[0].driver.as_deref(), Some("amdgpu"));
        assert_eq!(gpus[0].pci_id.as_deref(), Some("01:00.0"));
    }

    #[test]
    fn parses_minimal_edid_header_and_manufacturer() {
        // Construct a minimal EDID for "DEL" (Dell) with native 1920x1080.
        let mut edid = vec![0u8; 128];
        edid[..8].copy_from_slice(&[0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00]);
        // DEL = D=4, E=5, L=12. ((4)<<10) | ((5)<<5) | 12  = 0x10AC
        edid[8] = 0x10;
        edid[9] = 0xAC;
        edid[17] = 33; // 1990 + 33 = 2023
                       // Detailed timing block: h_active=1920, v_active=1080.
        edid[56] = (1920 & 0xFF) as u8;
        edid[58] = (((1920 >> 8) & 0x0F) << 4) as u8;
        edid[59] = (1080 & 0xFF) as u8;
        edid[61] = (((1080 >> 8) & 0x0F) << 4) as u8;

        let info = parse_edid(&edid).unwrap();
        assert_eq!(info.manufacturer.as_deref(), Some("DEL"));
        assert_eq!(info.year, Some(2023));
        assert_eq!(info.native_resolution, Some((1920, 1080)));
    }

    #[test]
    fn edid_too_short_returns_none() {
        assert!(parse_edid(&[0u8; 8]).is_none());
    }

    #[test]
    fn parses_subsystem_id_from_lspci() {
        let text = "\
Slot:\t04:00.0
Class:\tVGA compatible controller [0300]
Vendor:\tAdvanced Micro Devices, Inc. [AMD/ATI] [1002]
Device:\tRadeon 890M [aa01]
SVendor:\tHewlett-Packard Company [103c]
SDevice:\tDevice [8d08]
Driver:\tamdgpu
";
        let gpus = parse_lspci(text);
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].subsystem_id.as_deref(), Some("103c:8d08"));
    }

    #[test]
    fn enumerate_displays_walks_drm_root() {
        use std::fs;
        use tempfile::TempDir;
        let dir = TempDir::new().unwrap();

        // card0 (the parent card; should be ignored by display enumeration).
        fs::create_dir_all(dir.path().join("card0")).unwrap();

        // Connected eDP-1 panel with EDID + a current mode.
        let edp = dir.path().join("card0-eDP-1");
        fs::create_dir_all(&edp).unwrap();
        fs::write(edp.join("status"), "connected\n").unwrap();
        fs::write(edp.join("modes"), "2880x1800\n1920x1200\n").unwrap();
        let mut edid = vec![0u8; 128];
        edid[..8].copy_from_slice(&[0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00]);
        edid[8] = 0x10;
        edid[9] = 0xAC;
        edid[17] = 33;
        edid[56] = (2880u32 & 0xFF) as u8;
        edid[58] = (((2880u32 >> 8) & 0x0F) << 4) as u8;
        edid[59] = (1800u32 & 0xFF) as u8;
        edid[61] = (((1800u32 >> 8) & 0x0F) << 4) as u8;
        fs::write(edp.join("edid"), &edid).unwrap();

        // Disconnected HDMI port (must not appear).
        let hdmi = dir.path().join("card0-HDMI-A-1");
        fs::create_dir_all(&hdmi).unwrap();
        fs::write(hdmi.join("status"), "disconnected\n").unwrap();

        let displays = enumerate_displays(dir.path());
        assert_eq!(displays.len(), 1);
        assert_eq!(displays[0].connector, "eDP-1");
        assert!(displays[0].builtin);
        assert_eq!(displays[0].native_resolution, Some((2880, 1800)));
        assert_eq!(displays[0].current_resolution, Some((2880, 1800)));
        assert_eq!(displays[0].manufacturer.as_deref(), Some("DEL"));
    }

    #[test]
    fn builtin_connector_detection() {
        assert!(super::is_builtin_connector("eDP-1"));
        assert!(super::is_builtin_connector("LVDS-1"));
        assert!(super::is_builtin_connector("DSI-1"));
        assert!(!super::is_builtin_connector("HDMI-A-1"));
        assert!(!super::is_builtin_connector("DP-3"));
    }
}
