//! A worker that does no geometry, for the supervisor's tests and as the
//! reference for the wire format.
//!
//! Methods:
//! - `health`: `{"ok": true, "pid": <process id>}`
//! - `shutdown`: answers, then exits
//! - `echo`: returns its params
//! - `sleep` `{"ms": n}`: answers after n milliseconds
//! - `crash` `{"code": n}`: exits with code n without answering
//! - `crash_once` `{"marker": path}`: crashes unless the marker file
//!   exists, and leaves the marker behind
//! - `garbage`: prints a stray line on the pipe, then answers
//! - `wrong_id`: answers with another request's id
//! - `fail`: answers with a tool error whose data names `KERNEL_FAILED`
//! - `stall_health`: answers; every later `health` never answers
//! - `log` `{"text": t}`: writes t to standard error, then answers
//! - `abort`: ends the process with a signal on Unix (SIGABRT)

use std::process::ExitCode;
use std::time::Duration;

use acw_workers::{frame, rpc};
use serde_json::{Value, json};
use tokio::io::{AsyncWriteExt, BufReader};

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let mut input = BufReader::new(tokio::io::stdin());
    let mut output = tokio::io::stdout();
    let mut health_stalls = false;
    loop {
        let message = match frame::read(&mut input).await {
            Ok(Some(message)) => message,
            Ok(None) => return ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("test worker: {err}");
                return ExitCode::from(2);
            }
        };
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").cloned().unwrap_or(json!({}));
        let number = |key: &str| params.get(key).and_then(Value::as_u64).unwrap_or(0);
        let reply = match method {
            "health" if health_stalls => {
                tokio::time::sleep(Duration::from_secs(3600)).await;
                continue;
            }
            "health" => rpc::result(&id, json!({ "ok": true, "pid": std::process::id() })),
            "shutdown" => {
                let _ = frame::write(&mut output, &rpc::result(&id, json!({}))).await;
                return ExitCode::SUCCESS;
            }
            "echo" => rpc::result(&id, params),
            // Whether the worker has the variable `name`.
            "has_env" => rpc::result(
                &id,
                Value::Bool(
                    params["name"]
                        .as_str()
                        .is_some_and(|n| std::env::var_os(n).is_some()),
                ),
            ),
            "sleep" => {
                tokio::time::sleep(Duration::from_millis(number("ms"))).await;
                rpc::result(&id, json!({ "slept_ms": number("ms") }))
            }
            "crash" => return ExitCode::from(u8::try_from(number("code")).unwrap_or(1)),
            "crash_once" => {
                let marker = params.get("marker").and_then(Value::as_str).unwrap_or("");
                if std::path::Path::new(marker).exists() {
                    rpc::result(&id, json!({ "second_try": true }))
                } else {
                    let _ = std::fs::write(marker, "crashed once");
                    return ExitCode::from(3);
                }
            }
            "garbage" => {
                let _ = output.write_all(b"a stray print\n").await;
                rpc::result(&id, json!({}))
            }
            "wrong_id" => {
                let other = id.as_u64().map_or(Value::Null, |n| json!(n + 1000));
                rpc::result(&other, json!({}))
            }
            "fail" => rpc::error(
                &id,
                rpc::code::TOOL_FAILED,
                "fillet failed",
                Some(json!({ "code": "KERNEL_FAILED", "feature": "edge_round" })),
            ),
            "log" => {
                let text = params.get("text").and_then(Value::as_str).unwrap_or("");
                eprintln!("{text}");
                rpc::result(&id, json!({}))
            }
            "abort" => std::process::abort(),
            "stall_health" => {
                health_stalls = true;
                rpc::result(&id, json!({}))
            }
            other => rpc::error(
                &id,
                rpc::code::METHOD_NOT_FOUND,
                &format!("no method {other:?}"),
                None,
            ),
        };
        if frame::write(&mut output, &reply).await.is_err() {
            return ExitCode::from(2);
        }
    }
}
