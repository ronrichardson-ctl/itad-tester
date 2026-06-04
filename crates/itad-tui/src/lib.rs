//! itad-tui: ratatui screens that drive the technician through one unit.
//!
//! The TUI is a finite state machine: each `Screen` reads input and produces
//! either a redraw or a transition. The orchestrator binary owns the actual
//! data (inventory, test results, config) and passes it through the `AppState`.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod app;
pub mod screens;
pub mod theme;
pub mod terminal;

pub use app::{AppState, NextAction, Screen};
pub use terminal::{run_app, TuiError};
