//! A program from outside for the tests: an MCP client on a line to the
//! app's server, as Claude Code is one through the app's `--mcp` start.

// Each of these tests is a program of its own and uses a part of this one.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::Duration;

use acw_net::Session;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};

/// How long an answer may take: a rebuild, and the kernel's first load.
const WAIT: Duration = Duration::from_secs(180);

pub struct Program {
    line: TcpStream,
    heard: BufReader<TcpStream>,
    /// What the server tells a program as it connects.
    pub greeting: String,
    last: u64,
    /// Answers that came while another was waited for.
    early: BTreeMap<u64, Value>,
}

/// What a call answered.
#[derive(Debug)]
pub struct Said {
    pub is_error: bool,
    pub texts: Vec<String>,
    pub pictures: Vec<Vec<u8>>,
}

impl Said {
    pub fn text(&self) -> String {
        self.texts.join("\n")
    }
}

/// The first message of a program that calls itself `name`.
pub fn hello(name: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": { "name": name, "version": "1.0" } } })
}

impl Program {
    pub fn connect(way: &Session, name: &str) -> Result<Self, String> {
        let (path, protocol) = acw_mcp::LINE;
        let line = acw_net::line::open(way, path, protocol).map_err(|err| err.to_string())?;
        line.set_read_timeout(Some(WAIT)).unwrap();
        let mut program = Self {
            heard: BufReader::new(line.try_clone().unwrap()),
            line,
            greeting: String::new(),
            last: 0,
            early: BTreeMap::new(),
        };
        program.say(&hello(name));
        let greeted = program.hear(0).ok_or("the line ended")?;
        program.greeting = greeted["result"]["instructions"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        program.say(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        Ok(program)
    }

    fn say(&mut self, message: &Value) {
        // A line that was cut shows when the answer is read.
        let _ = writeln!(self.line, "{message}");
    }

    fn ask(&mut self, method: &str, params: Value) -> u64 {
        self.last += 1;
        let id = self.last;
        self.say(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        id
    }

    /// The answer to the request `id`, or `None` when the line ended.
    fn hear(&mut self, id: u64) -> Option<Value> {
        loop {
            if let Some(answer) = self.early.remove(&id) {
                return Some(answer);
            }
            let mut line = String::new();
            match self.heard.read_line(&mut line) {
                Ok(0) => return None,
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    panic!("no answer to {id} within {WAIT:?}")
                }
                Err(_) => return None,
                Ok(_) => {}
            }
            let message: Value = serde_json::from_str(&line).unwrap();
            if let Some(id) = message["id"].as_u64() {
                self.early.insert(id, message);
            }
        }
    }

    pub fn tools(&mut self) -> Vec<String> {
        let id = self.ask("tools/list", json!({}));
        let listed = self.hear(id).unwrap();
        let tools = listed["result"]["tools"].as_array().unwrap();
        tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_string())
            .collect()
    }

    /// Calls the tool `name`, and goes on without the answer.
    pub fn call(&mut self, name: &str, input: Value) -> u64 {
        self.ask("tools/call", json!({ "name": name, "arguments": input }))
    }

    /// Says that nobody waits for the call `id` any more.
    pub fn cancel(&mut self, id: u64) {
        let why = json!({ "requestId": id, "reason": "the user stopped" });
        self.say(&json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": why }));
    }

    /// What the call `id` answered.
    pub fn answer(&mut self, id: u64) -> Said {
        let answer = self.hear(id).unwrap_or_else(|| panic!("the line ended"));
        let result = &answer["result"];
        let pieces = result["content"]
            .as_array()
            .unwrap_or_else(|| panic!("{answer}"));
        let of = |kind: &str, field: &str| -> Vec<String> {
            pieces
                .iter()
                .filter(|piece| piece["type"] == kind)
                .map(|piece| piece[field].as_str().unwrap().to_string())
                .collect()
        };
        Said {
            is_error: result["isError"] == true,
            texts: of("text", "text"),
            pictures: of("image", "data")
                .iter()
                .map(|data| BASE64.decode(data).unwrap())
                .collect(),
        }
    }

    /// Why the server does not even take a call of the tool `name`.
    pub fn refused(&mut self, name: &str, input: Value) -> String {
        let id = self.call(name, input);
        let answer = self.hear(id).unwrap_or_else(|| panic!("the line ended"));
        let why = answer["error"]["message"].as_str();
        why.unwrap_or_else(|| panic!("{answer}")).to_string()
    }

    pub fn run(&mut self, name: &str, input: Value) -> Said {
        let id = self.call(name, input);
        self.answer(id)
    }

    /// Whether the line ended without an answer to the call `id`, or with
    /// no more than the last word on it.
    pub fn ended(&mut self, id: u64) -> bool {
        self.hear(id);
        self.hear(u64::MAX).is_none()
    }

    /// Whether the app ended the line, with nothing more to say on it.
    pub fn cut_off(&mut self) -> bool {
        self.hear(u64::MAX).is_none()
    }
}
