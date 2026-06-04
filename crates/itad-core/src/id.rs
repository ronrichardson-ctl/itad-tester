use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdKind {
    /// BIOS / SMBIOS system serial.
    BiosSerial,
    /// SMBIOS system UUID.
    SystemUuid,
    /// SMBIOS baseboard / motherboard serial.
    MbSerial,
    /// First permanent MAC address (lowest-index non-virtual NIC).
    Mac,
    /// Disk serial (if no other ID is available).
    DiskSerial,
    /// Manually entered by the technician.
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IdConfidence {
    /// Stable, vendor-blessed identifier (BIOS serial, system UUID).
    High,
    /// Stable but not guaranteed unique (MAC, MB serial).
    Medium,
    /// Last-resort identifier (disk serial, manual).
    Low,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdSource {
    pub kind: IdKind,
    pub value: String,
    pub confidence: IdConfidence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitId {
    /// Canonical identifier used by downstream systems. Pick the highest-confidence
    /// source available, with a prefix from the chassis vendor if known.
    pub canonical: String,
    /// All identifiers detected, in the order they were probed.
    pub sources: Vec<IdSource>,
    /// True if the technician overrode the canonical value via the TUI.
    pub manually_overridden: bool,
}

impl UnitId {
    pub fn from_sources(canonical: impl Into<String>, sources: Vec<IdSource>) -> Self {
        Self {
            canonical: canonical.into(),
            sources,
            manually_overridden: false,
        }
    }

    pub fn manual(value: impl Into<String>) -> Self {
        let v = value.into();
        Self {
            canonical: v.clone(),
            sources: vec![IdSource {
                kind: IdKind::Manual,
                value: v,
                confidence: IdConfidence::Low,
            }],
            manually_overridden: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_id_marks_override() {
        let id = UnitId::manual("ASSET-1234");
        assert!(id.manually_overridden);
        assert_eq!(id.canonical, "ASSET-1234");
        assert_eq!(id.sources.len(), 1);
        assert_eq!(id.sources[0].kind, IdKind::Manual);
    }

    #[test]
    fn from_sources_does_not_mark_override() {
        let sources = vec![IdSource {
            kind: IdKind::BiosSerial,
            value: "5DKL3Q2".into(),
            confidence: IdConfidence::High,
        }];
        let id = UnitId::from_sources("DELL-5DKL3Q2", sources);
        assert!(!id.manually_overridden);
        assert_eq!(id.canonical, "DELL-5DKL3Q2");
    }

    #[test]
    fn id_kind_round_trips() {
        for kind in [
            IdKind::BiosSerial,
            IdKind::SystemUuid,
            IdKind::MbSerial,
            IdKind::Mac,
            IdKind::DiskSerial,
            IdKind::Manual,
        ] {
            let json = serde_json::to_string(&kind).unwrap();
            let back: IdKind = serde_json::from_str(&json).unwrap();
            assert_eq!(kind, back);
        }
    }
}
