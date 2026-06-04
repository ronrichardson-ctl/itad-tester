//! App state machine and screen routing. The app holds the data; each screen
//! is a stateless renderer + input handler that returns a `NextAction`.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;

use itad_core::{Inventory, ResultDocument, TestResult, UnitId, Verdict};
use itad_tests::InteractiveTest;

use crate::screens;

/// Tells the host where to go after a key press. The orchestrator does the
/// transitions; screens themselves are pure.
#[derive(Debug, Clone)]
pub enum NextAction {
    /// Stay on the current screen, re-render.
    Stay,
    /// Move to the next screen in the canonical flow.
    Advance,
    /// Go back one screen (used by the unit-ID confirm and review).
    Back,
    /// Quit the app immediately (technician chose Power off / Reboot).
    Quit(ExitReason),
    /// Interactive test completed with the given outcome — the host appends
    /// it to results and moves on.
    InteractiveOutcome(itad_tests::InteractiveOutcome),
    /// Submit results (called from the review screen).
    Submit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitReason {
    NextUnit,
    PowerOff,
    Reboot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    UnitId,
    AutoProgress,
    Interactive(InteractiveTest),
    Review,
    Submit,
    Done(ExitReason),
}

#[derive(Debug)]
pub struct AppState {
    pub screen: Screen,
    pub inventory: Inventory,
    pub unit_id: UnitId,
    /// Tests completed so far. Updated by the host as auto+interactive tests finish.
    pub tests: Vec<TestResult>,
    /// Progress hint for the auto-test screen: (completed, total).
    pub auto_progress: (usize, usize),
    /// Submit outcome (filled in after the user advances from Review).
    pub submit_summary: Option<SubmitSummary>,
    /// Configured interactive suite.
    pub interactive_queue: Vec<InteractiveTest>,
    /// Current cursor index into `interactive_queue` (only meaningful while
    /// the current screen is `Interactive`).
    pub interactive_index: usize,
    /// Editable buffer for the unit-ID override on the UnitId screen.
    pub unit_id_edit_buffer: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SubmitSummary {
    pub verdict: Verdict,
    pub local_path: String,
    pub remote_status: Result<(), String>,
}

impl AppState {
    pub fn new(inventory: Inventory, unit_id: UnitId, interactive: Vec<InteractiveTest>) -> Self {
        Self {
            screen: Screen::Welcome,
            inventory,
            unit_id,
            tests: vec![],
            auto_progress: (0, 0),
            submit_summary: None,
            interactive_queue: interactive,
            interactive_index: 0,
            unit_id_edit_buffer: None,
        }
    }

    pub fn render(&self, f: &mut Frame) {
        match self.screen {
            Screen::Welcome => screens::welcome::render(f, self),
            Screen::UnitId => screens::unit_id::render(f, self),
            Screen::AutoProgress => screens::progress::render(f, self),
            Screen::Interactive(test) => screens::interactive::render(f, self, test),
            Screen::Review => screens::review::render(f, self),
            Screen::Submit => screens::submit::render(f, self),
            Screen::Done(reason) => screens::done::render(f, self, reason),
        }
    }

    pub fn on_key(&mut self, key: KeyEvent) -> NextAction {
        match self.screen {
            Screen::Welcome => screens::welcome::on_key(self, key),
            Screen::UnitId => screens::unit_id::on_key(self, key),
            Screen::AutoProgress => screens::progress::on_key(self, key),
            Screen::Interactive(test) => screens::interactive::on_key(self, key, test),
            Screen::Review => screens::review::on_key(self, key),
            Screen::Submit => screens::submit::on_key(self, key),
            Screen::Done(_) => match key.code {
                KeyCode::Enter | KeyCode::Esc => NextAction::Quit(ExitReason::PowerOff),
                _ => NextAction::Stay,
            },
        }
    }

    pub fn result_document(&self, verdict: Verdict) -> ResultDocument {
        use chrono::Utc;
        use itad_core::{AgentMeta, ResultDocument, SchemaVersion};
        use uuid::Uuid;
        let now = Utc::now();
        ResultDocument {
            schema_version: SchemaVersion::default(),
            run_uuid: Uuid::new_v4(),
            agent: AgentMeta::current(),
            technician: None,
            started_at: now,
            finished_at: now,
            unit_id: self.unit_id.clone(),
            inventory: self.inventory.clone(),
            tests: self.tests.clone(),
            issues: itad_core::ResultDocument::aggregate_issues(&self.tests),
            verdict,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use itad_core::UnitId;

    #[test]
    fn fresh_state_is_on_welcome() {
        let s = AppState::new(Inventory::default(), UnitId::manual("X"), vec![]);
        assert_eq!(s.screen, Screen::Welcome);
        assert!(s.tests.is_empty());
    }
}
