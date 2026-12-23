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
//!   fresh one after a back-off.
//! - A worker holds no model between calls (AD-15): every call carries what
//!   it needs, so a restarted worker needs nothing restored, and the core's
//!   journal keeps every edit (NF-08).
//! - One call at a time per worker; the R2 pool runs parts in parallel.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::BufReader;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, sleep_until, timeout};

/// Windows: start a console program without a console window.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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

struct Slot {
    spec: WorkerSpec,
    /// Held for the whole of a call, so a worker has one call at a time.
    process: Mutex<Option<Process>>,
    record: std::sync::Mutex<Record>,
    /// Bumped by [`Supervisor::cancel`]; a call that sees it change stops.
    cancel: watch::Sender<u64>,
    next_id: AtomicU64,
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
        command.creation_flags(CREATE_NO_WINDOW);
        let mut child = command.spawn().map_err(start_error)?;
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
        Ok(Process {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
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

    /// Kill a process the supervisor gave up on.
    async fn kill(&self, process: Option<Process>) {
        if let Some(mut process) = process {
            let _ = process.child.start_kill();
            let _ = process.child.wait().await;
        }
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
        let method = method.to_string();
        match outcome {
            Ok(Reply::Result(value)) => {
                self.succeeded();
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
                let process = guard.take();
                let exit = match failure {
                    Failure::Died => self.ended(process).await,
                    _ => {
                        self.kill(process).await;
                        Exit::default()
                    }
                };
                self.failed();
                Err(match failure {
                    Failure::Died => WorkerError::Crashed {
                        worker,
                        method,
                        code: exit.code,
                        signal: exit.signal,
                    },
                    Failure::Protocol(message) => WorkerError::Protocol { worker, message },
                    Failure::TimedOut => WorkerError::TimedOut {
                        worker,
                        method,
                        limit,
                    },
                    Failure::Cancelled => WorkerError::Cancelled { worker, method },
                })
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
        let Some(process) = guard.as_mut() else {
            // Kept warm: only a worker that ran before starts again.
            let due = next_start.is_none_or(|at| Instant::now() >= at);
            if starts > 0 && due {
                match self.start().await {
                    Ok(process) => *guard = Some(process),
                    Err(_) => self.failed(),
                }
            }
            return;
        };
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let health = timeout(
            self.spec.health_limit,
            Self::exchange(process, id, "health", json!({})),
        )
        .await;
        // A worker that does not answer health, or answers it with an
        // error, is not fit for the next call.
        if !matches!(health, Ok(Ok(Reply::Result(_)))) {
            self.kill(guard.take()).await;
            self.failed();
        }
    }

    async fn shutdown(&self) {
        self.record().stopped = true;
        // A running call is cancelled rather than waited for.
        self.cancel.send_modify(|n| *n += 1);
        let mut guard = self.process.lock().await;
        if let Some(process) = guard.as_mut() {
            let id = self.next_id.fetch_add(1, Ordering::Relaxed);
            let _ = timeout(
                self.spec.health_limit,
                Self::exchange(process, id, "shutdown", json!({})),
            )
            .await;
            if let Some(mut process) = guard.take()
                && timeout(self.spec.health_limit, process.child.wait())
                    .await
                    .is_err()
            {
                self.kill(Some(process)).await;
            }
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
}

impl Supervisor {
    /// A supervisor for these workers. None starts until its first call.
    /// The heartbeats run as Tokio tasks, so this is called inside a Tokio
    /// runtime.
    pub fn new(specs: impl IntoIterator<Item = WorkerSpec>) -> Self {
        let mut slots = BTreeMap::new();
        let mut heartbeats = Vec::new();
        for spec in specs {
            let (cancel, _) = watch::channel(0);
            let every = spec.heartbeat_every;
            let slot = Arc::new(Slot {
                spec,
                process: Mutex::new(None),
                record: std::sync::Mutex::new(Record::default()),
                cancel,
                next_id: AtomicU64::new(1),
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
        Self { slots, heartbeats }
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
        match self.call(worker, method, params.clone()).await {
            Err(err) if err.restarted() && !matches!(err, WorkerError::Cancelled { .. }) => {
                self.call(worker, method, params).await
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
