//! The supervisor: starts, watches and restarts worker processes
//! (architecture, "Runtime processes"; NF-04, NF-08).
//!
//! - It manages a list of workers from day one, so the R2 pool and the R3
//!   analysis worker and sandbox are configuration, not new code paths
//!   (architecture, "Hooks R1 must leave for later").
//! - A worker starts on its first call and is kept warm: a heartbeat checks
//!   it while it is idle and starts it again after a crash.
//! - Every call has a time limit. A worker that dies, runs past the limit,
//!   breaks the protocol or is cancelled is killed; the next call starts a
//!   fresh one, after a back-off unless it was cancelled.
//! - A worker holds no model between calls (AD-15): every call carries what
//!   it needs, so a restarted worker needs nothing restored, and the core's
//!   journal keeps every edit (NF-08).
//! - One call at a time per worker; several workers of one program run parts
//!   side by side (AD-12). One that is not always needed ends when it has had
//!   nothing to do for a while, and starts again with its next call.
//! - A failure that a retry or a restart hides is still told, to the
//!   function given to [`Supervisor::on_failure`]: the app's error log
//!   keeps it, with what the worker last wrote (F-121).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncSeekExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, sleep_until, timeout};

/// Windows: start a console program without a console window.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Windows: a program that gives way to those that run as usual.
#[cfg(windows)]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
/// How much a worker gives way to the other programs on Linux, from 0 to 19.
#[cfg(unix)]
const NICE: i32 = 10;

use crate::error::WorkerError;
use crate::frame;
use crate::rpc::{self, Reply};

/// How to run one worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerSpec {
    /// The worker's name in calls and logs, such as `geometry`.
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Where the worker's standard error goes. The worker sends its own and
    /// the kernel's printed output there too, so the pipe carries only
    /// messages. None discards it.
    pub log_file: Option<PathBuf>,
    /// Variables of this process that the worker does not inherit, such as
    /// a key the evaluation runner takes from its environment (NF-13).
    pub hidden_env: Vec<String>,
    /// The time limit of a call that names none.
    pub call_limit: Duration,
    /// How often an idle worker is checked. Zero turns the heartbeat off.
    pub heartbeat_every: Duration,
    /// The time limit of a heartbeat.
    pub health_limit: Duration,
    /// The wait before the first restart after a failure; it doubles with
    /// each failure in a row, up to `backoff_max`.
    pub backoff_first: Duration,
    pub backoff_max: Duration,
    /// How long the worker stays without a call. `None` keeps it warm for
    /// the whole session.
    pub rest_after: Option<Duration>,
    /// The worker runs in the background: while other programs keep every
    /// processor core busy, such as the workers a command waits for, it gets
    /// little of them.
    pub gives_way: bool,
}

impl WorkerSpec {
    pub fn new(name: impl Into<String>, program: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            program: program.into(),
            args: Vec::new(),
            log_file: None,
            hidden_env: Vec::new(),
            call_limit: Duration::from_secs(60),
            heartbeat_every: Duration::from_secs(5),
            health_limit: Duration::from_secs(2),
            backoff_first: Duration::from_millis(200),
            backoff_max: Duration::from_secs(10),
            rest_after: None,
            gives_way: false,
        }
    }

    /// The wait before a start after `failures` failures in a row.
    pub fn backoff(&self, failures: u32) -> Duration {
        if failures == 0 {
            return Duration::ZERO;
        }
        let doublings = (failures - 1).min(31);
        self.backoff_first
            .saturating_mul(1u32 << doublings)
            .min(self.backoff_max)
    }
}

/// Puts a program that has just started behind the others. One that this does
/// not work for runs as usual.
#[cfg(unix)]
fn give_way(child: &Child) {
    let pid = child.id().and_then(|id| i32::try_from(id).ok());
    if let Some(pid) = pid.and_then(rustix::process::Pid::from_raw) {
        let _ = rustix::process::setpriority_process(Some(pid), NICE);
    }
}

/// How much of what a worker wrote goes with its failure: enough for the
/// trace of a crash.
const SAID: u64 = 8 * 1024;

/// Gets each failure of a worker, with the end of what it wrote to its log
/// file since it started.
type OnFailure = Box<dyn Fn(&WorkerError, &str) + Send + Sync>;

/// What the supervisor knows about a worker, for logs and the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorkerStatus {
    pub running: bool,
    pub pid: Option<u32>,
    /// How often the worker was started.
    pub starts: u32,
    /// Failures since the last call that worked.
    pub failures_in_row: u32,
}

