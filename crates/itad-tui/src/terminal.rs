//! Crossterm wrapper that handles enter/leave-raw-mode, the event loop, and
//! draws the current screen. Built thin so the orchestrator can mock the input
//! source for tests if needed.

use std::io;
use std::time::Duration;

use crossterm::event::{self, Event};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use thiserror::Error;

use crate::app::{AppState, NextAction};

#[derive(Debug, Error)]
pub enum TuiError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

/// Run the TUI loop. `tick` is called between input polls so the host can pump
/// auto-test progress into `AppState`. The closure returns `false` to stop
/// the loop voluntarily (e.g. after a Quit action).
pub fn run_app<F>(state: &mut AppState, mut tick: F) -> Result<NextAction, TuiError>
where
    F: FnMut(&mut AppState),
{
    let mut stdout = io::stdout();
    enable_raw_mode()?;
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = (|| -> Result<NextAction, TuiError> {
        loop {
            tick(state);
            terminal.draw(|f| state.render(f))?;
            if event::poll(Duration::from_millis(80))? {
                if let Event::Key(key) = event::read()? {
                    if key.kind != crossterm::event::KeyEventKind::Press {
                        continue;
                    }
                    let action = state.on_key(key);
                    if let NextAction::Quit(_) = action {
                        return Ok(action);
                    }
                    // Submit, Advance, Back, InteractiveOutcome all surface to the
                    // host so it can mutate the screen/state — we hand back the
                    // event when it's non-trivial.
                    if !matches!(action, NextAction::Stay) {
                        return Ok(action);
                    }
                }
            }
        }
    })();

    let mut stdout = io::stdout();
    let _ = execute!(stdout, LeaveAlternateScreen);
    let _ = disable_raw_mode();
    result
}
