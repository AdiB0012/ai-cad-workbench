//! Start-time measurement (NF-06: warm start until usable is under 5 s).
//!
//! The clock starts when `main` runs and stops when the UI reports that it
//! has painted its first frame and takes input. This clock only measures the
//! app: it never feeds a tool, a rebuild or a check, so NF-09 is not touched.

use std::sync::OnceLock;
use std::time::Instant;

use serde::Serialize;

/// NF-06: warm start until the app is usable, in milliseconds.
pub const WARM_START_BUDGET_MS: u64 = 5_000;

/// How long a smoke run waits for the UI before it gives up.
pub const SMOKE_TIMEOUT_MS: u64 = 60_000;

/// Exit code of a smoke run whose UI became ready within the budget.
pub const EXIT_OK: i32 = 0;
/// Exit code when the app could not start at all.
pub const EXIT_FAILED: i32 = 1;
/// Exit code when the command line holds an argument the app does not know.
pub const EXIT_USAGE: i32 = 2;
/// Exit code of a smoke run whose UI became ready, but over the budget.
pub const EXIT_OVER_BUDGET: i32 = 3;
/// Exit code of a smoke run whose UI never reported ready.
pub const EXIT_NOT_READY: i32 = 4;

/// Measures the time from process start to the first usable frame.
#[derive(Debug)]
pub struct StartClock {
    started: Instant,
    ready_ms: OnceLock<u64>,
}

impl StartClock {
    /// Starts the clock now. Call it first thing in `main`.
    pub fn start() -> Self {
        Self::started_at(Instant::now())
    }

    /// A clock that started at `started`.
    pub fn started_at(started: Instant) -> Self {
        Self {
            started,
            ready_ms: OnceLock::new(),
        }
    }

    /// Stops the clock and returns the start time in milliseconds. Only the
    /// first call counts: a reloaded UI reports ready again, but the app did
    /// not start again.
    pub fn mark_ready(&self) -> u64 {
        *self
            .ready_ms
            .get_or_init(|| u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX))
    }

    /// The start time, once the UI has reported ready.
    pub fn ready_ms(&self) -> Option<u64> {
        self.ready_ms.get().copied()
    }
}

/// The one line a smoke run prints to standard output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SmokeReport {
    /// Time from process start until the UI was usable.
    pub start_ms: u64,
    /// The NF-06 budget.
    pub budget_ms: u64,
    /// Whether `start_ms` is within the budget.
    pub within_budget: bool,
}

impl SmokeReport {
    /// The report for a start that took `start_ms`.
    pub fn new(start_ms: u64) -> Self {
        Self {
            start_ms,
            budget_ms: WARM_START_BUDGET_MS,
            within_budget: start_ms <= WARM_START_BUDGET_MS,
        }
    }

    /// The process exit code for this report.
    pub fn exit_code(&self) -> i32 {
        if self.within_budget {
            EXIT_OK
        } else {
            EXIT_OVER_BUDGET
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn first_ready_counts() {
        let started = Instant::now() - Duration::from_millis(1_500);
        let clock = StartClock::started_at(started);
        assert_eq!(clock.ready_ms(), None);
        let first = clock.mark_ready();
        assert!(first >= 1_500, "{first}");
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(clock.mark_ready(), first);
        assert_eq!(clock.ready_ms(), Some(first));
    }

    #[test]
    fn report_at_the_budget_edge() {
        let at = SmokeReport::new(WARM_START_BUDGET_MS);
        assert!(at.within_budget);
        assert_eq!(at.exit_code(), EXIT_OK);

        let over = SmokeReport::new(WARM_START_BUDGET_MS + 1);
        assert!(!over.within_budget);
        assert_eq!(over.exit_code(), EXIT_OVER_BUDGET);
    }

    #[test]
    fn report_serialises_as_one_json_line() {
        let line = serde_json::to_string(&SmokeReport::new(812)).unwrap();
        assert_eq!(
            line,
            r#"{"start_ms":812,"budget_ms":5000,"within_budget":true}"#
        );
    }
}