struct Process {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

#[derive(Default)]
struct Record {
    starts: u32,
    failures_in_row: u32,
    next_start: Option<Instant>,
    pid: Option<u32>,
    running: bool,
    stopped: bool,
    /// How long the log file was when the running worker started.
    log_from: u64,
    /// The last answer to `health` of the process that runs, or that ran
    /// last while none does.
    health: Option<Value>,
    /// When the last call came or ended. The heartbeat is no call.
    used: Option<Instant>,
}

/// How a worker process ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Exit {
    code: Option<i32>,
    signal: Option<i32>,
}

impl Exit {
    fn of(status: std::process::ExitStatus) -> Self {
        #[cfg(unix)]
        let signal = std::os::unix::process::ExitStatusExt::signal(&status);
        #[cfg(not(unix))]
        let signal = None;
        Self {
            code: status.code(),
            signal,
        }
    }
}

/// Why an exchange with a worker did not end in a reply.
enum Failure {
    Died,
    Protocol(String),
    TimedOut,
    Cancelled,
}

impl Failure {
    fn error(self, worker: String, method: String, exit: Exit, limit: Duration) -> WorkerError {
        match self {
            Self::Died => WorkerError::Crashed {
                worker,
                method,
                code: exit.code,
                signal: exit.signal,
            },
            Self::Protocol(message) => WorkerError::Protocol { worker, message },
            Self::TimedOut => WorkerError::TimedOut {
                worker,
                method,
                limit,
            },
            Self::Cancelled => WorkerError::Cancelled { worker, method },
        }
    }
}

struct Slot {
    spec: WorkerSpec,
    /// Held for the whole of a call, so a worker has one call at a time.
    process: Mutex<Option<Process>>,
    record: std::sync::Mutex<Record>,
    /// Bumped by [`Supervisor::cancel`]; a call that sees it change stops.
    cancel: watch::Sender<u64>,
    next_id: AtomicU64,
    on_failure: Arc<OnceLock<OnFailure>>,
}

