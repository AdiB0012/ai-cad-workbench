//! ACW-70 (NF-04, NF-08): the supervisor against a real worker process.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use acw_workers::rpc::code;
use acw_workers::{Supervisor, WorkerError, WorkerSpec};
use serde_json::json;

fn spec(name: &str) -> WorkerSpec {
    let mut spec = WorkerSpec::new(name, env!("CARGO_BIN_EXE_acw-test-worker"));
    spec.call_limit = Duration::from_secs(10);
    spec.heartbeat_every = Duration::ZERO;
    spec.backoff_first = Duration::from_millis(20);
    spec.backoff_max = Duration::from_millis(200);
    spec
}

fn one(spec: WorkerSpec) -> Supervisor {
    Supervisor::new([spec])
}

async fn pid(sup: &Supervisor, worker: &str) -> u64 {
    let health = sup.call(worker, "health", json!({})).await.unwrap();
    health["pid"].as_u64().unwrap()
}

#[tokio::test]
async fn a_worker_starts_on_its_first_call() {
    let sup = one(spec("geometry"));
    let before = sup.status("geometry").unwrap();
    assert!(!before.running);
    assert_eq!(before.starts, 0);
    let echo = sup
        .call("geometry", "echo", json!({"a": [1, 2]}))
        .await
        .unwrap();
    assert_eq!(echo, json!({"a": [1, 2]}));
    let after = sup.status("geometry").unwrap();
    assert!(after.running);
    assert_eq!(after.starts, 1);
    assert!(after.pid.is_some());
    sup.shutdown().await;
}

/// NF-13: a key in this process's environment stays out of the worker's.
/// `CARGO_MANIFEST_DIR` stands for it: cargo sets it for every test.
#[tokio::test]
async fn a_hidden_variable_does_not_reach_the_worker() {
    let name = "CARGO_MANIFEST_DIR";
    assert!(std::env::var_os(name).is_some());
    let mut hiding = spec("hiding");
    hiding.hidden_env = vec![name.into()];
    let sup = Supervisor::new([spec("open"), hiding]);
    let ask = json!({ "name": name });
    let open = sup.call("open", "has_env", ask.clone()).await.unwrap();
    let hidden = sup.call("hiding", "has_env", ask).await.unwrap();
    assert_eq!((open, hidden), (json!(true), json!(false)));
    sup.shutdown().await;
}

/// NF-03: a worker in the background gets little of a processor core that
/// another program wants. On Windows its priority class says so.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_worker_in_the_background_gives_way() {
    let mut behind = spec("behind");
    behind.gives_way = true;
    let sup = Supervisor::new([spec("first"), behind]);
    let mut nice = Vec::new();
    for worker in ["first", "behind"] {
        let id = i32::try_from(pid(&sup, worker).await).unwrap();
        let id = rustix::process::Pid::from_raw(id);
        nice.push(rustix::process::getpriority_process(id).unwrap());
    }
    assert!(nice[1] > nice[0], "{nice:?}");
    sup.shutdown().await;
}

/// NF-04: tool-call overhead without geometry work is under 50 ms.
#[tokio::test]
async fn a_warm_call_is_far_below_50_ms() {
    let sup = one(spec("geometry"));
    pid(&sup, "geometry").await;
    let runs = 200u32;
    let start = Instant::now();
    for _ in 0..runs {
        sup.call("geometry", "health", json!({})).await.unwrap();
    }
    let per_call = start.elapsed() / runs;
    println!("NF-04: worker round trip per call: {per_call:?}");
    assert!(per_call < Duration::from_millis(50), "{per_call:?}");
    sup.shutdown().await;
}

/// NF-08: a worker killed in the middle of a call comes back, and the next
/// call works on a fresh process.
#[tokio::test]
async fn a_worker_that_dies_mid_call_is_restarted() {
    let sup = one(spec("geometry"));
    let first = pid(&sup, "geometry").await;
    let err = sup
        .call("geometry", "crash", json!({"code": 3}))
        .await
        .unwrap_err();
    match &err {
        WorkerError::Crashed { method, code, .. } => {
            assert_eq!(method, "crash");
            assert_eq!(*code, Some(3));
        }
        other => panic!("{other:?}"),
    }
    assert!(err.restarted());
    assert!(!sup.status("geometry").unwrap().running);
    let second = pid(&sup, "geometry").await;
    assert_ne!(first, second);
    let status = sup.status("geometry").unwrap();
    assert_eq!((status.starts, status.failures_in_row), (2, 0));
    sup.shutdown().await;
}

