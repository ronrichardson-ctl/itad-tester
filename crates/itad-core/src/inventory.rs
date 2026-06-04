use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Inventory {
    pub cpu: Option<CpuInfo>,
    pub memory: Option<MemInfo>,
    #[serde(default)]
    pub storage: Vec<DiskInfo>,
    #[serde(default)]
    pub gpu: Vec<GpuInfo>,
    /// Per-output displays (built-in panel + any externals at probe time).
    /// Schema 1.1+. Older 1.0 documents have this implicit in the GPU's EDID.
    #[serde(default)]
    pub displays: Vec<DisplayInfo>,
    #[serde(default)]
    pub network: Vec<NetIface>,
    pub firmware: Option<FirmwareInfo>,
    /// Motherboard / baseboard info. Carries the SMBIOS Type 16 memory limits
    /// that determine RAM upgrade headroom — load-bearing for refurb grading.
    pub baseboard: Option<BaseboardInfo>,
    pub power: Option<PowerInfo>,
    pub sensors: Option<SensorInfo>,
    /// Vendor / model / chassis-type as reported by SMBIOS.
    pub chassis: Option<ChassisInfo>,
    /// Audio codecs / cards (HDA, USB, ACP, etc.). Schema 1.1+.
    #[serde(default)]
    pub audio: Vec<AudioDevice>,
    /// USB host controllers (xHCI / USB4 root routers). Schema 1.1+.
    #[serde(default)]
    pub usb_controllers: Vec<UsbController>,
    /// Webcams / v4l2 capture devices. Schema 1.1+.
    #[serde(default)]
    pub cameras: Vec<CameraInfo>,
    /// Bluetooth adapter, if present. Schema 1.1+.
    pub bluetooth: Option<BluetoothAdapter>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChassisInfo {
    pub vendor: Option<String>,
    pub product: Option<String>,
    pub version: Option<String>,
    pub serial: Option<String>,
    /// SMBIOS chassis-type string (e.g. "Laptop", "Desktop", "Server").
    pub chassis_type: Option<String>,
    /// Owner-applied asset tag (SMBIOS Type 3).
    #[serde(default)]
    pub asset_tag: Option<String>,
    /// OEM SKU / configuration code (e.g. Dell express service code, HP product code).
    #[serde(default)]
    pub sku: Option<String>,
}

/// SMBIOS Type 2 (Base Board) + Type 16 (Physical Memory Array). Critical for
/// refurb decisions because `mem_max_bytes` + `mem_slots` answer "how much
/// RAM can this unit take?" without opening the chassis.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseboardInfo {
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub version: Option<String>,
    pub serial: Option<String>,
    pub asset_tag: Option<String>,
    /// Maximum total RAM the board accepts (SMBIOS Type 16 Maximum Capacity).
    pub mem_max_bytes: Option<u64>,
    /// Total memory slots, populated + empty (SMBIOS Type 16 Number of Devices).
    pub mem_slots: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CpuInfo {
    pub vendor: String,
    pub model: String,
    pub physical_cores: u32,
    pub logical_cores: u32,
    pub max_clock_mhz: Option<u32>,
    /// Minimum clock from cpufreq (idle floor). Schema 1.1+.
    #[serde(default)]
    pub min_clock_mhz: Option<u32>,
    pub microcode: Option<String>,
    pub flags: Vec<String>,
    pub virtualization: Option<bool>,
    /// CPUID family / model / stepping. Schema 1.1+. Useful for matching
    /// microcode revisions and errata.
    #[serde(default)]
    pub family: Option<u32>,
    #[serde(default)]
    pub model_id: Option<u32>,
    #[serde(default)]
    pub stepping: Option<u32>,
    /// Physical socket designation (e.g. "AM5", "LGA1700"). Schema 1.1+.
    #[serde(default)]
    pub socket: Option<String>,
    /// Hybrid-core split (Intel P+E, AMD Zen+Zen-c). Schema 1.1+.
    /// `None` means the kernel doesn't expose a split — treat as homogeneous.
    #[serde(default)]
    pub performance_cores: Option<u32>,
    #[serde(default)]
    pub efficiency_cores: Option<u32>,
    /// Cache sizes from sysfs. Schema 1.1+.
    #[serde(default)]
    pub cache: Option<CpuCache>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuCache {
    pub l1d_bytes: Option<u64>,
    pub l1i_bytes: Option<u64>,
    pub l2_bytes: Option<u64>,
    pub l3_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemInfo {
    pub total_bytes: u64,
    pub modules: Vec<MemModule>,
    pub ecc_capable: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemModule {
    pub slot: String,
    pub size_bytes: Option<u64>,
    pub speed_mts: Option<u32>,
    pub manufacturer: Option<String>,
    pub part_number: Option<String>,
    pub serial: Option<String>,
    pub form_factor: Option<String>,
    /// Memory technology (e.g. "DDR4", "DDR5", "LPDDR5"). Schema 1.1+.
    /// SMBIOS Type 17 "Type" field. Distinct from `form_factor` which is
    /// physical shape ("DIMM", "SODIMM").
    #[serde(default)]
    pub memory_type: Option<String>,
    /// True if SMBIOS reports the slot as populated.
    pub populated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskInfo {
    /// Linux device node ("/dev/sda", "/dev/nvme0n1").
    pub device: String,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub firmware: Option<String>,
    pub size_bytes: Option<u64>,
    pub bus: Option<DiskBus>,
    pub rotational: Option<bool>,
    pub smart_supported: Option<bool>,
    pub smart_passed: Option<bool>,
    /// Raw key/value SMART attributes — formats vary by tool/version, kept as strings.
    #[serde(default)]
    pub smart_attributes: Vec<SmartAttribute>,
    /// Current drive temperature. For NVMe this duplicates `nvme_health.temperature_celsius`;
    /// for SATA SSDs / HDDs it's promoted from SMART attribute 194. Schema 1.1+.
    #[serde(default)]
    pub temperature_celsius: Option<i32>,
    /// NVMe health log, present only on NVMe devices.
    pub nvme_health: Option<NvmeHealth>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiskBus {
    Sata,
    Nvme,
    Usb,
    Sas,
    Mmc,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartAttribute {
    pub id: u32,
    pub name: String,
    pub value: String,
    pub worst: Option<String>,
    pub threshold: Option<String>,
    pub raw: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NvmeHealth {
    pub critical_warning: u32,
    pub temperature_celsius: Option<i32>,
    pub available_spare_pct: Option<u8>,
    pub available_spare_threshold_pct: Option<u8>,
    pub percentage_used: Option<u8>,
    pub power_on_hours: Option<u64>,
    pub unsafe_shutdowns: Option<u64>,
    pub media_errors: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuInfo {
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub pci_id: Option<String>,
    pub driver: Option<String>,
    pub vram_bytes: Option<u64>,
    /// True if VRAM is shared with system memory (iGPU). Schema 1.1+.
    #[serde(default)]
    pub vram_dynamic: Option<bool>,
    /// PCI subsystem vendor:device (e.g. "8D08103C" = HP-specific binding). Schema 1.1+.
    #[serde(default)]
    pub subsystem_id: Option<String>,
    /// First connected display's EDID. Retained from schema 1.0; consumers
    /// wanting full per-display detail should read `Inventory.displays`.
    pub edid: Option<EdidInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdidInfo {
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub year: Option<u16>,
    pub native_resolution: Option<(u32, u32)>,
}

/// Per-display record. One entry per connected DRM connector. Schema 1.1+.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayInfo {
    /// DRM connector name, e.g. "eDP-1", "HDMI-A-1", "DP-2".
    pub connector: String,
    /// True iff the connector type identifies a panel built into the chassis
    /// (eDP, LVDS, DSI). External monitors are false.
    pub builtin: bool,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub year: Option<u16>,
    pub native_resolution: Option<(u32, u32)>,
    /// Currently active mode, may differ from native (KMS hot-swap, scaling).
    pub current_resolution: Option<(u32, u32)>,
    pub refresh_hz: Option<u32>,
    /// Physical size of the panel surface, in millimetres.
    pub size_mm: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetIface {
    pub name: String,
    pub mac: Option<String>,
    pub kind: NetKind,
    pub speed_mbps: Option<u32>,
    pub link_up: Option<bool>,
    pub driver: Option<String>,
    pub vendor: Option<String>,
    pub model: Option<String>,
    /// True for bridges, veth, dummy, TAP, OVS — any iface backed by
    /// `/sys/devices/virtual/`. Schema 1.1+. Retained in inventory rather
    /// than filtered out so downstream sees the unit's full topology.
    #[serde(default)]
    pub is_virtual: bool,
    /// True for loopback. Schema 1.1+.
    #[serde(default)]
    pub internal: bool,
    /// MTU in bytes. Schema 1.1+.
    #[serde(default)]
    pub mtu: Option<u32>,
    /// "full" / "half" / unknown. Schema 1.1+. Only meaningful on ethernet.
    #[serde(default)]
    pub duplex: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NetKind {
    Ethernet,
    Wifi,
    Bluetooth,
    Cellular,
    #[default]
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirmwareInfo {
    pub vendor: Option<String>,
    pub version: Option<String>,
    pub release_date: Option<String>,
    pub uefi: bool,
    pub secure_boot: Option<bool>,
    pub tpm: Option<TpmInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TpmInfo {
    pub present: bool,
    pub version: Option<String>,
    pub manufacturer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerInfo {
    pub ac_present: Option<bool>,
    pub battery: Option<BatteryInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryInfo {
    pub present: bool,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub design_capacity_mwh: Option<u64>,
    pub full_capacity_mwh: Option<u64>,
    pub cycle_count: Option<u32>,
    /// Computed: full / design as a percentage (0-100), if both present.
    pub health_pct: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SensorInfo {
    pub thermal_zones: Vec<ThermalZone>,
    pub fans: Vec<FanReading>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThermalZone {
    pub name: String,
    pub temperature_c: f32,
    pub critical_c: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FanReading {
    pub name: String,
    pub rpm: u32,
}

/// One audio device (HDA codec, USB sound card, ACP block, etc.). Schema 1.1+.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDevice {
    /// Stable identifier — ALSA card id, USB serial, etc.
    pub id: Option<String>,
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub driver: Option<String>,
    pub kind: Option<AudioKind>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioKind {
    /// Intel HD Audio / Realtek HDA on the chipset bus.
    Hda,
    /// AMD Audio Co-Processor (ACP / DSP block).
    Acp,
    /// USB Audio Class device.
    Usb,
    /// Anything else.
    #[default]
    Other,
}

/// USB host controller (xHCI, USB4 root router). Schema 1.1+. The list lets
/// downstream answer "does this unit have USB4? how many USB-A ports?"
/// without enumerating every connected gadget.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbController {
    pub vendor: Option<String>,
    pub model: Option<String>,
    /// PCI BDF, e.g. "0000:04:00.3".
    pub pci_id: Option<String>,
    pub driver: Option<String>,
    /// "2.0" / "3.0" / "3.1" / "3.2" / "4.0" — best-effort from class code or
    /// the linked usb root hub's `version` file.
    pub usb_version: Option<String>,
    /// Number of downstream-facing ports this controller exposes.
    pub port_count: Option<u32>,
}

/// Webcam / v4l2 capture device. Schema 1.1+. Presence is what the interactive
/// `webcam` test needs to gate `applicable()` cleanly.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraInfo {
    /// Linux device node ("/dev/video0").
    pub device: String,
    pub name: Option<String>,
    pub driver: Option<String>,
}

/// Bluetooth radio. Schema 1.1+. We track presence and the controller's MAC;
/// paired devices are irrelevant on a freshly-booted live image.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothAdapter {
    pub name: Option<String>,
    /// BD_ADDR, lowercase colon-separated.
    pub address: Option<String>,
    pub manufacturer: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_inventory_round_trips() {
        let inv = Inventory::default();
        let json = serde_json::to_string(&inv).unwrap();
        let back: Inventory = serde_json::from_str(&json).unwrap();
        assert_eq!(inv, back);
    }

    #[test]
    fn populated_inventory_round_trips() {
        let inv = Inventory {
            cpu: Some(CpuInfo {
                vendor: "GenuineIntel".into(),
                model: "Pentium G4400".into(),
                physical_cores: 2,
                logical_cores: 2,
                max_clock_mhz: Some(3300),
                microcode: Some("0xf6".into()),
                flags: vec!["sse4_2".into(), "avx".into()],
                virtualization: Some(true),
                ..Default::default()
            }),
            memory: Some(MemInfo {
                total_bytes: 4 * 1024 * 1024 * 1024,
                modules: vec![MemModule {
                    slot: "DIMM A0".into(),
                    size_bytes: Some(4 * 1024 * 1024 * 1024),
                    speed_mts: Some(2133),
                    manufacturer: Some("Crucial".into()),
                    part_number: Some("CT4G4DFS8213.C8FN".into()),
                    serial: Some("E0123456".into()),
                    form_factor: Some("DIMM".into()),
                    memory_type: Some("DDR4".into()),
                    populated: true,
                }],
                ecc_capable: Some(false),
            }),
            ..Default::default()
        };
        let json = serde_json::to_string(&inv).unwrap();
        let back: Inventory = serde_json::from_str(&json).unwrap();
        assert_eq!(inv, back);
    }

    #[test]
    fn disk_bus_serializes_lowercase() {
        let json = serde_json::to_string(&DiskBus::Nvme).unwrap();
        assert_eq!(json, "\"nvme\"");
    }
}
