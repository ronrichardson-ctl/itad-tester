//! Main orchestrator. Boots the agent, collects inventory, runs auto tests,
//! walks the technician through interactive tests, writes results.
//!
//! Supports a `--inventory-only` mode that probes hardware and emits the
//! inventory JSON on stdout — useful for smoke tests and for the offline
//! importer to verify the same probe code that runs on the ISO.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;

use anyhow::Result;
use chrono::Utc;
use clap::Parser;
use itad_collect::{collect_inventory, LinuxProbes};
use itad_core::{AgentMeta, Inventory, ResultDocument, SchemaVersion, TestResult};
use itad_sink::{submit, Config, SubmitOutcome};
use itad_tests::{
    default_auto_suite, default_interactive_suite, run_auto_suite, AutoTest, InteractiveTest,
    RunnerConfig,
};
use itad_tui::app::{AppState, ExitReason, NextAction, Screen, SubmitSummary};
use itad_tui::run_app;
use tracing::{info, warn};
use uuid::Uuid;

#[derive(Debug, Parser)]
#[command(name = "itad-tester", version, about)]
struct Cli {
    /// Probe hardware and emit the inventory JSON to stdout; do not start the TUI.
    #[arg(long)]
    inventory_only: bool,

    /// Path to config.json (defaults to /run/itad/config/config.json on the ISO,
    /// or ./ITAD-DATA/config/config.json during development).
    #[arg(long, env = "ITAD_CONFIG")]
    config: Option<PathBuf>,

    /// Directory to write result JSON. Defaults to ./ITAD-DATA/results/ for dev.
    #[arg(long, env = "ITAD_RESULTS_DIR")]
    results_dir: Option<PathBuf>,
}