#[tokio::test]
async fn a_call_past_its_limit_is_stopped() {
    let sup = one(spec("geometry"));
    let started = Instant::now();
    let err = sup
        .call_with_limit(
            "geometry",
            "sleep",
            json!({"ms": 5000}),
            Duration::from_millis(100),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, WorkerError::TimedOut { .. }), "{err:?}");
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(err.to_string().contains("longer than 0.1 s"), "{err}");
    // The next call gets a fresh worker.
    assert_eq!(
        sup.call("geometry", "sleep", json!({"ms": 1}))
            .await
            .unwrap(),
        json!({"slept_ms": 1})
    );
    sup.shutdown().await;
}

/// A part's print checks may take longer than the worker's other calls.
#[tokio::test]
async fn a_retried_call_can_have_a_limit_of_its_own() {
    let mut quick = spec("geometry");
    quick.call_limit = Duration::from_millis(100);
    let sup = one(quick);
    let sleep = || json!({"ms": 400});
    let err = sup.call_with_retry("geometry", "sleep", sleep()).await;
    assert!(matches!(err, Err(WorkerError::TimedOut { .. })), "{err:?}");
    assert_eq!(
        sup.retry_with_limit("geometry", "sleep", sleep(), Duration::from_secs(10))
            .await
            .unwrap(),
        json!({"slept_ms": 400})
    );
    sup.shutdown().await;
}

