//! Auto-test runner. Schedules tests with per-test timeout enforcement and a
//! configurable parallelism cap. A test exceeding its timeout is recorded as
//! `TimedOut`; its worker thread is detached (leaked) so the runner is not
//! held hostage by a hung probe — Linux threads are cheap and the process
//! exits after each unit anyway.

use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use chrono::Utc;
use itad_core::{Inventory, TestMode, TestResult, TestStatus};
use tracing::warn;

use crate::auto::AutoTest;

#[derive(Debug, Clone, Copy)]
pub struct RunnerConfig {
    /// Soft cap on the total wall time given to the entire suite.
    pub overall_timeout: Duration,
    /// Maximum tests in flight at once. `None` = `available_parallelism()`.
    pub max_parallel: Option<usize>,
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self {
            overall_timeout: Duration::from_secs(600),
            max_parallel: None,
        }
    }
}

/// Run every applicable test in `suite` against `inv`. Returns results in suite order.
///
/// Behaviour on hostile inputs:
/// - A test exceeding `test.timeout()` -> `TimedOut`, worker detached.
/// - A test panicking -> `Errored`, panic message captured in `details`.
/// - The whole suite exceeding `config.overall_timeout` -> remaining slots become `TimedOut`.
pub fn run_auto_suite(
    suite: Vec<Box<dyn AutoTest>>,
    inv: Inventory,
    config: RunnerConfig,
    mut on_progress: impl FnMut(usize, &TestResult),
) -> Vec<TestResult> {
    let started = Instant::now();
    let suite_len = suite.len();
    let suite_arc: Vec<Arc<dyn AutoTest>> = suite.into_iter().map(Arc::<dyn AutoTest>::from).collect();
    let inv_arc = Arc::new(inv);

    let mut results: Vec<Option<TestResult>> = std::iter::repeat_with(|| None).take(suite_len).collect();
    let (tx, rx) = mpsc::channel::<(usize, TestResult)>();
    let max_parallel = config.max_parallel.unwrap_or_else(num_cpus_or_default).max(1);

    let mut in_flight = 0usize;
    let mut next_to_dispatch = 0usize;

    while next_to_dispatch < suite_len || in_flight > 0 {
        // Dispatch up to `max_parallel` at once.
        while in_flight < max_parallel && next_to_dispatch < suite_len {
            let idx = next_to_dispatch;
            next_to_dispatch += 1;
            let test = suite_arc[idx].clone();
            if !test.applicable(&inv_arc) {
                let r = skipped_result(test.as_ref(), "not applicable to this hardware");
                on_progress(idx, &r);
                results[idx] = Some(r);
                continue;
            }
            spawn_test(idx, test, inv_arc.clone(), tx.clone());
            in_flight += 1;
        }

        if in_flight == 0 {
            break;
        }

        let remaining_overall = config
            .overall_timeout
            .checked_sub(started.elapsed())
            .unwrap_or_else(|| Duration::from_millis(0));
        match rx.recv_timeout(remaining_overall.max(Duration::from_millis(1))) {
            Ok((idx, result)) => {
                on_progress(idx, &result);
                results[idx] = Some(result);
                in_flight -= 1;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                warn!(
                    "auto suite overall timeout reached; abandoning {in_flight} in-flight test(s)"
                );
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    results
        .into_iter()
        .enumerate()
        .map(|(idx, slot)| {
            slot.unwrap_or_else(|| TestResult {
                name: suite_arc[idx].name().into(),
                category: suite_arc[idx].category(),
                mode: TestMode::Auto,
                started_at: Utc::now(),
                duration_ms: 0,
                status: TestStatus::TimedOut,
                details: Some(serde_json::json!({"reason": "overall suite timeout"})),
                issues: vec![],
            })
        })
        .collect()
}

fn spawn_test(
    idx: usize,
    test: Arc<dyn AutoTest>,
    inv: Arc<Inventory>,
    tx: mpsc::Sender<(usize, TestResult)>,
) {
    thread::spawn(move || {
        let timeout = test.timeout();
        let (tx_inner, rx_inner) = mpsc::channel::<TestResult>();
        let inv_for_worker = inv.clone();
        let test_for_worker = test.clone();
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                test_for_worker.run(&inv_for_worker)
            }));
            let r = match result {
                Ok(r) => r,
                Err(payload) => TestResult {
                    name: test_for_worker.name().into(),
                    category: test_for_worker.category(),
                    mode: TestMode::Auto,
                    started_at: Utc::now(),
                    duration_ms: 0,
                    status: TestStatus::Errored,
                    details: Some(serde_json::json!({"panic": panic_message(payload)})),
                    issues: vec![],
                },
            };
            let _ = tx_inner.send(r);
        });
        let result = match rx_inner.recv_timeout(timeout) {
            Ok(r) => r,
            Err(_) => TestResult {
                name: test.name().into(),
                category: test.category(),
                mode: TestMode::Auto,
                started_at: Utc::now(),
                duration_ms: timeout.as_millis() as u64,
                status: TestStatus::TimedOut,
                details: Some(serde_json::json!({"timeout_ms": timeout.as_millis()})),
                issues: vec![],
            },
        };
        let _ = tx.send((idx, result));
    });
}

