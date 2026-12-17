//! The registry: every change to a model goes through it (F-201, F-902).
//!
//! A call goes through four steps, and stops at the first that fails:
//!
//! 1. Look the tool up by `name` or `name@version`.
//! 2. Gate it by actor and phase ([`policy::gate`]).
//! 3. Read the input into the tool's typed input and check its rules, so
//!    an invalid input never reaches an executor (`INVALID_INPUT`).
//! 4. Dispatch the typed call to the executor and wrap what comes back in
//!    the envelope.

use std::collections::BTreeMap;
use std::fmt::Debug;

use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::envelope::{Envelope, Outcome};
use crate::error::{ErrorCode, ToolError};
use crate::policy::{self, Confirm, Context};
use crate::spec::ToolSpec;
use crate::tools::Call;
use crate::types::is_id;

/// A rule across fields that a schema cannot say well, such as "a plain
/// hole takes a diameter, every other kind a size".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The input field at fault.
    pub field: String,
    pub message: String,
}

impl Problem {
    pub fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

/// Checks an input beyond its types. Most inputs need nothing more.
pub trait Validate {
    fn validate(&self) -> Result<(), Problem> {
        Ok(())
    }
}

/// An example call, for the generated documentation. The tests check that
/// every example passes the tool's own checks and its generated schema.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Example {
    pub input: Value,
    pub measure: Value,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Value>,
}

/// A tool, defined once in Rust. Its schema and documentation are generated
/// from this definition (NF-24).
pub trait Tool: 'static {
    const SPEC: ToolSpec;
    /// The typed input. Reading it checks every field's own rules.
    type Input: DeserializeOwned + Serialize + JsonSchema + Validate + Debug + Clone + PartialEq;
    /// The measurements a successful call returns.
    type Measure: DeserializeOwned + Serialize + JsonSchema;

    fn example() -> Example;
}

/// Reads and checks one tool's input into a [`Call`].
type ReadFn = dyn Fn(&Value) -> Result<Call, ToolError> + Send + Sync;

/// One registered tool, with its type erased.
pub struct Entry {
    pub spec: &'static ToolSpec,
    read: Box<ReadFn>,
    pub(crate) input_schema: fn(&mut SchemaGenerator) -> Schema,
    pub(crate) measure_schema: fn(&mut SchemaGenerator) -> Schema,
    pub(crate) example: fn() -> Example,
}

impl Entry {
    pub(crate) fn of<T: Tool>(wrap: fn(T::Input) -> Call) -> Self {
        Self {
            spec: &T::SPEC,
            read: Box::new(move |input| read_input::<T>(input).map(wrap)),
            input_schema: <T::Input as JsonSchema>::json_schema,
            measure_schema: <T::Measure as JsonSchema>::json_schema,
            example: T::example,
        }
    }
}

/// Read and check a tool's input.
fn read_input<T: Tool>(input: &Value) -> Result<T::Input, ToolError> {
    let (part, feature) = names_in(input);
    let locate = |mut err: ToolError| {
        err.tool = Some(T::SPEC.id());
        err.part.clone_from(&part);
        err.feature.clone_from(&feature);
        err
    };
    if !input.is_object() {
        return Err(locate(ToolError::invalid(
            "",
            "the input is an object of named fields",
        )));
    }
    if let Some(path) = find_null(input, String::new()) {
        return Err(locate(ToolError::invalid(
            path,
            "null is not a value; leave the field out instead",
        )));
    }
    let typed: T::Input = serde_path_to_error::deserialize(input).map_err(|err| {
        let field = err.path().to_string();
        let field = if field == "." { String::new() } else { field };
        locate(ToolError::invalid(field, err.inner().to_string()))
    })?;
    typed
        .validate()
        .map_err(|p| locate(ToolError::invalid(p.field, p.message)))?;
    Ok(typed)
}

/// The path of the first null in an input, in the same form as the other
/// field paths: `at[1].at_mm`.
fn find_null(value: &Value, path: String) -> Option<String> {
    match value {
        Value::Null => Some(path),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(i, item)| find_null(item, format!("{path}[{i}]"))),
        Value::Object(map) => map.iter().find_map(|(key, item)| {
            let path = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            find_null(item, path)
        }),
        _ => None,
    }
}

