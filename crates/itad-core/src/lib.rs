//! itad-core: shared types and the versioned result schema.
//!
//! Pure data + serde, no I/O. The shape defined here is the canonical
//! wire/disk format consumed by downstream importers — bump the schema
//! version for any backward-incompatible change.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod error;
pub mod id;
pub mod inventory;
pub mod issue;
pub mod result;
pub mod test;

pub use error::{CoreError, Result};
pub use id::{IdConfidence, IdKind, IdSource, UnitId};
pub use inventory::{
    AudioDevice, AudioKind, BaseboardInfo, BatteryInfo, BluetoothAdapter, CameraInfo, ChassisInfo,
    CpuCache, CpuInfo, DiskBus, DiskInfo, DisplayInfo, EdidInfo, FanReading, FirmwareInfo, GpuInfo,
    Inventory, MemInfo, MemModule, NetIface, NetKind, NvmeHealth, PowerInfo, SensorInfo,
    SmartAttribute, ThermalZone, TpmInfo, UsbController,
};
pub use issue::{Issue, IssueCode, Severity};
pub use result::{AgentMeta, ResultDocument, SchemaVersion, Verdict, SCHEMA_VERSION};
pub use test::{TestCategory, TestMode, TestResult, TestStatus};