fn main() -> ExitCode {
    init_tracing();
    let args = Cli::parse();
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("itad-tester: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn run(args: Cli) -> Result<()> {
    let started_at = Utc::now();
    let inventory = collect_inventory(&LinuxProbes);
    info!("inventory probed");

    if args.inventory_only {
        let json = serde_json::to_string_pretty(&inventory)?;
        println!("{json}");
        return Ok(());
    }

    let config = load_config(args.config.as_deref());
    if let Some(wifi) = config
        .as_ref()
        .and_then(|c| c.network.as_ref())
        .and_then(|n| n.wifi.as_ref())
    {
        match itad_sink::bring_up_wifi(wifi) {
            Ok(()) => info!("WiFi associated"),
            Err(e) => warn!("WiFi bring-up failed: {e} (continuing — USB-only if no other link)"),
        }
    }
    let results_dir = resolve_results_dir(args.results_dir.as_deref());

    let unit_id = itad_collect::linux::derive_unit_id(
        inventory.chassis.as_ref(),
        inventory.firmware.as_ref(),
        &inventory.network,
        &inventory.storage,
    );

    // Build the auto suite and pre-compute its size so the TUI can render progress.
    let auto_suite = default_auto_suite();
    let suite_len = auto_suite.len();
    let interactive_suite: Vec<InteractiveTest> = default_interactive_suite()
        .into_iter()
        .filter(|t| t.applicable(&inventory))
        .collect();

    let mut app = AppState::new(inventory.clone(), unit_id, interactive_suite);
    app.auto_progress = (0, suite_len);

    // Kick off auto tests in the background once the user advances past welcome.
    let pending = Arc::new(Mutex::new(PendingAuto::Idle));

    loop {
        let action = run_one_screen(&mut app, &pending, &auto_suite, &inventory)?;
        match action {
            NextAction::Quit(reason) => {
                info!("user quit on screen {:?}: {reason:?}", app.screen);
                if reason != ExitReason::PowerOff {
                    eprintln!("(would reboot or move to next unit — main loop is single-unit for v1)");
                }
                break;
            }
            NextAction::Advance => {
                advance_screen(&mut app, &pending, &auto_suite);
            }
            NextAction::Back => {
                back_screen(&mut app);
            }
            NextAction::InteractiveOutcome(outcome) => {
                let test = match app.screen {
                    Screen::Interactive(t) => t,
                    _ => unreachable!("InteractiveOutcome from non-interactive screen"),
                };
                let result = outcome.into_result(test, started_at, 0);
                app.tests.push(result);
                app.interactive_index += 1;
                if app.interactive_index >= app.interactive_queue.len() {
                    app.screen = Screen::Review;
                } else {
                    app.screen = Screen::Interactive(app.interactive_queue[app.interactive_index]);
                }
            }
            NextAction::Submit => {
                let doc = build_document(&app, started_at);
                app.submit_summary = Some(do_submit(&doc, &results_dir, config.as_ref()));
                app.screen = Screen::Submit;
            }
            NextAction::Stay => {}
        }
    }
    Ok(())
}

/// Holds a possibly-running auto-test job and its completion channel.
enum PendingAuto {
    Idle,
    Running { rx: mpsc::Receiver<Vec<TestResult>> },
    Complete,
}

fn run_one_screen(
    app: &mut AppState,
    pending: &Arc<Mutex<PendingAuto>>,
    suite: &[Box<dyn AutoTest>],
    _inv: &Inventory,
) -> Result<NextAction> {
    let pending = pending.clone();
    let suite_len = suite.len();
    run_app(app, move |state| {
        // Pump auto-test progress into the state.
        let mut guard = pending.lock().expect("auto-test mutex poisoned");
        if let PendingAuto::Running { rx } = &*guard {
            if let Ok(results) = rx.try_recv() {
                state.tests.extend(results);
                state.auto_progress = (suite_len, suite_len);
                *guard = PendingAuto::Complete;
            }
        }
    })
    .map_err(|e| anyhow::anyhow!("tui error: {e}"))
}

fn advance_screen(
    app: &mut AppState,
    pending: &Arc<Mutex<PendingAuto>>,
    suite: &[Box<dyn AutoTest>],
) {
    match app.screen {
        Screen::Welcome => app.screen = Screen::UnitId,
        Screen::UnitId => {
            app.screen = Screen::AutoProgress;
            start_auto_suite(app, pending, suite);
        }
        Screen::AutoProgress => {
            if let Some(first) = app.interactive_queue.first() {
                app.interactive_index = 0;
                app.screen = Screen::Interactive(*first);
            } else {
                app.screen = Screen::Review;
            }
        }
        Screen::Review => {
            // Advance from review is the same as Submit (Enter).
        }
        Screen::Submit | Screen::Done(_) | Screen::Interactive(_) => {}
    }
}

fn back_screen(app: &mut AppState) {
    app.screen = match app.screen {
        Screen::Review => {
            if let Some(prev) = app.interactive_queue.last() {
                Screen::Interactive(*prev)
            } else {
                Screen::AutoProgress
            }
        }
        other => other,
    };
}

fn start_auto_suite(
    _app: &mut AppState,
    pending: &Arc<Mutex<PendingAuto>>,
    suite: &[Box<dyn AutoTest>],
) {
    // Re-build the suite for the background thread — Box<dyn> isn't Clone.
    // For v1 the suite is constant so we reconstruct via default_auto_suite().
    let suite_clone = default_auto_suite();
    let _ = suite.len(); // suppress unused param warning while reconstructing
    let (tx, rx) = mpsc::channel();
    let inv = _app.inventory.clone();
    {
        let mut guard = pending.lock().unwrap();
        *guard = PendingAuto::Running { rx };
    }
    thread::spawn(move || {
        let results = run_auto_suite(suite_clone, inv, RunnerConfig::default(), |_, _| {});
        let _ = tx.send(results);
    });
}

fn build_document(app: &AppState, started_at: chrono::DateTime<Utc>) -> ResultDocument {
    let verdict = ResultDocument::compute_verdict(&app.tests);
    ResultDocument {
        schema_version: SchemaVersion::default(),
        run_uuid: Uuid::new_v4(),
        agent: AgentMeta::current(),
        technician: None,
        started_at,
        finished_at: Utc::now(),
        unit_id: app.unit_id.clone(),
        inventory: app.inventory.clone(),
        tests: app.tests.clone(),
        issues: ResultDocument::aggregate_issues(&app.tests),
        verdict,
    }
}

fn do_submit(
    doc: &ResultDocument,
    results_dir: &Path,
    config: Option<&Config>,
) -> SubmitSummary {
    if let Err(e) = std::fs::create_dir_all(results_dir) {
        warn!("could not ensure results dir: {e}");
    }
    match submit(doc, results_dir, config.and_then(|c| c.api.as_ref())) {
        Ok(SubmitOutcome { local_path, remote }) => SubmitSummary {
            verdict: doc.verdict,
            local_path: local_path.display().to_string(),
            remote_status: remote.map_err(|e| e.to_string()),
        },
        Err(e) => SubmitSummary {
            verdict: doc.verdict,
            local_path: format!("(local write failed: {e})"),
            remote_status: Err("not attempted".into()),
        },
    }
}

fn load_config(explicit: Option<&Path>) -> Option<Config> {
    let candidates: Vec<PathBuf> = explicit
        .map(|p| vec![p.to_path_buf()])
        .unwrap_or_else(|| {
            vec![
                PathBuf::from("/run/itad/config/config.json"),
                PathBuf::from("/media/ITAD-DATA/config/config.json"),
                PathBuf::from("./ITAD-DATA/config/config.json"),
            ]
        });
    for path in candidates {
        match Config::load(&path) {
            Ok(c) => {
                info!("loaded config from {}", path.display());
                return Some(c);
            }
            Err(itad_sink::ConfigError::NotFound(_)) => continue,
            Err(e) => {
                warn!("config at {} unusable: {e}", path.display());
                return None;
            }
        }
    }
    info!("no config file found; running USB-only mode");
    None
}

fn resolve_results_dir(explicit: Option<&Path>) -> PathBuf {
    if let Some(p) = explicit {
        return p.to_path_buf();
    }
    for candidate in [
        "/media/ITAD-DATA/results",
        "/run/itad/results",
        "./ITAD-DATA/results",
    ] {
        let p = PathBuf::from(candidate);
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("./ITAD-DATA/results")
}

fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let _ = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")))
        .with_writer(std::io::stderr)
        .try_init();
}

