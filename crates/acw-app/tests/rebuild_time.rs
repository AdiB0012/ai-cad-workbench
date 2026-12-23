//! How long a rebuild takes through the core and the real geometry worker
//! (NF-02).
//!
//! The test has this file to itself. Cargo runs one test target after
//! another, but the tests of one target side by side. Next to the other
//! rebuilds, each with a worker of its own, this one would measure how many
//! of them the computer runs at once.
//!
//! It needs the geometry worker's Python in `ACW_PYTHON` (tests/rebuild.rs
//! says how to get it), as an absolute path:
//!
//! ```text
//! ACW_PYTHON=$PWD/target/python-runtime/python/bin/python3 \
//!     cargo test -p acw-app --test rebuild_time -- --ignored --nocapture
//! ```

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]
// The test prints what it measured to its own output; the app's lines
// pass the redaction filter (NF-13, crates/acw-app/clippy.toml).
#![allow(clippy::disallowed_macros)]

mod common;

use std::time::{Duration, Instant};

use acw_core::transaction::NoJournal;
use acw_tools::{CommandPath, MemoryLog, Request, Sinks};
use common::open;
use serde_json::json;

/// NF-02: a part with up to 50 features rebuilds in under 2 s.
const BUDGET: Duration = Duration::from_secs(2);

/// Sets the deck's thickness by hand and says how long the answer took.
fn thickness(path: &mut CommandPath, value: &str) -> Duration {
    let input = json!({ "name": "deck_t", "value": value });
    let based_on = path.transactions().revision();
    let started = Instant::now();
    let edit = path.hand(
        Request {
            tool: "set_parameter",
            input: &input,
            confirmation: None,
            at: "2026-12-18T10:00:00Z",
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    let took = started.elapsed();
    assert!(edit.ok, "{edit:?}");
    took
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn fifty_features_rebuild_within_the_budget_through_the_core() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("fifty", scratch.path());
    // The first edit starts the worker and waits for its kernel.
    thickness(&mut path, "4.5 mm");
    // The plate's thickness feeds the first features, so all 50 replay:
    // the worst case (architecture, "Performance budgets").
    let mut times = ["5 mm", "5.5 mm", "6 mm"].map(|value| thickness(&mut path, value));
    times.sort();
    let median = times[1];
    eprintln!(
        "NF-02 through the core: 50 features rebuilt in {:.3} s (median of {:?}; budget {} s)",
        median.as_secs_f64(),
        times,
        BUDGET.as_secs()
    );
    assert!(median < BUDGET);
}
