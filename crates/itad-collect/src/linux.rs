//! Linux backend — composes all probes into a single struct that implements every
//! `*Probe` trait. The ARM port will likely be a sibling module that shares most of
//! the /sys-based code and only differs where hardware access does (e.g. SMBIOS
//! is reachable via different paths on some platforms).

use std::path::Path;

use anyhow::Result;
use itad_core::{
    AudioDevice, BaseboardInfo, BluetoothAdapter, CameraInfo, ChassisInfo, CpuInfo, DiskInfo,
    DisplayInfo, FirmwareInfo, GpuInfo, MemInfo, NetIface, PowerInfo, SensorInfo, UsbController,
};

use crate::traits::*;

/// Default Linux backend. Stateless; trait methods do all the work.
#[derive(Debug, Default, Clone, Copy)]
pub struct LinuxProbes;

impl CpuProbe for LinuxProbes {
    fn probe_cpu(&self) -> Result<CpuInfo> {
        crate::cpu::probe_full()
    }
}

impl MemProbe for LinuxProbes {
    fn probe_mem(&self) -> Result<MemInfo> {
        // dmidecode requires root; try it optionally and fall back to /proc/meminfo only.
        let dmi = crate::cmd::run_optional("dmidecode", &["--type", "17"])
            .ok()
            .flatten();
        let meminfo = std::fs::read_to_string("/proc/meminfo")?;
        crate::mem::probe(&meminfo, dmi.as_deref())
    }
}

impl DiskProbe for LinuxProbes {
    fn probe_disks(&self) -> Result<Vec<DiskInfo>> {
        let mut disks = crate::disk::enumerate_disks()?;
        for d in &mut disks {
            crate::disk::augment_with_smart(d);
        }
        Ok(disks)
    }
}

impl GpuProbe for LinuxProbes {
    fn probe_gpus(&self) -> Result<Vec<GpuInfo>> {
        crate::gpu::probe_via_lspci_and_drm()
    }
}

impl NetProbe for LinuxProbes {
    fn probe_net(&self) -> Result<Vec<NetIface>> {
        crate::net::enumerate()
    }
}

impl FwProbe for LinuxProbes {
    fn probe_fw(&self) -> Result<FirmwareInfo> {
        crate::fw::probe_from_sys()
    }
}

impl PowerProbe for LinuxProbes {
    fn probe_power(&self) -> Result<PowerInfo> {
        crate::power::probe_from_sys()
    }
}

impl SensorProbe for LinuxProbes {
    fn probe_sensors(&self) -> Result<SensorInfo> {
        crate::sensors::probe_from_sys()
    }
}

impl ChassisProbe for LinuxProbes {
    fn probe_chassis(&self) -> Result<Option<ChassisInfo>> {
        crate::chassis::probe_from_sys()
    }
}

impl DisplayProbe for LinuxProbes {
    fn probe_displays(&self) -> Result<Vec<DisplayInfo>> {
        Ok(crate::gpu::enumerate_displays(Path::new("/sys/class/drm")))
    }
}

impl BaseboardProbe for LinuxProbes {
    fn probe_baseboard(&self) -> Result<Option<BaseboardInfo>> {
        crate::baseboard::probe_from_sys()
    }
}

impl AudioProbe for LinuxProbes {
    fn probe_audio(&self) -> Result<Vec<AudioDevice>> {
        crate::audio::probe_from_sys()
    }
}

impl UsbProbe for LinuxProbes {
    fn probe_usb_controllers(&self) -> Result<Vec<UsbController>> {
        crate::usb::probe_from_sys()
    }
}

impl CameraProbe for LinuxProbes {
    fn probe_cameras(&self) -> Result<Vec<CameraInfo>> {
        crate::camera::probe_from_sys()
    }
}

impl BluetoothProbe for LinuxProbes {
    fn probe_bluetooth(&self) -> Result<Option<BluetoothAdapter>> {
        crate::bluetooth::probe_from_sys()
    }
}

