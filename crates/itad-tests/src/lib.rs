//! itad-tests: auto-test framework + concrete checks.
//!
//! The split: `AutoTest`s run without technician interaction and are orchestrated
//! by the bounded thread pool here. Interactive tests are a separate enum
//! (`InteractiveTest`) that the TUI knows how to render; they don't share the
//! parallel runner because their pacing is human, not CPU-bound.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod auto;
pub mod interactive;
pub mod runner;

pub use auto::{
    AutoTest, BatteryHealthTest, NetworkLinkTest, NvmeHealthTest, RamQuickTest, SmartSummaryTest,
    StorageSurfaceTest, default_auto_suite,
};
pub use interactive::{InteractiveOutcome, InteractiveTest, default_interactive_suite};
pub use runner::{run_auto_suite, RunnerConfig};
