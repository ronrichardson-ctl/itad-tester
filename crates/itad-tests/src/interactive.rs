//! Interactive tests — descriptions of human-confirmed checks. The TUI renders
//! the appropriate widget and records the outcome. This crate just declares the
//! catalogue and the outcome -> TestResult conversion.

use chrono::{DateTime, Utc};
use itad_core::{Inventory, TestCategory, TestMode, TestResult, TestStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractiveTest {
    /// Press every key on the keyboard; passes when each labeled key has fired.
    Keyboard,
    /// Draw a path across the touchpad / pointer device.
    Touchpad,
    /// Show a live webcam preview, tech confirms image looks correct.
    Webcam,
    /// Record 3 seconds from the microphone, play it back, tech confirms.
    Microphone,
    /// Play L and R speaker test tones, tech confirms.
    Speakers,
    /// Cycle full-screen colour patterns; tech confirms no dead pixels / discolouration.
    Display,
}

impl InteractiveTest {
    pub fn name(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Touchpad => "touchpad",
            Self::Webcam => "webcam",
            Self::Microphone => "microphone",
            Self::Speakers => "speakers",
            Self::Display => "display",
        }
    }

    pub fn category(self) -> TestCategory {
        match self {
            Self::Keyboard | Self::Touchpad => TestCategory::Input,
            Self::Webcam => TestCategory::Camera,
            Self::Microphone | Self::Speakers => TestCategory::Audio,
            Self::Display => TestCategory::Display,
        }
    }

    /// Skip the test when no relevant hardware appears in the inventory. For now
    /// these are best-effort heuristics; the TUI can also let the technician
    /// force-include or force-skip.
    pub fn applicable(self, inv: &Inventory) -> bool {
        match self {
            Self::Webcam => has_v4l_device(inv),
            Self::Microphone | Self::Speakers => has_audio_device(inv),
            Self::Display => has_display(inv),
            Self::Keyboard | Self::Touchpad => true,
        }
    }
}

fn has_v4l_device(_inv: &Inventory) -> bool {
    // We don't yet record /dev/video* in inventory; defer to runtime check by the TUI.
    true
}

fn has_audio_device(_inv: &Inventory) -> bool {
    // Same as above — /sys/class/sound is checked by the TUI helper.
    true
}

fn has_display(inv: &Inventory) -> bool {
    !inv.gpu.is_empty()
}

pub fn default_interactive_suite() -> Vec<InteractiveTest> {
    vec![
        InteractiveTest::Display,
        InteractiveTest::Keyboard,
        InteractiveTest::Touchpad,
        InteractiveTest::Webcam,
        InteractiveTest::Microphone,
        InteractiveTest::Speakers,
    ]
}

/// What the TUI reports back for an interactive test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InteractiveOutcome {
    Pass,
    Fail { reason: String },
    Skipped { reason: String },
}

impl InteractiveOutcome {
    pub fn into_result(
        self,
        test: InteractiveTest,
        started_at: DateTime<Utc>,
        duration_ms: u64,
    ) -> TestResult {
        let (status, message): (TestStatus, Option<String>) = match self {
            Self::Pass => (TestStatus::Pass, None),
            Self::Fail { reason } => (TestStatus::Fail, Some(reason)),
            Self::Skipped { reason } => (TestStatus::Skipped, Some(reason)),
        };
        let details = message.map(|m| serde_json::json!({"technician_note": m}));
        TestResult {
            name: test.name().into(),
            category: test.category(),
            mode: TestMode::Interactive,
            started_at,
            duration_ms,
            status,
            details,
            issues: vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcome_converts_to_result() {
        let now = Utc::now();
        let r = InteractiveOutcome::Pass.into_result(InteractiveTest::Webcam, now, 1500);
        assert_eq!(r.status, TestStatus::Pass);
        assert_eq!(r.category, TestCategory::Camera);
        assert_eq!(r.mode, TestMode::Interactive);
        assert_eq!(r.name, "webcam");

        let r = InteractiveOutcome::Fail {
            reason: "image black".into(),
        }
        .into_result(InteractiveTest::Webcam, now, 4000);
        assert_eq!(r.status, TestStatus::Fail);
        assert!(r.details.is_some());
    }

    #[test]
    fn applicable_for_display_requires_gpu() {
        let mut inv = Inventory::default();
        assert!(!InteractiveTest::Display.applicable(&inv));
        inv.gpu.push(itad_core::GpuInfo::default());
        assert!(InteractiveTest::Display.applicable(&inv));
    }
}
