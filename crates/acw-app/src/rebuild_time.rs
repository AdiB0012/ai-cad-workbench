//! How long the last rebuild took, for the status bar (NF-02). The time is
//! measured here, around the worker's calls, and goes to the window alone:
//! no tool result, log or file holds it, so the same inputs still give the
//! same output (NF-09).
//!
//! One reading holds what one change cost: every part it had rebuilt, their
//! times added up. Parts that several workers rebuild side by side count as
//! long as the user waits for them together. A project that opens is one reading too, though its parts
//! are built one after another. What does not make the model on screen is
//! left out: a rebuild that failed, the variants Verify and the search for
//! fixes try, and a call that was refused. A change that needs no rebuild,
//! such as an undo to a result the gate kept, leaves the last reading.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use acw_tools::geometry::{Aside, FileLabel, GoOn};
use acw_tools::tools::export::{Exported, Format};
use acw_tools::{Geometry, ToolError};
use serde::Serialize;
use serde_json::Value;

/// The rebuild slice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RebuildView {
    pub ms: u64,
    /// How many parts were rebuilt.
    pub parts: usize,
    /// Whether the worker started for it: its first call waits for the
    /// kernel to load, which takes longer than most rebuilds.
    pub with_start: bool,
}

/// The time since some fixed moment.
type Clock = Arc<dyn Fn() -> Duration + Send + Sync>;

/// Holds the last reading. A copy is the same meter.
#[derive(Clone)]
pub struct Meter {
    clock: Clock,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    reading: Option<Reading>,
    /// Whether the next rebuild starts a new reading.
    fresh: bool,
    /// How often the worker had been started at the end of the last call.
    starts: u32,
}

#[derive(Clone)]
struct Reading {
    took: Duration,
    parts: BTreeSet<String>,
    with_start: bool,
}

impl Default for Meter {
    fn default() -> Self {
        let zero = Instant::now();
        Self::with_clock(Arc::new(move || zero.elapsed()))
    }
}

impl Meter {
    pub fn with_clock(clock: Clock) -> Self {
        Self {
            clock,
            state: Arc::default(),
        }
    }

    /// `geometry`, with its rebuilds timed by this meter.
    pub fn time(&self, geometry: Box<dyn Geometry + Send>) -> Box<dyn Geometry + Send> {
        Box::new(Timed {
            geometry,
            meter: self.clone(),
        })
    }

    /// Forgets the reading: another project's parts are in the window.
    pub fn reset(&self) {
        let mut state = self.state();
        state.reading = None;
        state.fresh = true;
    }

    /// The next rebuild belongs to another change. The reading stays until
    /// it comes.
    pub fn begin(&self) {
        self.state().fresh = true;
    }

    /// Runs `work` and keeps the reading as it was, whenever `keep` says
    /// that what `work` rebuilt is not the model on screen.
    pub fn unless<T>(&self, keep: impl FnOnce(&T) -> bool, work: impl FnOnce() -> T) -> T {
        let (reading, fresh) = {
            let state = self.state();
            (state.reading.clone(), state.fresh)
        };
        let done = work();
        if keep(&done) {
            let mut state = self.state();
            state.reading = reading;
            state.fresh = fresh;
        }
        done
    }

    pub fn view(&self) -> Option<RebuildView> {
        self.state().reading.as_ref().map(|reading| RebuildView {
            ms: u64::try_from(reading.took.as_millis()).unwrap_or(u64::MAX),
            parts: reading.parts.len(),
            with_start: reading.with_start,
        })
    }

    /// Counts parts that were rebuilt within `took`.
    fn add(&self, parts: &[&Value], took: Duration, starts: u32) {
        let mut state = self.state();
        let with_start = starts > state.starts;
        state.starts = starts;
        let fresh = std::mem::take(&mut state.fresh);
        let mut reading = state.reading.take().filter(|_| !fresh).unwrap_or(Reading {
            took: Duration::ZERO,
            parts: BTreeSet::new(),
            with_start: false,
        });
        reading.took += took;
        let names = parts
            .iter()
            .map(|request| request.get("part").and_then(Value::as_str));
        reading
            .parts
            .extend(names.map(|name| name.unwrap_or_default().to_owned()));
        reading.with_start |= with_start;
        state.reading = Some(reading);
    }