/// Auto-derive a canonical unit identifier from inventory + chassis. Picks the
/// highest-confidence source available, prefixing with the vendor name when known
/// so the ID is human-readable in result file listings.
pub fn derive_unit_id(
    chassis: Option<&ChassisInfo>,
    firmware: Option<&FirmwareInfo>,
    network: &[NetIface],
    storage: &[DiskInfo],
) -> itad_core::UnitId {
    use itad_core::{IdConfidence, IdKind, IdSource};

    let mut sources = Vec::new();

    if let Some(c) = chassis {
        if let Some(serial) = c.serial.clone() {
            sources.push(IdSource {
                kind: IdKind::BiosSerial,
                value: serial,
                confidence: IdConfidence::High,
            });
        }
    }
    // First permanent MAC (lowest-index ethernet preferred, then wifi).
    let mac_source = network
        .iter()
        .find(|n| n.kind == itad_core::NetKind::Ethernet && n.mac.is_some())
        .or_else(|| network.iter().find(|n| n.mac.is_some()))
        .and_then(|n| n.mac.clone())
        .map(|mac| IdSource {
            kind: IdKind::Mac,
            value: mac,
            confidence: IdConfidence::Medium,
        });
    if let Some(s) = mac_source {
        sources.push(s);
    }
    // First disk serial (last resort).
    if let Some(disk) = storage.iter().find(|d| d.serial.is_some()) {
        if let Some(serial) = disk.serial.clone() {
            sources.push(IdSource {
                kind: IdKind::DiskSerial,
                value: serial,
                confidence: IdConfidence::Low,
            });
        }
    }

    let canonical = build_canonical(chassis, &sources);
    let _ = firmware; // reserved for future fields (e.g. UUID from SMBIOS Type 1).

    itad_core::UnitId {
        canonical,
        sources,
        manually_overridden: false,
    }
}

fn build_canonical(
    chassis: Option<&ChassisInfo>,
    sources: &[itad_core::IdSource],
) -> String {
    let primary = sources
        .iter()
        .find(|s| matches!(s.confidence, itad_core::IdConfidence::High))
        .or_else(|| sources.iter().find(|s| matches!(s.confidence, itad_core::IdConfidence::Medium)))
        .or_else(|| sources.first());
    match (chassis.and_then(|c| c.vendor.as_deref()), primary) {
        (Some(vendor), Some(s)) => {
            let prefix = short_vendor(vendor);
            format!("{prefix}-{}", s.value)
        }
        (None, Some(s)) => s.value.clone(),
        _ => "UNIDENTIFIED".to_string(),
    }
}

fn short_vendor(v: &str) -> String {
    // First word, uppercased, alphanumerics only. "Dell Inc." -> "DELL".
    v.split_whitespace()
        .next()
        .unwrap_or("UNKNOWN")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use itad_core::{IdKind, NetKind};

    fn iface(name: &str, kind: NetKind, mac: &str) -> NetIface {
        NetIface {
            name: name.into(),
            mac: Some(mac.into()),
            kind,
            ..Default::default()
        }
    }

    #[test]
    fn derive_id_prefers_bios_serial() {
        let chassis = ChassisInfo {
            vendor: Some("Dell Inc.".into()),
            product: Some("OptiPlex 7050".into()),
            serial: Some("5DKL3Q2".into()),
            chassis_type: Some("Desktop".into()),
            ..Default::default()
        };
        let nets = vec![iface("eth0", NetKind::Ethernet, "aa:bb:cc:dd:ee:ff")];
        let id = derive_unit_id(Some(&chassis), None, &nets, &[]);
        assert_eq!(id.canonical, "DELL-5DKL3Q2");
        assert!(id.sources.iter().any(|s| s.kind == IdKind::BiosSerial));
        assert!(id.sources.iter().any(|s| s.kind == IdKind::Mac));
    }

    #[test]
    fn derive_id_falls_back_to_mac_when_no_serial() {
        let chassis = ChassisInfo {
            vendor: Some("HP".into()),
            ..Default::default()
        };
        let nets = vec![iface("wlan0", NetKind::Wifi, "11:22:33:44:55:66")];
        let id = derive_unit_id(Some(&chassis), None, &nets, &[]);
        assert_eq!(id.canonical, "HP-11:22:33:44:55:66");
    }

    #[test]
    fn unidentified_when_no_sources() {
        let id = derive_unit_id(None, None, &[], &[]);
        assert_eq!(id.canonical, "UNIDENTIFIED");
        assert!(id.sources.is_empty());
    }

    #[test]
    fn short_vendor_strips_punctuation() {
        assert_eq!(short_vendor("Dell Inc."), "DELL");
        assert_eq!(short_vendor("Hewlett-Packard"), "HEWLETTPACKARD");
        assert_eq!(short_vendor("LENOVO"), "LENOVO");
    }
}
