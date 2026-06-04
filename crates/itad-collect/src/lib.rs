//! itad-collect: hardware probes (trait-per-domain) with a Linux backend.
//!
//! Each domain is exposed as a trait so the eventual ARM port (or a mock
//! backend for tests) adds a second implementation without touching call
//! sites. Parsing is pure and unit-tested against captured fixtures; the
//! "fetch" side reads /sys, /proc, or shells out to vendor CLIs.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod cmd;
pub mod traits;

pub mod audio;
pub mod baseboard;
pub mod bluetooth;
pub mod camera;
pub mod chassis;
pub mod cpu;
pub mod disk;
pub mod fw;
pub mod gpu;
pub mod mem;
pub mod net;
pub mod power;
pub mod sensors;
pub mod usb;

pub mod linux;

pub use linux::LinuxProbes;
pub use traits::{
    AudioProbe, BaseboardProbe, BluetoothProbe, CameraProbe, ChassisProbe, CpuProbe, DiskProbe,
    DisplayProbe, FwProbe, GpuProbe, MemProbe, NetProbe, PowerProbe, Probes, SensorProbe, UsbProbe,
};

/// Aggregate every probe into an `Inventory`. Each probe's failure is logged but
/// does not abort the others — partial inventory is more useful than no inventory
/// when one weird piece of hardware misbehaves.
pub fn collect_inventory<P: Probes>(probes: &P) -> itad_core::Inventory {
    use tracing::warn;

    let cpu = probes.probe_cpu().map_err(|e| warn!("cpu probe failed: {e}")).ok();
    let memory = probes.probe_mem().map_err(|e| warn!("mem probe failed: {e}")).ok();
    let storage = probes
        .probe_disks()
        .map_err(|e| warn!("disk probe failed: {e}"))
        .unwrap_or_default();
    let gpu = probes
        .probe_gpus()
        .map_err(|e| warn!("gpu probe failed: {e}"))
        .unwrap_or_default();
    let displays = probes
        .probe_displays()
        .map_err(|e| warn!("display probe failed: {e}"))
        .unwrap_or_default();
    let network = probes
        .probe_net()
        .map_err(|e| warn!("net probe failed: {e}"))
        .unwrap_or_default();
    let firmware = probes
        .probe_fw()
        .map_err(|e| warn!("firmware probe failed: {e}"))
        .ok();
    let baseboard = probes
        .probe_baseboard()
        .map_err(|e| warn!("baseboard probe failed: {e}"))
        .ok()
        .flatten();
    let power = probes
        .probe_power()
        .map_err(|e| warn!("power probe failed: {e}"))
        .ok();
    let sensors = probes
        .probe_sensors()
        .map_err(|e| warn!("sensor probe failed: {e}"))
        .ok();
    let chassis = probes
        .probe_chassis()
        .map_err(|e| warn!("chassis probe failed: {e}"))
        .ok()
        .flatten();
    let audio = probes
        .probe_audio()
        .map_err(|e| warn!("audio probe failed: {e}"))
        .unwrap_or_default();
    let usb_controllers = probes
        .probe_usb_controllers()
        .map_err(|e| warn!("usb probe failed: {e}"))
        .unwrap_or_default();
    let cameras = probes
        .probe_cameras()
        .map_err(|e| warn!("camera probe failed: {e}"))
        .unwrap_or_default();
    let bluetooth = probes
        .probe_bluetooth()
        .map_err(|e| warn!("bluetooth probe failed: {e}"))
        .ok()
        .flatten();

    itad_core::Inventory {
        cpu,
        memory,
        storage,
        gpu,
        displays,
        network,
        firmware,
        baseboard,
        power,
        sensors,
        chassis,
        audio,
        usb_controllers,
        cameras,
        bluetooth,
    }
}