fn skipped_result(test: &dyn AutoTest, reason: &str) -> TestResult {
    TestResult {
        name: test.name().into(),
        category: test.category(),
        mode: TestMode::Auto,
        started_at: Utc::now(),
        duration_ms: 0,
        status: TestStatus::Skipped,
        details: Some(serde_json::json!({"reason": reason})),
        issues: vec![],
    }
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "(non-string panic payload)".to_string()
    }
}

fn num_cpus_or_default() -> usize {
    thread::available_parallelism().map(|n| n.get()).unwrap_or(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use itad_core::{TestCategory, TestMode};

    #[derive(Debug)]
    struct FakeTest {
        name: &'static str,
        category: TestCategory,
        duration: Duration,
        outcome: TestStatus,
        applicable: bool,
    }

    impl AutoTest for FakeTest {
        fn name(&self) -> &'static str { self.name }
        fn category(&self) -> TestCategory { self.category }
        fn timeout(&self) -> Duration { Duration::from_secs(5) }
        fn applicable(&self, _: &Inventory) -> bool { self.applicable }
        fn run(&self, _inv: &Inventory) -> TestResult {
            std::thread::sleep(self.duration);
            TestResult {
                name: self.name.into(),
                category: self.category,
                mode: TestMode::Auto,
                started_at: Utc::now(),
                duration_ms: self.duration.as_millis() as u64,
                status: self.outcome,
                details: None,
                issues: vec![],
            }
        }
    }

    fn fake(name: &'static str, status: TestStatus) -> Box<dyn AutoTest> {
        Box::new(FakeTest {
            name,
            category: TestCategory::Other,
            duration: Duration::from_millis(10),
            outcome: status,
            applicable: true,
        })
    }

    #[test]
    fn runs_every_test_in_order() {
        let suite: Vec<Box<dyn AutoTest>> = vec![
            fake("a", TestStatus::Pass),
            fake("b", TestStatus::Fail),
            fake("c", TestStatus::Pass),
        ];
        let mut progressed: Vec<String> = Vec::new();
        let results = run_auto_suite(
            suite,
            Inventory::default(),
            RunnerConfig::default(),
            |_, r| progressed.push(r.name.clone()),
        );
        assert_eq!(results.iter().map(|r| r.name.clone()).collect::<Vec<_>>(), vec!["a", "b", "c"]);
        assert_eq!(progressed.len(), 3);
    }

    #[test]
    fn timed_out_test_does_not_block_runner() {
        #[derive(Debug)]
        struct HangsForever;
        impl AutoTest for HangsForever {
            fn name(&self) -> &'static str { "hangs" }
            fn category(&self) -> TestCategory { TestCategory::Other }
            fn timeout(&self) -> Duration { Duration::from_millis(80) }
            fn run(&self, _: &Inventory) -> TestResult {
                std::thread::sleep(Duration::from_secs(30));
                unreachable!()
            }
        }
        let suite: Vec<Box<dyn AutoTest>> = vec![Box::new(HangsForever), fake("after", TestStatus::Pass)];
        let started = Instant::now();
        let results = run_auto_suite(suite, Inventory::default(), RunnerConfig::default(), |_, _| {});
        // Should complete in well under the hang's sleep.
        assert!(started.elapsed() < Duration::from_secs(5), "took {:?}", started.elapsed());
        assert_eq!(results[0].status, TestStatus::TimedOut);
        assert_eq!(results[1].status, TestStatus::Pass);
    }

    #[test]
    fn skipped_when_not_applicable() {
        #[derive(Debug)]
        struct AlwaysSkip;
        impl AutoTest for AlwaysSkip {
            fn name(&self) -> &'static str { "skip_me" }
            fn category(&self) -> TestCategory { TestCategory::Other }
            fn applicable(&self, _: &Inventory) -> bool { false }
            fn run(&self, _: &Inventory) -> TestResult {
                panic!("must not run a non-applicable test")
            }
        }
        let suite: Vec<Box<dyn AutoTest>> = vec![Box::new(AlwaysSkip)];
        let results = run_auto_suite(suite, Inventory::default(), RunnerConfig::default(), |_, _| {});
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].status, TestStatus::Skipped);
    }

    #[test]
    fn panicking_test_recorded_as_errored() {
        #[derive(Debug)]
        struct BoomTest;
        impl AutoTest for BoomTest {
            fn name(&self) -> &'static str { "boom" }
            fn category(&self) -> TestCategory { TestCategory::Other }
            fn timeout(&self) -> Duration { Duration::from_secs(1) }
            fn run(&self, _: &Inventory) -> TestResult {
                panic!("synthetic test panic")
            }
        }
        let suite: Vec<Box<dyn AutoTest>> = vec![Box::new(BoomTest)];
        let results = run_auto_suite(suite, Inventory::default(), RunnerConfig::default(), |_, _| {});
        assert_eq!(results[0].status, TestStatus::Errored);
    }
}
