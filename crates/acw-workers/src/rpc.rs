//! JSON-RPC 2.0 requests and responses, as plain JSON values.

use serde_json::{Value, json};

/// The error codes JSON-RPC 2.0 fixes. A worker uses its own codes for
/// tool failures and puts the tool's code (such as `KERNEL_FAILED`) in the
/// error's `data`.
pub mod code {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL_ERROR: i64 = -32603;
    /// A tool failed inside the worker; `data.code` names it.
    pub const TOOL_FAILED: i64 = -32000;
}

pub fn request(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

pub fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn error(id: &Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut error = json!({ "code": code, "message": message });
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": error })
}

/// An error a worker answered with.
#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

/// What a response says, once it is known to be for the request sent.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Result(Value),
    Error(RpcError),
}

/// Read a response to request `id`. A response for another id, or one
/// that is not JSON-RPC 2.0, is a protocol error.
pub fn parse_response(id: u64, message: &Value) -> Result<Reply, String> {
    if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err("the reply is not JSON-RPC 2.0".into());
    }
    match message.get("id").and_then(Value::as_u64) {
        Some(got) if got == id => {}
        Some(got) => return Err(format!("a reply for request {got} came while {id} waited")),
        None => return Err("the reply has no request id".into()),
    }
    match (message.get("result"), message.get("error")) {
        (Some(result), None) => Ok(Reply::Result(result.clone())),
        (None, Some(error)) => {
            let code = error.get("code").and_then(Value::as_i64);
            let text = error.get("message").and_then(Value::as_str);
            match (code, text) {
                (Some(code), Some(text)) => Ok(Reply::Error(RpcError {
                    code,
                    message: text.to_string(),
                    data: error.get("data").cloned(),
                })),
                _ => Err("the error in the reply has no code or message".into()),
            }
        }
        _ => Err("the reply has neither a result nor an error".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_are_matched_to_their_request() {
        let ok = result(&json!(7), json!({"ok": true}));
        assert_eq!(
            parse_response(7, &ok),
            Ok(Reply::Result(json!({"ok": true})))
        );
        assert!(parse_response(8, &ok).unwrap_err().contains("request 7"));

        let failed = error(
            &json!(3),
            code::TOOL_FAILED,
            "fillet failed",
            Some(json!({"code": "KERNEL_FAILED", "feature": "edge_round"})),
        );
        let Ok(Reply::Error(err)) = parse_response(3, &failed) else {
            panic!("{failed}");
        };
        assert_eq!(err.code, code::TOOL_FAILED);
        assert_eq!(err.data.unwrap()["code"], "KERNEL_FAILED");
    }

    #[test]
    fn malformed_replies_are_protocol_errors() {
        for bad in [
            json!({"id": 1, "result": 1}),
            json!({"jsonrpc": "2.0", "result": 1}),
            json!({"jsonrpc": "2.0", "id": 1}),
            json!({"jsonrpc": "2.0", "id": 1, "result": 1, "error": {}}),
            json!({"jsonrpc": "2.0", "id": 1, "error": {"message": "no code"}}),
        ] {
            assert!(parse_response(1, &bad).is_err(), "{bad}");
        }
    }
}
