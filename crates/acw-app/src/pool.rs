//! The geometry workers that rebuild independent parts side by side (AD-12,
//! NF-03; architecture, "Runtime processes").
//!
//! The first of them is [`WORKER`], which answers everything else a command
//! asks for too. The others are its helpers: they run the same program and
//! hold no model (AD-15), so it does not matter which of them rebuilds a
//! part.
//!
//! - A helper takes about 440 MB of memory, and its kernel some seconds to
//!   load. So none starts for a few quick parts, the first worker goes on
//!   alone until a helper is ready, and a helper that has had nothing to do
//!   for [`REST`] ends.
//! - What goes wrong side by side may be no fault of the part: a worker can
//!   run out of memory or time because of the others. The first worker then
//!   rebuilds the part once the others are done, and that is what counts. So
//!   every part comes to the same with one worker and with four (NF-09).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use acw_tools::geometry::GoOn;
use acw_tools::{ErrorCode, ToolError};
use acw_workers::{Supervisor, WorkerError, WorkerSpec};
use serde_json::{Value, json};

use crate::geometry::{KERNEL_WAIT, Kernel, WORKER, kernel_state, tool_error};
use crate::problems::beside;

/// The most workers that rebuild parts. Each takes a processor core for
/// itself, and with more of them the memory they share is what they wait
/// for.
pub const MOST: usize = 4;
/// So many parts are worth a helper from the start.
const MANY: usize = 8;
/// So long fewer parts keep the first worker busy before a helper starts.
const SOON: Duration = Duration::from_secs(1);
/// How long a helper stays without a call.
const REST: Duration = Duration::from_secs(300);
/// How often a helper's state is looked at while its kernel loads.
const LOOK: Duration = Duration::from_millis(10);

/// What a rebuild came to, as the worker answers it.
type Answer = Result<Value, ToolError>;

/// How many workers this computer rebuilds with: one for each processor
/// core, up to [`MOST`].
pub fn size() -> usize {
    std::thread::available_parallelism().map_or(1, |cores| cores.get().min(MOST))
}

/// The helpers' names in the supervisor when `workers` rebuild parts.
pub fn helpers(workers: usize) -> impl Iterator<Item = String> {
    (2..=workers).map(|n| format!("{WORKER}-{n}"))
}

/// The helpers of the worker that `first` runs. Each has a log file of its
/// own beside the first one's.
pub fn specs(first: &WorkerSpec, workers: usize) -> Vec<WorkerSpec> {
    let spec = |name: String| WorkerSpec {
        log_file: first.log_file.as_deref().map(|log| beside(log, &name)),
        name,
        rest_after: Some(REST),
        ..first.clone()
    };
    helpers(workers).map(spec).collect()
}

/// A helper of the first worker.
pub(crate) struct Helper {
    pub(crate) name: String,
    /// It has been started, and its kernel has not loaded yet.
    waking: Arc<AtomicBool>,
}

impl Helper {
    pub(crate) fn new(name: String) -> Self {
        Self {
            name,
            waking: Arc::default(),
        }
    }

    /// Whether it takes a part at once.
    fn ready(&self, supervisor: &Supervisor) -> bool {
        supervisor.status(&self.name).is_some_and(|it| it.running)
            && supervisor
                .health(&self.name)
                .is_some_and(|health| matches!(kernel_state(&health), Ok(Kernel::Ready)))
    }

    /// Starts it, and asks until its kernel has loaded. Nobody waits for
    /// that: the parts at hand may be done before.
    fn wake(&self, supervisor: &Arc<Supervisor>, runtime: &tokio::runtime::Handle) {
        if self.waking.swap(true, Ordering::AcqRel) {
            return;
        }
        let (name, supervisor) = (self.name.clone(), Arc::clone(supervisor));
        let waking = Arc::clone(&self.waking);
        runtime.spawn(async move {
            let began = Instant::now();
            // One that does not start is told as any failure is, and the
            // parts do without it.
            while let Ok(health) = supervisor
                .call_with_limit(&name, "health", json!({}), KERNEL_WAIT)
                .await
                && matches!(kernel_state(&health), Ok(Kernel::Loading))
                && began.elapsed() < KERNEL_WAIT
            {
                tokio::time::sleep(5 * LOOK).await;
            }
            waking.store(false, Ordering::Release);
        });
    }
}