impl Slot {
    fn record(&self) -> std::sync::MutexGuard<'_, Record> {
        // A panic while the record was held leaves plain counters behind;
        // they are still the best we know.
        self.record.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Start the worker's program directly, never through a launcher
    /// script, so killing the process stops the worker itself.
    async fn start(&self) -> Result<Process, WorkerError> {
        let start_error = |source| WorkerError::Start {
            worker: self.spec.name.clone(),
            source,
        };
        let mut log_from = 0;
        let stderr = match &self.spec.log_file {
            Some(path) => {
                if let Some(dir) = path.parent() {
                    tokio::fs::create_dir_all(dir).await.map_err(start_error)?;
                }
                let file = tokio::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .await
                    .map_err(start_error)?;
                log_from = file.metadata().await.map_or(0, |log| log.len());
                Stdio::from(file.into_std().await)
            }
            None => Stdio::null(),
        };
        let mut command = Command::new(&self.spec.program);
        command
            .args(&self.spec.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .kill_on_drop(true);
        for name in &self.spec.hidden_env {
            command.env_remove(name);
        }
        // The release app on Windows has no console, so a console program
        // such as python.exe would open a window of its own.
        #[cfg(windows)]
        command.creation_flags(if self.spec.gives_way {
            CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
        } else {
            CREATE_NO_WINDOW
        });
        let mut child = command.spawn().map_err(start_error)?;
        #[cfg(unix)]
        if self.spec.gives_way {
            give_way(&child);
        }
        let missing = || {
            start_error(std::io::Error::other(
                "the worker's standard input or output is not a pipe",
            ))
        };
        let stdin = child.stdin.take().ok_or_else(missing)?;
        let stdout = child.stdout.take().ok_or_else(missing)?;
        let mut record = self.record();
        record.starts += 1;
        record.pid = child.id();
        record.running = true;
        record.log_from = log_from;
        record.health = None;
        Ok(Process {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    /// Whether the worker has had nothing to do for so long that it ends.
    fn rests(&self) -> bool {
        let used = self.record().used;
        self.spec
            .rest_after
            .zip(used)
            .is_some_and(|(after, used)| used.elapsed() >= after)
    }

    /// Asks a process to shut down, and kills it if it does not.
    async fn quit(&self, mut process: Process) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let _ = timeout(
            self.spec.health_limit,
            Self::exchange(&mut process, id, "shutdown", json!({})),
        )
        .await;
        if timeout(self.spec.health_limit, process.child.wait())
            .await
            .is_err()
        {
            self.kill(Some(process)).await;
        }
    }

    fn succeeded(&self) {
        let mut record = self.record();
        record.failures_in_row = 0;
        record.next_start = None;
    }

    fn failed(&self) {
        let mut record = self.record();
        record.failures_in_row += 1;
        record.running = false;
        record.pid = None;
        record.next_start = Some(Instant::now() + self.spec.backoff(record.failures_in_row));
    }

    /// The worker ended because a call of it was stopped, or because it had
    /// nothing to do. That is no failure of the worker, so the next one
    /// starts at once.
    fn ended_on_purpose(&self) {
        let mut record = self.record();
        record.running = false;
        record.pid = None;
    }

    /// Tells a failure to whoever asked for them. A cancelled call is no
    /// failure: the user or a newer edit stopped it.
    async fn tell(&self, err: &WorkerError) {
        if matches!(err, WorkerError::Cancelled { .. }) {
            return;
        }
        if let Some(on_failure) = self.on_failure.get() {
            // One that did not start said nothing: the end of the log is
            // from the worker before it.
            let said = match err {
                WorkerError::Start { .. } => String::new(),
                _ => self.said().await,
            };
            on_failure(err, &said);
        }
    }

    /// The end of what the worker wrote to its log file since it started.
    /// Empty without a log file, and when it cannot be read.
    async fn said(&self) -> String {
        let Some(path) = &self.spec.log_file else {
            return String::new();
        };
        let from = self.record().log_from;
        let read = async {
            let mut log = tokio::fs::File::open(path).await?;
            let start = from.max(log.metadata().await?.len().saturating_sub(SAID));
            log.seek(std::io::SeekFrom::Start(start)).await?;
            let mut bytes = Vec::new();
            log.take(SAID).read_to_end(&mut bytes).await?;
            std::io::Result::Ok(bytes)
        };
        let bytes = read.await.unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Kill a process the supervisor gave up on.
    async fn kill(&self, process: Option<Process>) {
        if let Some(mut process) = process {
            let _ = process.child.start_kill();
            let _ = process.child.wait().await;
        }
    }

    /// End a process after `failure`: one that died says how, any other is
    /// killed.
    async fn end(&self, process: Option<Process>, failure: &Failure) -> Exit {
        if matches!(failure, Failure::Died) {
            return self.ended(process).await;
        }
        self.kill(process).await;
        Exit::default()
    }

    /// How a process that closed its pipe ended. It gets a moment to exit
    /// on its own, so its exit code or signal is its own; if it does not,
    /// it is killed and the cause stays unknown.
    async fn ended(&self, process: Option<Process>) -> Exit {
        let Some(mut process) = process else {
            return Exit::default();
        };
        match timeout(Duration::from_secs(1), process.child.wait()).await {
            Ok(Ok(status)) => Exit::of(status),
            _ => {
                self.kill(Some(process)).await;
                Exit::default()
            }
        }
    }

    /// Send one request and read its reply.
    async fn exchange(
        process: &mut Process,
        id: u64,
        method: &str,
        params: Value,
    ) -> Result<Reply, Failure> {
        frame::write(&mut process.stdin, &rpc::request(id, method, params))
            .await
            .map_err(|_| Failure::Died)?;
        match frame::read(&mut process.stdout).await {
            Ok(Some(message)) => rpc::parse_response(id, &message).map_err(Failure::Protocol),
            Ok(None) => Err(Failure::Died),
            Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
                Err(Failure::Protocol(err.to_string()))
            }
            Err(_) => Err(Failure::Died),
        }
    }

    async fn call(
        &self,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value, WorkerError> {
        let worker = self.spec.name.clone();
        self.record().used = Some(Instant::now());
        // Subscribed before waiting for the worker, so a cancel that comes
        // while this call waits stops it too.
        let mut cancelled = self.cancel.subscribe();
        let cancelled_error = || WorkerError::Cancelled {
            worker: worker.clone(),
            method: method.to_string(),
        };
        // The wait for the worker gives way to a cancel. A call waits behind
        // the running call, or behind a heartbeat for at most its
        // health_limit.
        let mut guard = tokio::select! {
            guard = self.process.lock() => guard,
            _ = cancelled.changed() => return Err(cancelled_error()),
        };
        if self.record().stopped {
            return Err(WorkerError::Stopped { worker });
        }
        if cancelled.has_changed().unwrap_or(false) {
            return Err(cancelled_error());
        }
        if guard.is_none() {
            let next_start = self.record().next_start;
            if let Some(at) = next_start {
                tokio::select! {
                    () = sleep_until(at) => {}
                    _ = cancelled.changed() => return Err(cancelled_error()),
                }
            }
            // A shutdown during the back-off starts nothing.
            if self.record().stopped {
                return Err(WorkerError::Stopped { worker });
            }
            match self.start().await {
                Ok(process) => *guard = Some(process),
                Err(err) => {
                    self.failed();
                    self.tell(&err).await;
                    return Err(err);
                }
            }
        }
        let Some(process) = guard.as_mut() else {
            return Err(WorkerError::Stopped { worker });
        };
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let outcome = tokio::select! {
            reply = Self::exchange(process, id, method, params) => reply,
            () = sleep(limit) => Err(Failure::TimedOut),
            _ = cancelled.changed() => Err(Failure::Cancelled),
        };
        self.record().used = Some(Instant::now());
        let method = method.to_string();
        match outcome {
            Ok(Reply::Result(value)) => {
                self.succeeded();
                if method == "health" {
                    self.record().health = Some(value.clone());
                }
                Ok(value)
            }
            Ok(Reply::Error(err)) => {
                // The worker is fine; the tool failed.
                self.succeeded();
                Err(WorkerError::Rpc {
                    worker,
                    method,
                    code: err.code,
                    message: err.message,
                    data: err.data,
                })
            }
            Err(failure) => {
                let exit = self.end(guard.take(), &failure).await;
                if matches!(failure, Failure::Cancelled) {
                    self.ended_on_purpose();
                } else {
                    self.failed();
                }
                let err = failure.error(worker, method, exit, limit);
                self.tell(&err).await;
                Err(err)
            }
        }
    }

    /// One heartbeat: check an idle worker, or start it again after a
    /// failure once its back-off has passed. A busy worker is left alone;
    /// its call's own time limit watches it.
    async fn beat(&self) {
        let Ok(mut guard) = self.process.try_lock() else {
            return;
        };
        let (stopped, starts, next_start) = {
            let record = self.record();
            (record.stopped, record.starts, record.next_start)
        };
        if stopped {
            return;
        }
        if self.rests() {
            if let Some(process) = guard.take() {
                self.quit(process).await;
                self.ended_on_purpose();
            }
            return;
        }
        let Some(process) = guard.as_mut() else {
            // Kept warm: only a worker that ran before starts again.
            let due = next_start.is_none_or(|at| Instant::now() >= at);
            if starts > 0 && due {
                match self.start().await {
                    Ok(process) => *guard = Some(process),
                    Err(err) => {
                        self.failed();
                        self.tell(&err).await;
                    }
                }
            }
            return;
        };
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let limit = self.spec.health_limit;
        let health = timeout(limit, Self::exchange(process, id, "health", json!({}))).await;
        // A worker that does not answer health, or answers it with an
        // error, is not fit for the next call.
        let failure = match health {
            Ok(Ok(Reply::Result(value))) => {
                self.record().health = Some(value);
                return;
            }
            Ok(Ok(Reply::Error(err))) => {
                Failure::Protocol(format!("health answered an error: {}", err.message))
            }
            Ok(Err(failure)) => failure,
            Err(_) => Failure::TimedOut,
        };
        let exit = self.end(guard.take(), &failure).await;
        self.failed();
        let err = failure.error(self.spec.name.clone(), "health".into(), exit, limit);
        self.tell(&err).await;
    }

    async fn shutdown(&self) {
        self.record().stopped = true;
        // A running call is cancelled rather than waited for.
        self.cancel.send_modify(|n| *n += 1);
        let mut guard = self.process.lock().await;
        if let Some(process) = guard.take() {
            self.quit(process).await;
        }
        let mut record = self.record();
        record.running = false;
        record.pid = None;
    }
}

/// The workers of one session.
pub struct Supervisor {
    slots: BTreeMap<String, Arc<Slot>>,
    heartbeats: Vec<JoinHandle<()>>,
    on_failure: Arc<OnceLock<OnFailure>>,
}

impl Supervisor {
    /// A supervisor for these workers. None starts until its first call.
    /// The heartbeats run as Tokio tasks, so this is called inside a Tokio
    /// runtime.
    pub fn new(specs: impl IntoIterator<Item = WorkerSpec>) -> Self {
        let mut slots = BTreeMap::new();
        let mut heartbeats = Vec::new();
        let on_failure = Arc::new(OnceLock::new());
        for spec in specs {
            let (cancel, _) = watch::channel(0);
            let every = spec.heartbeat_every;
            let slot = Arc::new(Slot {
                spec,
                process: Mutex::new(None),
                record: std::sync::Mutex::new(Record::default()),
                cancel,
                next_id: AtomicU64::new(1),
                on_failure: Arc::clone(&on_failure),
            });
            if !every.is_zero() {
                let beat = Arc::clone(&slot);
                heartbeats.push(tokio::spawn(async move {
                    loop {
                        sleep(every).await;
                        beat.beat().await;
                    }
                }));
            }
            slots.insert(slot.spec.name.clone(), slot);
        }
        Self {
            slots,
            heartbeats,
            on_failure,
        }
    }

    /// Calls `told` for each worker that crashes, runs out of time, breaks
    /// the protocol or does not start, also when a retry or the heartbeat
    /// makes good for it. `told` also gets the end of what the worker wrote
    /// to its log file since it started. It is set once; it runs on the
    /// call's own task, so it is quick.
    pub fn on_failure(&self, told: impl Fn(&WorkerError, &str) + Send + Sync + 'static) {
        let _ = self.on_failure.set(Box::new(told));
    }

    fn slot(&self, worker: &str) -> Result<&Arc<Slot>, WorkerError> {
        self.slots.get(worker).ok_or_else(|| WorkerError::Unknown {
            worker: worker.to_string(),
        })
    }

    /// The workers' names, in order.
    pub fn workers(&self) -> impl Iterator<Item = &str> {
        self.slots.keys().map(String::as_str)
    }

    /// Call a method with the worker's own time limit.
    pub async fn call(
        &self,
        worker: &str,
        method: &str,
        params: Value,
    ) -> Result<Value, WorkerError> {
        let slot = self.slot(worker)?;
        slot.call(method, params, slot.spec.call_limit).await
    }

    /// Call a method with a time limit of its own.
    pub async fn call_with_limit(
        &self,
        worker: &str,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value, WorkerError> {
        self.slot(worker)?.call(method, params, limit).await
    }

    /// Call a method, and once more on a fresh worker if the first worker
    /// died, ran out of time or broke the protocol. Rebuilds are
    /// deterministic, so a second failure is the call's own; the core then
    /// reports it at its feature (architecture, "Runtime processes"). A
    /// cancelled call is not retried.
    pub async fn call_with_retry(
        &self,
        worker: &str,
        method: &str,
        params: Value,
    ) -> Result<Value, WorkerError> {
        let limit = self.slot(worker)?.spec.call_limit;
        self.retry_with_limit(worker, method, params, limit).await
    }

    /// As [`Supervisor::call_with_retry`], with a time limit of its own for
    /// each try.
    pub async fn retry_with_limit(
        &self,
        worker: &str,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value, WorkerError> {
        let slot = self.slot(worker)?;
        match slot.call(method, params.clone(), limit).await {
            Err(err) if err.restarted() && !matches!(err, WorkerError::Cancelled { .. }) => {
                slot.call(method, params, limit).await
            }
            other => other,
        }
    }

    /// Stop the worker's running call by killing the worker: the stop
    /// button, or a newer edit. A kernel call cannot be stopped any other
    /// way. A call that is waiting for the worker is stopped too.
    pub fn cancel(&self, worker: &str) -> Result<(), WorkerError> {
        self.slot(worker)?.cancel.send_modify(|n| *n += 1);
        Ok(())
    }

    pub fn status(&self, worker: &str) -> Option<WorkerStatus> {
        let slot = self.slots.get(worker)?;
        let record = slot.record();
        Some(WorkerStatus {
            running: record.running,
            pid: record.pid,
            starts: record.starts,
            failures_in_row: record.failures_in_row,
        })
    }

    /// The worker's last answer to `health`, by a call or the heartbeat:
    /// its versions and the kernel's state. `None` until a worker that has
    /// just started gave its first.
    pub fn health(&self, worker: &str) -> Option<Value> {
        self.slots.get(worker)?.record().health.clone()
    }

    /// Stop every worker: ask it to shut down, and kill it if it does not.
    pub async fn shutdown(&self) {
        for handle in &self.heartbeats {
            handle.abort();
        }
        for slot in self.slots.values() {
            slot.shutdown().await;
        }
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        // The processes go with their handles (kill_on_drop).
        for handle in &self.heartbeats {
            handle.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_up_to_its_limit() {
        let spec = WorkerSpec::new("geometry", "worker");
        assert_eq!(spec.backoff(0), Duration::ZERO);
        assert_eq!(spec.backoff(1), Duration::from_millis(200));
        assert_eq!(spec.backoff(2), Duration::from_millis(400));
        assert_eq!(spec.backoff(4), Duration::from_millis(1600));
        assert_eq!(spec.backoff(7), Duration::from_secs(10));
        assert_eq!(spec.backoff(u32::MAX), Duration::from_secs(10));
    }
}