/// The part and feature an input names, for the error's location.
fn names_in(input: &Value) -> (Option<String>, Option<String>) {
    let text = |key: &str| {
        input
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| is_id(s))
            .map(str::to_string)
    };
    (text("part"), text("id"))
}

/// Runs validated calls. The core, the rules engine and the workers sit
/// behind this; the registry never does a tool's work itself.
pub trait Executor {
    fn run(&self, call: &Call, ctx: &Context) -> Result<Outcome, ToolError>;
}

/// A call that passed the gate and its input checks.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub spec: &'static ToolSpec,
    pub call: Call,
    pub ctx: Context,
    /// Set when the call waits for the user's click before it runs.
    pub confirm: Option<Confirm>,
}

/// Every tool, by name, then version.
pub struct Registry {
    entries: BTreeMap<&'static str, BTreeMap<u32, Entry>>,
}

impl Registry {
    /// The registry with every tool of this build.
    pub fn new() -> Self {
        let mut entries: BTreeMap<&'static str, BTreeMap<u32, Entry>> = BTreeMap::new();
        for entry in crate::tools::entries() {
            entries
                .entry(entry.spec.name)
                .or_default()
                .insert(entry.spec.version, entry);
        }
        Self { entries }
    }

    /// Every tool, in name and version order.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values().flat_map(BTreeMap::values)
    }

    /// The specs a caller in this context may see: what a model's tool
    /// list is built from (architecture, rule 4).
    pub fn offered(&self, ctx: &Context) -> Vec<&'static ToolSpec> {
        self.entries
            .values()
            .filter_map(|versions| versions.values().next_back())
            .map(|entry| entry.spec)
            .filter(|spec| policy::offered(spec, ctx))
            .collect()
    }

    /// Find a tool by `name@version`, or by `name` for its latest version.
    pub fn find(&self, tool: &str) -> Option<&Entry> {
        match tool.split_once('@') {
            Some((name, version)) => {
                let version: u32 = version.parse().ok()?;
                self.entries.get(name)?.get(&version)
            }
            None => self.entries.get(tool)?.values().next_back(),
        }
    }

    /// Steps 1 to 3: look the tool up, gate it, read and check its input.
    pub fn check(&self, ctx: &Context, tool: &str, input: &Value) -> Result<Checked, ToolError> {
        let entry = self.find(tool).ok_or_else(|| {
            let mut err = ToolError::new(
                ErrorCode::InvalidInput,
                format!("there is no tool {tool:?}"),
            );
            err.tool = Some(tool.to_string());
            err
        })?;
        let confirm = policy::gate(entry.spec, ctx).map_err(|mut err| {
            err.tool = Some(entry.spec.id());
            err
        })?;
        let call = (entry.read)(input)?;
        Ok(Checked {
            spec: entry.spec,
            call,
            ctx: *ctx,
            confirm,
        })
    }

    /// Step 4: run a checked call. A call that waits for the user is
    /// refused unless `confirmed` says the user clicked.
    pub fn dispatch(
        &self,
        checked: &Checked,
        confirmed: bool,
        executor: &dyn Executor,
    ) -> Envelope {
        if checked.confirm.is_some() && !confirmed {
            let mut err = ToolError::denied(format!(
                "{} waits for the user's confirmation",
                checked.spec.id()
            ));
            err.tool = Some(checked.spec.id());
            return Envelope::from(Err(err));
        }
        let result = executor
            .run(&checked.call, &checked.ctx)
            .map_err(|mut err| {
                err.tool.get_or_insert_with(|| checked.spec.id());
                err
            });
        Envelope::from(result)
    }

    /// All four steps, for a call that needs no confirmation or has it.
    pub fn call(
        &self,
        ctx: &Context,
        tool: &str,
        input: &Value,
        confirmed: bool,
        executor: &dyn Executor,
    ) -> Envelope {
        match self.check(ctx, tool, input) {
            Ok(checked) => self.dispatch(&checked, confirmed, executor),
            Err(err) => Envelope::from(Err(err)),
        }
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}
