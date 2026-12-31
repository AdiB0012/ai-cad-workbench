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
use serde_json::{Map, Value};

use acw_core::ProjectState;
use acw_core::gist::Named;
use acw_rules::Material;
use acw_rules::component::{Component, builtin};

use crate::envelope::{Envelope, Outcome, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::policy::{self, Confirm, Context};
use crate::spec::{Effect, ToolSpec};
use crate::tools::Call;
use crate::types::{self, is_id};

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

    /// Top-level object fields whose entries may be null. A null there is
    /// a value of the tool's own: `set_feature` leaves such a field out of
    /// the feature. Everywhere else null is refused.
    const NULL_ENTRIES: &'static [&'static str] = &[];
}

/// Reads and checks one tool's input into a [`Call`].
type ReadFn = dyn Fn(&Value) -> Result<Call, ToolError> + Send + Sync;

/// Checks measurements against a tool's typed measurements.
type MeasureFn = fn(&Map<String, Value>) -> Result<(), String>;

/// One registered tool, with its type erased.
pub struct Entry {
    pub spec: &'static ToolSpec,
    read: Box<ReadFn>,
    check_measure: MeasureFn,
    pub(crate) input_schema: fn(&mut SchemaGenerator) -> Schema,
    pub(crate) measure_schema: fn(&mut SchemaGenerator) -> Schema,
    example: fn() -> Example,
}

impl Entry {
    pub(crate) fn of<T: Tool>(wrap: fn(T::Input) -> Call) -> Self {
        Self {
            spec: &T::SPEC,
            read: Box::new(move |input| read_input::<T>(input).map(wrap)),
            check_measure: |measure| {
                serde_json::from_value::<T::Measure>(Value::Object(measure.clone()))
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            },
            input_schema: <T::Input as JsonSchema>::json_schema,
            measure_schema: <T::Measure as JsonSchema>::json_schema,
            example: T::example,
        }
    }

    /// Why the tool cannot read `input`; `None` when it can.
    pub(crate) fn refusal(&self, input: &Value) -> Option<ToolError> {
        (self.read)(input).err()
    }

    /// Reads and checks `input` into a typed call.
    pub(crate) fn call(&self, input: &Value) -> Result<Call, ToolError> {
        (self.read)(input)
    }

    /// The tool's example call.
    pub fn example(&self) -> Example {
        (self.example)()
    }
}

/// Read and check a tool's input.
pub(crate) fn read_input<T: Tool>(input: &Value) -> Result<T::Input, ToolError> {
    read_fields(input, T::NULL_ENTRIES).map_err(|mut err| {
        err.tool = Some(T::SPEC.id());
        err
    })
}