#[tokio::test]
async fn cancel_kills_the_running_call() {
    let sup = std::sync::Arc::new(one(spec("geometry")));
    let first = pid(&sup, "geometry").await;
    let running = {
        let sup = std::sync::Arc::clone(&sup);
        tokio::spawn(async move { sup.call("geometry", "sleep", json!({"ms": 5000})).await })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    sup.cancel("geometry").unwrap();
    let err = running.await.unwrap().unwrap_err();
    assert!(matches!(err, WorkerError::Cancelled { .. }), "{err:?}");
    assert_ne!(pid(&sup, "geometry").await, first);
    sup.shutdown().await;
}

/// Checks that an edit overtakes are cancelled again and again (ACW-191):
/// a back-off that grew with each would hold up the last one.
#[tokio::test]
async fn a_cancelled_call_is_no_failure_and_brings_no_back_off() {
    let mut slow = spec("checks");
    slow.backoff_first = Duration::from_secs(30);
    slow.backoff_max = Duration::from_secs(30);
    let sup = std::sync::Arc::new(one(slow));
    for starts in 1..=3 {
        let running = {
            let sup = std::sync::Arc::clone(&sup);
            tokio::spawn(async move { sup.call("checks", "sleep", json!({"ms": 5000})).await })
        };
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(sup.status("checks").unwrap().running);
        sup.cancel("checks").unwrap();
        let err = running.await.unwrap().unwrap_err();
        assert!(matches!(err, WorkerError::Cancelled { .. }), "{err:?}");
        let status = sup.status("checks").unwrap();
        assert_eq!((status.starts, status.failures_in_row), (starts, 0));
        assert!(!status.running && status.pid.is_none());
    }
    sup.shutdown().await;
}

/// One worker's running call holds up no other worker, and cancelling it
/// leaves the other alone (AD-12, ACW-191).
#[tokio::test]
async fn two_workers_run_side_by_side() {
    let sup = std::sync::Arc::new(Supervisor::new([spec("geometry"), spec("checks")]));
    let geometry = pid(&sup, "geometry").await;
    assert_eq!(sup.status("checks").unwrap().starts, 0);
    let running = {
        let sup = std::sync::Arc::clone(&sup);
        tokio::spawn(async move { sup.call("checks", "sleep", json!({"ms": 5000})).await })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    let asked = Instant::now();
    assert_eq!(pid(&sup, "geometry").await, geometry);
    assert!(asked.elapsed() < Duration::from_secs(1));
    sup.cancel("checks").unwrap();
    assert!(running.await.unwrap().is_err());
    assert_eq!(pid(&sup, "geometry").await, geometry);
    sup.shutdown().await;
}

#[tokio::test]
async fn a_cancel_does_not_reach_a_later_call() {
    let sup = one(spec("geometry"));
    sup.cancel("geometry").unwrap();
    assert!(sup.call("geometry", "health", json!({})).await.is_ok());
    sup.shutdown().await;
}

#[tokio::test]
async fn stray_output_is_a_protocol_error_never_a_reply() {
    let sup = one(spec("geometry"));
    let first = pid(&sup, "geometry").await;
    let err = sup
        .call("geometry", "garbage", json!({}))
        .await
        .unwrap_err();
    assert!(matches!(err, WorkerError::Protocol { .. }), "{err:?}");
    assert_ne!(pid(&sup, "geometry").await, first);

    let err = sup
        .call("geometry", "wrong_id", json!({}))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("came while"), "{err}");
    sup.shutdown().await;
}

#[tokio::test]
async fn a_tool_error_keeps_the_worker() {
    let sup = one(spec("geometry"));
    let first = pid(&sup, "geometry").await;
    let err = sup.call("geometry", "fail", json!({})).await.unwrap_err();
    let WorkerError::Rpc { code, data, .. } = &err else {
        panic!("{err:?}");
    };
    assert_eq!(*code, code::TOOL_FAILED);
    assert_eq!(data.as_ref().unwrap()["code"], "KERNEL_FAILED");
    assert!(!err.restarted());
    assert_eq!(pid(&sup, "geometry").await, first);

    let err = sup.call("geometry", "drill", json!({})).await.unwrap_err();
    assert!(matches!(
        err,
        WorkerError::Rpc {
            code: code::METHOD_NOT_FOUND,
            ..
        }
    ));
    sup.shutdown().await;
}

#[tokio::test]
async fn a_crash_is_retried_once_on_a_fresh_worker() {
    let dir = std::env::temp_dir().join(format!("acw-workers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let marker = dir.join("crash_once");
    let _ = std::fs::remove_file(&marker);
    let sup = one(spec("geometry"));
    let params = json!({ "marker": marker.to_string_lossy() });
    let reply = sup
        .call_with_retry("geometry", "crash_once", params)
        .await
        .unwrap();
    assert_eq!(reply, json!({"second_try": true}));
    assert_eq!(sup.status("geometry").unwrap().starts, 2);
    // A second failure is the call's own and comes back.
    let err = sup
        .call_with_retry("geometry", "crash", json!({"code": 4}))
        .await
        .unwrap_err();
    assert!(
        matches!(err, WorkerError::Crashed { code: Some(4), .. }),
        "{err:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
    sup.shutdown().await;
}

#[tokio::test]
async fn a_worker_that_cannot_start_backs_off() {
    let mut missing = spec("geometry");
    missing.program = "/nonexistent/acw-worker".into();
    let sup = one(missing);
    let err = sup.call("geometry", "health", json!({})).await.unwrap_err();
    assert!(matches!(err, WorkerError::Start { .. }), "{err:?}");
    assert_eq!(sup.status("geometry").unwrap().failures_in_row, 1);
    // The second try waits out the back-off first.
    let started = Instant::now();
    assert!(sup.call("geometry", "health", json!({})).await.is_err());
    assert!(started.elapsed() >= Duration::from_millis(15));
    assert_eq!(sup.status("geometry").unwrap().failures_in_row, 2);
}

#[tokio::test]
async fn the_heartbeat_restarts_a_worker_that_stopped_answering() {
    let mut beating = spec("geometry");
    beating.heartbeat_every = Duration::from_millis(50);
    beating.health_limit = Duration::from_millis(100);
    let sup = one(beating);
    let first = pid(&sup, "geometry").await;
    sup.call("geometry", "stall_health", json!({}))
        .await
        .unwrap();
    // The heartbeat finds it stalled, kills it and, kept warm, starts it
    // again without waiting for a call.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let status = sup.status("geometry").unwrap();
        if status.running && status.starts >= 2 {
            break;
        }
        assert!(Instant::now() < deadline, "{status:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_ne!(pid(&sup, "geometry").await, first);
    sup.shutdown().await;
}

/// AD-12: a worker that is not always needed gives its memory back, and is
/// there again for its next call.
#[tokio::test]
async fn a_worker_without_calls_ends_and_starts_again_for_the_next() {
    let mut idle = spec("geometry-2");
    idle.heartbeat_every = Duration::from_millis(20);
    idle.rest_after = Some(Duration::from_millis(300));
    let mut warm = spec("geometry");
    warm.heartbeat_every = Duration::from_millis(20);
    let sup = Supervisor::new([idle, warm]);
    let first = pid(&sup, "geometry-2").await;
    let kept = pid(&sup, "geometry").await;
    // A call that takes longer than that is no time without one.
    let long = sup.call("geometry-2", "sleep", json!({"ms": 500})).await;
    long.unwrap();
    assert_eq!(sup.status("geometry-2").unwrap().pid, Some(first as u32));
    let deadline = Instant::now() + Duration::from_secs(5);
    while sup.status("geometry-2").unwrap().running {
        assert!(Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The heartbeat leaves it alone, and it has not failed.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let status = sup.status("geometry-2").unwrap();
    assert!(!status.running && status.starts == 1, "{status:?}");
    assert_eq!(status.failures_in_row, 0);
    assert_ne!(pid(&sup, "geometry-2").await, first);
    // One without such a limit stays.
    assert_eq!(pid(&sup, "geometry").await, kept);
    sup.shutdown().await;
}

#[tokio::test]
async fn one_call_at_a_time_per_worker() {
    let sup = std::sync::Arc::new(one(spec("geometry")));
    pid(&sup, "geometry").await;
    let started = Instant::now();
    let calls: Vec<_> = (0..3)
        .map(|_| {
            let sup = std::sync::Arc::clone(&sup);
            tokio::spawn(async move { sup.call("geometry", "sleep", json!({"ms": 100})).await })
        })
        .collect();
    for call in calls {
        call.await.unwrap().unwrap();
    }
    assert!(started.elapsed() >= Duration::from_millis(300));
    sup.shutdown().await;
}

#[tokio::test]
async fn the_supervisor_runs_a_list_of_workers() {
    let sup = Supervisor::new([spec("geometry"), spec("analysis")]);
    assert_eq!(sup.workers().collect::<Vec<_>>(), ["analysis", "geometry"]);
    let a = pid(&sup, "geometry").await;
    let b = pid(&sup, "analysis").await;
    assert_ne!(a, b);
    // One crashing leaves the other alone.
    let _ = sup.call("analysis", "crash", json!({"code": 1})).await;
    assert_eq!(pid(&sup, "geometry").await, a);
    let err = sup.call("sandbox", "health", json!({})).await.unwrap_err();
    assert!(matches!(err, WorkerError::Unknown { .. }));
    sup.shutdown().await;
}

#[tokio::test]
async fn shutdown_stops_every_worker() {
    let sup = one(spec("geometry"));
    pid(&sup, "geometry").await;
    sup.shutdown().await;
    let status = sup.status("geometry").unwrap();
    assert!(!status.running);
    let err = sup.call("geometry", "health", json!({})).await.unwrap_err();
    assert!(matches!(err, WorkerError::Stopped { .. }), "{err:?}");
}

#[tokio::test]
async fn the_worker_log_gets_its_standard_error() {
    let dir = std::env::temp_dir().join(format!("acw-workers-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut logged = spec("geometry");
    let log = dir.join("logs/geometry.log");
    logged.log_file = Some(log.clone());
    let sup = one(logged);
    sup.call("geometry", "log", json!({"text": "kernel says hello"}))
        .await
        .unwrap();
    sup.shutdown().await;
    let text = std::fs::read_to_string(&log).unwrap();
    assert_eq!(text, "kernel says hello\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A worker killed by a signal says so: a kernel crash or the
/// out-of-memory killer is the likeliest way a geometry worker dies.
#[cfg(unix)]
#[tokio::test]
async fn a_worker_killed_by_a_signal_names_it() {
    let sup = one(spec("geometry"));
    let err = sup.call("geometry", "abort", json!({})).await.unwrap_err();
    assert!(
        matches!(
            err,
            WorkerError::Crashed {
                code: None,
                signal: Some(6),
                ..
            }
        ),
        "{err:?}"
    );
    assert!(err.to_string().ends_with("(signal 6)"), "{err}");
    sup.shutdown().await;
}

/// A cancel reaches a call that waits out the back-off, and no worker is
/// started for it; a shutdown during the wait starts nothing either.
#[tokio::test]
async fn a_cancel_or_shutdown_stops_the_back_off_wait() {
    let mut slow = spec("geometry");
    slow.backoff_first = Duration::from_secs(30);
    slow.backoff_max = Duration::from_secs(30);
    let sup = std::sync::Arc::new(one(slow));
    let _ = sup.call("geometry", "crash", json!({"code": 1})).await;
    assert_eq!(sup.status("geometry").unwrap().starts, 1);

    let waiting = {
        let sup = std::sync::Arc::clone(&sup);
        tokio::spawn(async move { sup.call("geometry", "health", json!({})).await })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    let started = Instant::now();
    sup.cancel("geometry").unwrap();
    let err = waiting.await.unwrap().unwrap_err();
    assert!(matches!(err, WorkerError::Cancelled { .. }), "{err:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(sup.status("geometry").unwrap().starts, 1);

    let waiting = {
        let sup = std::sync::Arc::clone(&sup);
        tokio::spawn(async move { sup.call("geometry", "health", json!({})).await })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    sup.shutdown().await;
    let err = waiting.await.unwrap().unwrap_err();
    assert!(
        matches!(
            err,
            WorkerError::Cancelled { .. } | WorkerError::Stopped { .. }
        ),
        "{err:?}"
    );
    assert_eq!(sup.status("geometry").unwrap().starts, 1);
}

type Told = std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>;

/// Keeps what the supervisor tells about failures: the error and what the
/// worker said.
fn told(sup: &Supervisor) -> Told {
    let told = Told::default();
    let keep = std::sync::Arc::clone(&told);
    sup.on_failure(move |err, said| {
        keep.lock()
            .unwrap()
            .push((err.to_string(), said.to_owned()));
    });
    told
}

/// ACW-158: the retry hides a first crash from the caller. The app's error
/// log gets it all the same, with what the worker wrote since it started,
/// and nothing from the one before it.
#[tokio::test]
async fn a_failure_a_retry_hides_is_told_with_the_workers_last_words() {
    let dir = std::env::temp_dir().join(format!("acw-workers-told-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut logged = spec("geometry");
    logged.log_file = Some(dir.join("geometry.log"));
    let sup = one(logged);
    let told = told(&sup);
    let say = |text: &'static str| sup.call("geometry", "log", json!({ "text": text }));
    say("in the first worker").await.unwrap();
    let marker = json!({ "marker": dir.join("crash_once").to_string_lossy() });
    sup.call_with_retry("geometry", "crash_once", marker)
        .await
        .unwrap();
    say("in the second worker").await.unwrap();
    sup.call("geometry", "crash", json!({"code": 4}))
        .await
        .unwrap_err();
    let told = told.lock().unwrap().clone();
    let died = |method: &str, code: u8| {
        format!("the geometry worker died during {method} (exit code {code})")
    };
    assert_eq!(
        told,
        [
            (died("crash_once", 3), "in the first worker\n".to_owned()),
            (died("crash", 4), "in the second worker\n".to_owned()),
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
    sup.shutdown().await;
}

/// The log then still ends with what the worker before it wrote.
#[tokio::test]
async fn a_worker_that_does_not_start_is_told_without_the_words_of_another() {
    let program = std::path::Path::new(env!("CARGO_BIN_EXE_acw-test-worker"));
    let link = program.with_file_name(format!("acw-gone-{}.exe", std::process::id()));
    let _ = std::fs::remove_file(&link);
    std::fs::hard_link(program, &link).unwrap();
    let dir = std::env::temp_dir().join(format!("acw-workers-gone-{}", std::process::id()));
    let mut gone = spec("geometry");
    gone.program = link.clone();
    gone.log_file = Some(dir.join("geometry.log"));
    let sup = one(gone);
    let told = told(&sup);
    sup.call("geometry", "log", json!({"text": "the last words"}))
        .await
        .unwrap();
    sup.call("geometry", "crash", json!({"code": 4}))
        .await
        .unwrap_err();
    std::fs::remove_file(&link).unwrap();
    let err = sup.call("geometry", "health", json!({})).await.unwrap_err();
    assert!(matches!(err, WorkerError::Start { .. }), "{err:?}");
    let said: Vec<String> = told.lock().unwrap().iter().map(|t| t.1.clone()).collect();
    assert_eq!(said, ["the last words\n", ""]);
    let _ = std::fs::remove_dir_all(&dir);
    sup.shutdown().await;
}

#[tokio::test]
async fn a_worker_the_heartbeat_replaces_is_told_and_a_cancelled_call_is_not() {
    let mut beating = spec("geometry");
    beating.heartbeat_every = Duration::from_millis(50);
    beating.health_limit = Duration::from_millis(100);
    let sup = std::sync::Arc::new(one(beating));
    let told = told(&sup);
    let first = pid(&sup, "geometry").await;
    assert_eq!(sup.health("geometry").unwrap()["pid"], first);
    let running = {
        let sup = std::sync::Arc::clone(&sup);
        tokio::spawn(async move { sup.call("geometry", "sleep", json!({"ms": 5000})).await })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    sup.cancel("geometry").unwrap();
    assert!(running.await.unwrap().is_err());
    assert_eq!(told.lock().unwrap().len(), 0);
    sup.call("geometry", "stall_health", json!({}))
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while told.lock().unwrap().is_empty() {
        assert!(Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (err, said) = told.lock().unwrap()[0].clone();
    assert!(err.contains("longer than 0.1 s for health"), "{err}");
    assert_eq!(said, "");
    sup.shutdown().await;
}