/// The parts that wait, in their order, and what came of them.
struct Line<'a> {
    requests: &'a [&'a Value],
    go_on: GoOn<'a>,
    began: Instant,
    /// The next part to begin with.
    next: AtomicUsize,
    /// The first part after which no other is begun.
    last: AtomicUsize,
    answers: Mutex<Vec<Option<Answer>>>,
    /// The parts a worker failed at, for the first worker alone.
    failed: Mutex<Vec<usize>>,
}

impl<'a> Line<'a> {
    fn new(requests: &'a [&'a Value], go_on: GoOn<'a>) -> Self {
        Self {
            requests,
            go_on,
            began: Instant::now(),
            next: AtomicUsize::new(0),
            last: AtomicUsize::new(usize::MAX),
            answers: Mutex::new(requests.iter().map(|_| None).collect()),
            failed: Mutex::default(),
        }
    }

    /// Whether another part waits to be begun.
    fn waits(&self) -> bool {
        self.last.load(Ordering::Acquire) == usize::MAX
            && self.next.load(Ordering::Acquire) < self.requests.len()
    }

    fn take(&self) -> Option<usize> {
        if !self.waits() {
            return None;
        }
        let at = self.next.fetch_add(1, Ordering::AcqRel);
        (at < self.requests.len()).then_some(at)
    }

    fn put(&self, at: usize, answer: Answer) {
        if !(self.go_on)(at, answer.as_ref().err()) {
            self.last.fetch_min(at, Ordering::AcqRel);
        }
        lock(&self.answers)[at] = Some(answer);
    }

    /// Whether the parts keep the first worker busy for long enough that a
    /// helper is worth its start.
    fn is_long(&self) -> bool {
        self.requests.len() >= MANY || self.began.elapsed() >= SOON
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `err` is what came of the part: its own error, or the user's
/// stop. A worker in trouble says nothing about the part, whether it died or
/// lived to say that its memory ran out.
fn counts(err: &WorkerError) -> bool {
    match err {
        WorkerError::Rpc { .. } => tool_error(err).code != ErrorCode::WorkerCrashed,
        WorkerError::Cancelled { .. } | WorkerError::Stopped { .. } => true,
        _ => false,
    }
}

/// Rebuilds the parts of `requests` as [`Geometry::rebuild_parts`] says.
/// `once` rebuilds a part on the worker it names, without another try.
/// `again` gives the second try to one that a worker failed at, on the first
/// worker and with nothing beside it, and that is the part's answer.
///
/// [`Geometry::rebuild_parts`]: acw_tools::Geometry::rebuild_parts
pub(crate) fn rebuild(
    (supervisor, runtime): (&Arc<Supervisor>, &tokio::runtime::Handle),
    helpers: &[Helper],
    requests: &[&Value],
    go_on: GoOn<'_>,
    once: impl Fn(&str, &Value) -> Result<Value, WorkerError> + Sync,
    again: impl Fn(&Value) -> Answer,
) -> Vec<Option<Answer>> {
    let line = Line::new(requests, go_on);
    let work = |worker: &str| {
        while let Some(at) = line.take() {
            match once(worker, line.requests[at]) {
                Ok(result) => line.put(at, Ok(result)),
                Err(err) if counts(&err) => line.put(at, Err(tool_error(&err))),
                Err(_) => {
                    lock(&line.failed).push(at);
                    // A helper in trouble leaves the rest to the others.
                    if worker != WORKER {
                        return;
                    }
                }
            }
        }
    };
    std::thread::scope(|scope| {
        for helper in helpers.iter().take(requests.len().saturating_sub(1)) {
            let (line, work) = (&line, &work);
            scope.spawn(move || {
                while line.waits() {
                    if helper.ready(supervisor) {
                        return work(&helper.name);
                    }
                    if line.is_long() {
                        helper.wake(supervisor, runtime);
                    }
                    std::thread::sleep(LOOK);
                }
            });
        }
        work(WORKER);
    });
    let mut failed = std::mem::take(&mut *lock(&line.failed));
    failed.sort_unstable();
    for at in failed {
        if at < line.last.load(Ordering::Acquire) {
            line.put(at, again(requests[at]));
        }
    }
    line.answers
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner)
}