/// Read and check an object of named fields, such as a tool's input.
/// `null_entries` are the fields whose entries may be null
/// ([`Tool::NULL_ENTRIES`]).
pub(crate) fn read_fields<I: DeserializeOwned + Validate>(
    input: &Value,
    null_entries: &[&str],
) -> Result<I, ToolError> {
    let (part, feature) = names_in(input);
    let locate = |mut err: ToolError| {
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
    if let Some(path) = find_null(input, String::new(), null_entries) {
        return Err(locate(ToolError::invalid(
            path,
            "null is not a value; leave the field out instead",
        )));
    }
    let typed: I = serde_path_to_error::deserialize(input).map_err(|err| {
        let mut message = err.inner().to_string();
        let why = types::why(&message);
        let path = err.path().to_string();
        let field = field_of(&path, &message);
        // The sketch has an id and its entity has none: the name of the
        // field alone does not say which of the two it is about.
        if path != "." && missing_in(&message).is_some() {
            message = format!("{message} in {path}");
        }
        let mut refused = ToolError::invalid(field, message);
        refused.why = why;
        locate(refused)
    })?;
    typed
        .validate()
        .map_err(|p| locate(ToolError::invalid(p.field, p.message)))?;
    Ok(typed)
}

/// The field an input error is about. For a missing field, serde reports
/// the object that lacks it, so the field's own name is added: `intent`,
/// or `at[0].at_mm`.
fn field_of(path: &str, message: &str) -> String {
    let path = if path == "." { "" } else { path };
    match missing_in(message) {
        Some(name) if path.is_empty() => name.to_string(),
        Some(name) => format!("{path}.{name}"),
        None => path.to_string(),
    }
}

/// The field that serde's message says is missing.
pub(crate) fn missing_in(message: &str) -> Option<&str> {
    message
        .strip_prefix("missing field `")
        .and_then(|rest| rest.split_once('`'))
        .map(|(name, _)| name)
}

/// The path of the first null in an input, in the same form as the other
/// field paths: `at[1].at_mm`.
fn find_null(value: &Value, path: String, entries: &[&str]) -> Option<String> {
    match value {
        // `field.key`, directly under a field whose entries may be null.
        Value::Null
            if path
                .split_once('.')
                .is_some_and(|(top, key)| entries.contains(&top) && !key.contains(['.', '['])) =>
        {
            None
        }
        Value::Null => Some(path),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(i, item)| find_null(item, format!("{path}[{i}]"), entries)),
        Value::Object(map) => map.iter().find_map(|(key, item)| {
            let path = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            find_null(item, path, entries)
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
///
/// An executor reads the model the call works on, the committed state or
/// the open workspace, and proposes a change; it never changes the model
/// itself. Only the transaction manager commits (architecture, rule 3).
pub trait Executor {
    fn run(&self, call: &Call, ctx: &Context, model: &ProjectState) -> Result<Outcome, ToolError>;

    /// The components of the user's library. Without one, those that ship
    /// with the app (F-400).
    fn components(&self) -> Vec<Component> {
        builtin().unwrap_or_default()
    }

    /// The materials of the user's library. Without one, those that ship
    /// with the app (F-502).
    fn materials(&self) -> Vec<Material> {
        acw_rules::builtin().unwrap_or_default()
    }

    /// Whether the user's component library holds a component under this
    /// name. Any other name came with the project, so an answer that quotes
    /// it quotes outside text (NF-12). Without a library, only the
    /// components that ship with the app are known.
    fn knows_component(&self, named: &Named) -> bool {
        builtin().is_ok_and(|library| crate::component::knows(&library, named))
    }
}

/// A call that passed the gate and its input checks. Only
/// [`Registry::check`] makes one, so holding one means the checks ran.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    spec: &'static ToolSpec,
    call: Call,
    ctx: Context,
    confirm: Option<Confirm>,
}

impl Checked {
    pub fn spec(&self) -> &'static ToolSpec {
        self.spec
    }

    pub fn call(&self) -> &Call {
        &self.call
    }

    pub fn ctx(&self) -> &Context {
        &self.ctx
    }

    /// Why the call waits for the user's click, as the gate saw it at
    /// check time. [`Registry::dispatch`] asks the gate again.
    pub fn confirm(&self) -> Option<Confirm> {
        self.confirm
    }
}

/// The user's click on one call's confirmation dialog (F-209, NF-12). It
/// is bound to that call: it unlocks the same tool with the same input and
/// nothing else.
///
/// The app's confirmation dialog makes one, after the user clicked, and the
/// command path for a part that the open build made itself. No model, script
/// or MCP client reaches these constructors: they reach the registry only
/// through [`Registry::check`] and [`Registry::dispatch`].
#[derive(Debug, Clone, PartialEq)]
pub struct Confirmation {
    tool: String,
    input: Value,
}

impl Confirmation {
    pub fn user_clicked(checked: &Checked) -> Self {
        Self {
            tool: checked.spec.id(),
            input: checked.call.input(),
        }
    }

    /// Lets a call run whose click there is no need for: it takes back only
    /// what the open build made ([`crate::command::CommandPath::call`]).
    pub(crate) fn not_needed(checked: &Checked) -> Self {
        Self::user_clicked(checked)
    }

    fn covers(&self, checked: &Checked) -> bool {
        self.tool == checked.spec.id() && self.input == checked.call.input()
    }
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

    /// Step 4: run a checked call.
    ///
    /// The gate runs again with the context as it is now, so a turn that
    /// read outside text after the check still needs the user's click
    /// (NF-12). The actor must be the one the call was checked for. A call
    /// that waits for the user runs only with a [`Confirmation`] for it.
    pub fn dispatch(
        &self,
        checked: &Checked,
        ctx: &Context,
        confirmation: Option<&Confirmation>,
        executor: &dyn Executor,
        model: &ProjectState,
    ) -> Envelope {
        let id = checked.spec.id();
        let denied = |message: String| {
            let mut err = ToolError::denied(message);
            err.tool = Some(id.clone());
            Envelope::from(Err(err))
        };
        if ctx.actor != checked.ctx.actor {
            return denied(format!(
                "{id} was checked for another actor; check it again"
            ));
        }
        let confirm = match policy::gate(checked.spec, ctx) {
            Ok(confirm) => confirm,
            Err(mut err) => {
                err.tool = Some(id.clone());
                return Envelope::from(Err(err));
            }
        };
        if confirm.is_some() && !confirmation.is_some_and(|c| c.covers(checked)) {
            return denied(format!("{id} waits for the user's confirmation"));
        }
        let result = executor.run(&checked.call, ctx, model).map_err(|mut err| {
            err.tool.get_or_insert_with(|| id.clone());
            err
        });
        let entry = self.find(&id);
        Envelope::from(result.map(|outcome| self.conform(checked.spec, entry, outcome)))
    }

    /// Hold measurements the rebuild gave (`Outcome::measure_from`,
    /// `Outcome::measure_place` and `Outcome::measure_joint`) to the
    /// tool's measurements, as [`Registry::dispatch`] holds an executor's:
    /// measurements of another shape are dropped with `MEASURE_INVALID`.
    pub(crate) fn conform_measure(&self, tool: &str, envelope: &mut Envelope) {
        if let Some(entry) = self.find(tool)
            && let Err(problem) = (entry.check_measure)(&envelope.measure)
        {
            envelope.measure.clear();
            let mut warning = Warning::new("MEASURE_INVALID");
            warning.message = Some(problem);
            envelope.warnings.push(warning);
        }
    }

    /// Hold an executor's outcome to the tool's definition. Only a
    /// `propose` tool returns a change; any other change is dropped. The
    /// measurements must have the shape of the tool's measurements, or they
    /// are dropped and Verify finds them missing (AD-18). Each drop leaves
    /// a warning.
    fn conform(&self, spec: &ToolSpec, entry: Option<&Entry>, mut outcome: Outcome) -> Outcome {
        if spec.effect != Effect::Propose && outcome.change.take().is_some() {
            let mut warning = Warning::new("CHANGE_DROPPED");
            warning.message = Some(format!(
                "{} does not change the model; its change was dropped",
                spec.id()
            ));
            outcome.warnings.push(warning);
        }
        // Measurements that come from the rebuild are checked once the
        // command path has them (`Registry::conform_measure`).
        if outcome.measure_from.is_none()
            && outcome.measure_place.is_none()
            && outcome.measure_joint.is_none()
            && let Some(entry) = entry
            && let Err(problem) = (entry.check_measure)(&outcome.measure)
        {
            outcome.measure.clear();
            let mut warning = Warning::new("MEASURE_INVALID");
            warning.message = Some(problem);
            outcome.warnings.push(warning);
        }
        outcome
    }

    /// All four steps at once.
    pub fn call(
        &self,
        ctx: &Context,
        tool: &str,
        input: &Value,
        confirmation: Option<&Confirmation>,
        executor: &dyn Executor,
        model: &ProjectState,
    ) -> Envelope {
        match self.check(ctx, tool, input) {
            Ok(checked) => self.dispatch(&checked, ctx, confirmation, executor, model),
            Err(err) => Envelope::from(Err(err)),
        }
    }

    /// Whether an envelope keeps to its tool's definition: an error code
    /// from the tool's own list (or `DENIED` from the gate), and the
    /// measurements its result schema names. Executor tests call this, so
    /// a tool's error list stays complete.
    pub fn conforms(&self, tool: &str, envelope: &Envelope) -> Result<(), String> {
        let entry = self
            .find(tool)
            .ok_or_else(|| format!("there is no tool {tool:?}"))?;
        if let Some(err) = &envelope.error {
            if err.code != ErrorCode::Denied && !entry.spec.errors.contains(&err.code) {
                return Err(format!(
                    "{} returned {}, which is not in its error list",
                    entry.spec.id(),
                    err.code
                ));
            }
            return Ok(());
        }
        if envelope.change.is_some() && entry.spec.effect != Effect::Propose {
            return Err(format!("{} returned a change", entry.spec.id()));
        }
        (entry.check_measure)(&envelope.measure)
    }

    /// Read and check an input for a tool, without the gate: what the core
    /// uses to check a `set_feature` edit merged into a feature's inputs
    /// against the feature's add tool (Appendix A, 2.1).
    pub fn read(&self, tool: &str, input: &Value) -> Result<Call, ToolError> {
        let entry = self.find(tool).ok_or_else(|| {
            ToolError::new(
                ErrorCode::InvalidInput,
                format!("there is no tool {tool:?}"),
            )
        })?;
        (entry.read)(input)
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::Cell;

    struct Count(Cell<u32>);

    impl Executor for Count {
        fn run(
            &self,
            _call: &Call,
            _ctx: &Context,
            _model: &ProjectState,
        ) -> Result<Outcome, ToolError> {
            self.0.set(self.0.get() + 1);
            Ok(Outcome::default())
        }
    }

    fn export_like(registry: &Registry, ctx: &Context) -> Checked {
        // No catalogue tool in this build is io or confirm, so this test
        // gives a checked call the gate's answer for one.
        let mut checked = registry
            .check(
                ctx,
                "set_parameter",
                &json!({ "name": "a", "value": "1 mm" }),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        checked.confirm = Some(Confirm::Risky);
        checked
    }

    #[test]
    fn a_confirmation_unlocks_only_its_own_call() {
        let registry = Registry::new();
        let ctx = Context::user();
        let checked = export_like(&registry, &ctx);
        let other = registry
            .check(
                &ctx,
                "set_parameter",
                &json!({ "name": "b", "value": "2 mm" }),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        let count = Count(Cell::new(0));
        // The gate sees set_parameter as safe, so dispatch's own gate does
        // not hold it; this checks the binding of a confirmation alone.
        assert!(Confirmation::user_clicked(&checked).covers(&checked));
        assert!(!Confirmation::user_clicked(&other).covers(&checked));
        let done = registry.dispatch(&checked, &ctx, None, &count, &ProjectState::new());
        assert!(done.ok);
        assert_eq!(count.0.get(), 1);
    }

    #[test]
    fn the_field_of_a_missing_field_is_its_own_name() {
        assert_eq!(field_of(".", "missing field `intent`"), "intent");
        assert_eq!(field_of("at[0]", "missing field `at_mm`"), "at[0].at_mm");
        assert_eq!(field_of("distance_mm", "must be above 0"), "distance_mm");
        assert_eq!(field_of(".", "unknown field `x`"), "");
    }
}