    /// The reading is replaced whole, so a panic elsewhere leaves nothing
    /// half written.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A geometry whose rebuilds a [`Meter`] times.
struct Timed {
    geometry: Box<dyn Geometry + Send>,
    meter: Meter,
}

impl Geometry for Timed {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let began = (self.meter.clock)();
        let result = self.geometry.rebuild_part(request)?;
        let took = (self.meter.clock)().saturating_sub(began);
        self.meter.add(&[request], took, self.geometry.starts());
        Ok(result)
    }

    /// The time runs until the last part that rebuilt is done.
    fn rebuild_parts(
        &mut self,
        requests: &[&Value],
        go_on: GoOn<'_>,
    ) -> Vec<Option<Result<Value, ToolError>>> {
        let began = (self.meter.clock)();
        let last = Mutex::new(began);
        let answers = self.geometry.rebuild_parts(requests, &|at, err| {
            if err.is_none() {
                let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
                *last = (*last).max((self.meter.clock)());
            }
            go_on(at, err)
        });
        let rebuilt: Vec<&Value> = requests
            .iter()
            .zip(&answers)
            .filter(|(_, answer)| matches!(answer, Some(Ok(_))))
            .map(|(request, _)| *request)
            .collect();
        if !rebuilt.is_empty() {
            let last = last.into_inner().unwrap_or_else(PoisonError::into_inner);
            let took = last.saturating_sub(began);
            self.meter.add(&rebuilt, took, self.geometry.starts());
        }
        answers
    }

    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.geometry.query(request)
    }

    fn outlines(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.geometry.outlines(request)
    }

    fn export(
        &mut self,
        request: &Value,
        format: Format,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        self.geometry.export(request, format, label)
    }

    fn export_for_slicer(
        &mut self,
        request: &Value,
        layout: &Value,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        self.geometry.export_for_slicer(request, layout, label)
    }

    fn export_plate(&mut self, request: &Value, label: &FileLabel) -> Result<Exported, ToolError> {
        self.geometry.export_plate(request, label)
    }

    fn export_outline(
        &mut self,
        request: &Value,
        face: &str,
        format: Format,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        self.geometry.export_outline(request, face, format, label)
    }

    fn mesh(&mut self, handle: &str) -> Option<Vec<u8>> {
        self.geometry.mesh(handle)
    }

    fn save_export(
        &mut self,
        name: &str,
        extension: &str,
        bytes: &[u8],
    ) -> Result<(String, u64), ToolError> {
        self.geometry.save_export(name, extension, bytes)
    }

    fn check(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.geometry.check(request)
    }

    fn collide(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.geometry.collide(request)
    }

    fn apart(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.geometry.apart(request)
    }

    fn motion(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.geometry.motion(request)
    }

    fn aside(&self) -> Option<Arc<dyn Aside>> {
        self.geometry.aside()
    }

    fn starts(&self) -> u32 {
        self.geometry.starts()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

    use acw_tools::ErrorCode;
    use serde_json::json;

    use super::*;

    /// A kernel that takes as long as the request says, and whose worker is
    /// started again when the request says so.
    struct Kernel {
        now: Arc<AtomicU64>,
        starts: Arc<AtomicU32>,
    }

    impl Geometry for Kernel {
        fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
            let ms = request["ms"].as_u64().unwrap_or(0);
            self.now.fetch_add(ms, Ordering::Relaxed);
            if request["starts"] == true {
                self.starts.fetch_add(1, Ordering::Relaxed);
            }
            match request["fails"] == true {
                true => Err(ToolError::new(ErrorCode::KernelFailed, "it does not fit")),
                false => Ok(json!({ "part": request["part"] })),
            }
        }

        fn starts(&self) -> u32 {
            self.starts.load(Ordering::Relaxed)
        }
    }

    fn timed() -> (Meter, Box<dyn Geometry + Send>) {
        let now = Arc::new(AtomicU64::new(0));
        let clock = Arc::clone(&now);
        let meter = Meter::with_clock(Arc::new(move || {
            Duration::from_millis(clock.load(Ordering::Relaxed))
        }));
        let starts = Arc::default();
        let geometry = meter.time(Box::new(Kernel { now, starts }));
        (meter, geometry)
    }

    fn view(ms: u64, parts: usize, with_start: bool) -> Option<RebuildView> {
        Some(RebuildView {
            ms,
            parts,
            with_start,
        })
    }

    #[test]
    fn the_rebuilds_of_one_change_add_up_and_the_next_change_starts_anew() {
        let (meter, mut kernel) = timed();
        assert_eq!(meter.view(), None);
        meter.reset();
        for (part, ms) in [("floor", 120), ("nose", 300), ("floor", 80)] {
            let made = kernel.rebuild_part(&json!({ "part": part, "ms": ms }));
            assert_eq!(made.unwrap()["part"], part, "the answer comes through");
        }
        assert_eq!(meter.view(), view(500, 2, false));
        // The reading stays until the next change rebuilds something.
        meter.begin();
        assert_eq!(meter.view(), view(500, 2, false));
        let _ = kernel.rebuild_part(&json!({ "part": "nose", "ms": 40 }));
        assert_eq!(meter.view(), view(40, 1, false));
        meter.reset();
        assert_eq!(meter.view(), None);
    }

    #[test]
    fn a_rebuild_that_failed_counts_for_nothing() {
        let (meter, mut kernel) = timed();
        let failed = kernel.rebuild_part(&json!({ "part": "nose", "ms": 9000, "fails": true }));
        assert_eq!(failed.unwrap_err().code, ErrorCode::KernelFailed);
        assert_eq!(meter.view(), None);
        let _ = kernel.rebuild_part(&json!({ "part": "nose", "ms": 30 }));
        assert_eq!(meter.view(), view(30, 1, false));
    }

    #[test]
    fn what_is_not_the_model_leaves_the_reading_as_it_was() {
        let (meter, mut kernel) = timed();
        let _ = kernel.rebuild_part(&json!({ "part": "nose", "ms": 30 }));
        meter.begin();
        let tried = meter.unless(
            |done: &bool| !done,
            || {
                let _ = kernel.rebuild_part(&json!({ "part": "nose", "ms": 5000 }));
                false
            },
        );
        assert!(!tried);
        assert_eq!(meter.view(), view(30, 1, false));
        // The next rebuild still starts a reading of its own.
        meter.unless(
            |()| false,
            || {
                let _ = kernel.rebuild_part(&json!({ "part": "nose", "ms": 50 }));
            },
        );
        assert_eq!(meter.view(), view(50, 1, false));
    }

    #[test]
    fn a_rebuild_that_started_the_worker_says_so() {
        let (meter, mut kernel) = timed();
        let _ = kernel.rebuild_part(&json!({ "part": "nose", "ms": 4000, "starts": true }));
        let _ = kernel.rebuild_part(&json!({ "part": "floor", "ms": 100 }));
        assert_eq!(meter.view(), view(4100, 2, true));
        meter.begin();
        let _ = kernel.rebuild_part(&json!({ "part": "floor", "ms": 100 }));
        assert_eq!(meter.view(), view(100, 1, false));
        // Another project's parts, on the worker that runs already.
        meter.reset();
        let _ = kernel.rebuild_part(&json!({ "part": "wing", "ms": 200 }));
        assert_eq!(meter.view(), view(200, 1, false));
    }
}
