use anyhow::Result;
use itad_core::{
    AudioDevice, BaseboardInfo, BluetoothAdapter, CameraInfo, ChassisInfo, CpuInfo, DiskInfo,
    DisplayInfo, FirmwareInfo, GpuInfo, MemInfo, NetIface, PowerInfo, SensorInfo, UsbController,
};

pub trait CpuProbe {
    fn probe_cpu(&self) -> Result<CpuInfo>;
}

pub trait MemProbe {
    fn probe_mem(&self) -> Result<MemInfo>;
}

pub trait DiskProbe {
    fn probe_disks(&self) -> Result<Vec<DiskInfo>>;
}

pub trait GpuProbe {
    fn probe_gpus(&self) -> Result<Vec<GpuInfo>>;
}

pub trait DisplayProbe {
    fn probe_displays(&self) -> Result<Vec<DisplayInfo>>;
}

pub trait NetProbe {
    fn probe_net(&self) -> Result<Vec<NetIface>>;
}

pub trait FwProbe {
    fn probe_fw(&self) -> Result<FirmwareInfo>;
}

pub trait BaseboardProbe {
    fn probe_baseboard(&self) -> Result<Option<BaseboardInfo>>;
}

pub trait PowerProbe {
    fn probe_power(&self) -> Result<PowerInfo>;
}

pub trait SensorProbe {
    fn probe_sensors(&self) -> Result<SensorInfo>;
}

pub trait ChassisProbe {
    fn probe_chassis(&self) -> Result<Option<ChassisInfo>>;
}

pub trait AudioProbe {
    fn probe_audio(&self) -> Result<Vec<AudioDevice>>;
}

pub trait UsbProbe {
    fn probe_usb_controllers(&self) -> Result<Vec<UsbController>>;
}

pub trait CameraProbe {
    fn probe_cameras(&self) -> Result<Vec<CameraInfo>>;
}

pub trait BluetoothProbe {
    fn probe_bluetooth(&self) -> Result<Option<BluetoothAdapter>>;
}

/// Marker trait grouping every domain. The orchestrator depends on this rather
/// than the concrete `LinuxProbes` so an ARM backend or a test mock slots in.
pub trait Probes:
    CpuProbe
    + MemProbe
    + DiskProbe
    + GpuProbe
    + DisplayProbe
    + NetProbe
    + FwProbe
    + BaseboardProbe
    + PowerProbe
    + SensorProbe
    + ChassisProbe
    + AudioProbe
    + UsbProbe
    + CameraProbe
    + BluetoothProbe
    + Send
    + Sync
{
}

impl<T> Probes for T where
    T: CpuProbe
        + MemProbe
        + DiskProbe
        + GpuProbe
        + DisplayProbe
        + NetProbe
        + FwProbe
        + BaseboardProbe
        + PowerProbe
        + SensorProbe
        + ChassisProbe
        + AudioProbe
        + UsbProbe
        + CameraProbe
        + BluetoothProbe
        + Send
        + Sync
{
}
