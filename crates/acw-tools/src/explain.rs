//! `explain_value@1` and `get_fit@1`: why a value is what it is (F-208),
//! answered from the project's own records without a model.
//!
//! - The reason a feature or a parameter was given is its intent record
//!   (F-207).
//! - The numbers the rules engine works out are taken apart by
//!   [`acw_core::explain`], and a check's limit by [`acw_checks::explain`],
//!   with the tables and the target the part is built and checked with. No
//!   number is worked out here.
//! - The parameters behind an expression come from the project (F-102).
//! - Who set the value, and when, comes from the project's history, through
//!   the [`Story`] the app gives the command path.
//!
//! The answer is data, not a sentence: the window words it in the user's
//! language (NF-19), and the assistant in its reply.

use std::collections::BTreeSet;

use acw_core::explain::{Drawn, Rule, drawn};
use acw_core::params::Evaluation;
use acw_core::{Author, Intent, ProjectState, expr};
use acw_print::Target;
use acw_rules::snap::SnapUse;
use acw_rules::worked::{Row, Worked};
use acw_rules::{hole, standard, worked};
use serde_json::Value;

use crate::edit::{field_at, position, to_input, value_at};
use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::parameter::{intent_record, unit_of};
use crate::story::{Asked, By, SetBy, Story};
use crate::target;
use crate::tools::ParameterUnit;
use crate::tools::add_pin::FitClass;
use crate::tools::check_printability::PrintCheck;
use crate::tools::explain_value::{
    ExplainValueInput, Explanation, FitRow, HookBend, NumberTerm, ParameterBehind, Reason, Subject,
    WorkedNumber,
};
use crate::tools::get_fit::{FitFor, FoundFit, GetFitInput};

/// The choices that decide all the numbers of a feature: what kind of hole
/// or joint, for which part, and how tight, and a gear's hole with its fit.
const CHOICES: [&str; 5] = ["kind", "size", "fit", "bore", "bore.fit"];

/// The inputs of a feature that a number of the rules engine follows from,
/// as its add tool names them, as far as the feature has them. A
/// `fit_correction` is what the user's own print gave the feature (F-904).
fn follows(rule: Rule, number: &str) -> &'static [&'static str] {
    match (rule, number) {
        (Rule::Hole(_), "depth_mm" | "nut_depth_mm") => &["kind", "size"],
        (Rule::Hole(_), _) => &["kind", "size", "fit_correction"],
        (Rule::CorrectedHole, _) => &["diameter_mm", "fit_correction"],
        (Rule::Pin | Rule::AlignmentPin, "chamfer_mm") => &["end", "diameter_mm"],
        (Rule::Pin | Rule::AlignmentPin, "length_mm") => {
            &["end", "length_mm", "fit", "fit_correction"]
        }
        (Rule::Pin | Rule::AlignmentPin, _) => &["end", "diameter_mm", "fit", "fit_correction"],
        (Rule::Dovetail, "extend_mm") => &["end", "fit", "fit_correction"],
        (Rule::Dovetail, "depth_mm") => &["end", "depth_mm", "fit", "fit_correction"],
        (Rule::Dovetail, _) => &["end", "depth_mm", "width_mm", "fit", "fit_correction"],
        // The hole shrink goes by the size of the shaft.
        (Rule::GearBore, "bore.across_flat_mm") => &[
            "bore.diameter_mm",
            "bore.across_flat_mm",
            "bore.fit",
            "fit_correction",
        ],
        (Rule::GearBore, _) => &["bore.diameter_mm", "bore.fit", "fit_correction"],
        // How much room the profile has for it, and that it has none given.
        (Rule::WingTail, _) => &["entities"],
        (Rule::SnapHook, _) => &["end", "length_mm", "undercut_mm", "use"],
        (Rule::SnapCatch, "width_mm") => &["end", "width_mm", "fit", "fit_correction"],
        (Rule::SnapCatch, _) => &["end", "undercut_mm", "fit", "fit_correction"],
        (Rule::SplitJoint, "gap_mm") => &["end", "shape", "fit", "fit_correction"],
        (Rule::SplitJoint, "width_mm") => &["end", "shape", "width_mm", "fit", "fit_correction"],
        // A shape that takes no depth goes by its width.
        (Rule::SplitJoint, _) => &[
            "end",
            "shape",
            "width_mm",
            "depth_mm",
            "fit",
            "fit_correction",
        ],
    }
}

/// Whether a number of a split joint also follows from how thick its tip is:
/// a V gets lower with a thicker one, a catch wider, and a scarf both.
fn follows_tip(rule: Rule, number: &str, feature: &Value) -> bool {
    let shape = feature["shape"].as_str();
    rule == Rule::SplitJoint
        && matches!(
            (shape, number),
            (Some("v" | "scarf"), "depth_mm") | (Some("catch" | "scarf"), "width_mm")
        )
}

fn invalid(field: &str, message: impl Into<String>) -> ToolError {
    ToolError::invalid(field, message)
}

/// `explain_value@1` on `model`, with who set a value as `story` knows it.
pub fn explain_value(
    input: &ExplainValueInput,
    model: &ProjectState,
    story: &dyn Story,
) -> Result<Outcome, ToolError> {
    let subject = input
        .subject()
        .map_err(|problem| ToolError::invalid(problem.field, problem.message))?;
    let values = model.params().evaluate();
    let about = About {
        model,
        story,
        values: &values,
    };
    match subject {
        Subject::Parameter(name) => about.parameter(name),
        Subject::Feature {
            part,
            feature,
            field,
        } => about.feature(part, feature, field),
        Subject::Check { part, check } => about.check(part, check),
    }
}

struct About<'a> {
    model: &'a ProjectState,
    story: &'a dyn Story,
    values: &'a Evaluation,
}

impl About<'_> {
    fn parameter(&self, name: &str) -> Result<Outcome, ToolError> {
        let ParameterBehind {
            written,
            value_resolved,
            unit,
            reason,
            set_by,
            ..
        } = self.behind(name).ok_or_else(|| {
            let known: Vec<&str> = self.model.params().names().collect();
            invalid(
                "parameter",
                format!(
                    "there is no parameter {name:?}; the project has {}",
                    if known.is_empty() {
                        "none".to_string()
                    } else {
                        known.join(", ")
                    }
                ),
            )
        })?;
        Ok(Outcome::measured(&Explanation {
            written: Some(written),
            value_resolved,
            unit,
            reason,
            set_by,
            parameters: self.behind_all(self.model.params().uses(name)),
            ..Explanation::default()
        }))
    }

    fn feature(&self, part: &str, id: &str, field: Option<&str>) -> Result<Outcome, ToolError> {
        let graph = self.part(part)?;
        let features = graph.get("features").and_then(Value::as_array);
        let feature = features
            .and_then(|all| all.get(position(all, id)?))
            .ok_or_else(|| invalid("feature", format!("part {part:?} has no feature {id:?}")))?;
        let inputs = to_input(feature);
        let given = field.and_then(|path| Some((path, field_at(&inputs, path)?)));

        // What the rules engine worked out for the feature. A part that is
        // refused has no numbers, but its design still has its reasons.
        let (drawn, refused) = match drawn(self.model, part, self.values) {
            Ok(all) => (all.into_iter().find(|drawn| drawn.feature == id), None),
            Err(err) => (None, Some(err)),
        };
        let numbers = drawn.as_ref().map_or(&[][..], |drawn| &drawn.numbers);
        let own = |name: &str| numbers.iter().any(|number| number.name == name);
        if let Some(field) = field
            && given.is_none()
            && !own(field)
        {
            let keys = inputs.as_object().into_iter().flat_map(|map| map.keys());
            let mut known: Vec<&str> = keys.map(String::as_str).filter(|k| *k != "id").collect();
            for number in numbers {
                if !known.contains(&number.name) {
                    known.push(number.name);
                }
            }
            return Err(invalid(
                "field",
                format!("{id} has no value at {field}; it has {}", known.join(", ")),
            ));
        }

        let mut answer = Explanation {
            reason: feature
                .get("intent")
                .and_then(Value::as_str)
                .and_then(|record| self.model.intent(record))
                .map(reason_of),
            ..Explanation::default()
        };
        // An entry of a target that does not read is quoted by its error
        // (NF-12).
        let mut outside = refused.is_some() && self.for_imported(part);
        let mut inputs_behind: BTreeSet<&'static str> = BTreeSet::new();
        if let Some(drawn) = drawn {
            // The size, the kind and the fit decide all the numbers, any
            // other field the one of its own name.
            let all = field.is_none_or(|field| CHOICES.contains(&field));
            let wanted = |number: &Worked| all || field == Some(number.name);
            let numbers: Vec<Worked> = drawn
                .numbers
                .iter()
                .filter(|n| wanted(n))
                .cloned()
                .collect();
            if !numbers.is_empty() {
                let behind = numbers.iter().flat_map(|n| follows(drawn.rule, n.name));
                inputs_behind.extend(behind);
                let tip = |n: &Worked| follows_tip(drawn.rule, n.name, feature);
                inputs_behind.extend(numbers.iter().any(tip).then_some("tip_mm"));
                answer.numbers = numbers.into_iter().map(number).collect();
                outside = self.made_for(part, &mut answer);
                explain_drawn(drawn, &mut answer);
            }
        }
        // A part that follows another one has its values from there.
        let owner = acw_core::pieces::owner(self.model, part, id);
        match given {
            Some((path, now)) => {
                self.worth(path, now, &mut answer);
                answer.set_by = self.story.set_by(&Asked::Field {
                    part: owner,
                    feature: id,
                    path,
                    now,
                });
            }
            // Nobody typed the number: the last of the inputs and parameters
            // it follows from that was set. With one that the history does
            // not tell of, no other can be called the last.
            None => {
                let given = inputs_behind
                    .into_iter()
                    .filter_map(|path| Some((path, value_at(feature, path)?)));
                let given: Vec<(&str, Value)> = given.collect();
                let names = given.iter().filter_map(|(path, now)| {
                    let (written, quantity) = written(path, now)?;
                    let parsed = expr::parse(&written).ok().filter(|_| quantity)?;
                    Some(parsed.names())
                });
                answer.parameters = self.behind_all(names.flatten().collect());
                let set = given.iter().map(|(path, now)| {
                    self.story.set_by(&Asked::Field {
                        part: owner,
                        feature: id,
                        path,
                        now,
                    })
                });
                let named = answer.parameters.iter().map(|p| p.set_by.clone());
                let all: Option<Vec<SetBy>> = set.chain(named).collect();
                answer.set_by = all.and_then(|all| all.into_iter().max_by(|a, b| a.at.cmp(&b.at)));
            }
        }
        if let (Some(set), Some(reason)) = (&mut answer.set_by, &answer.reason)
            && set.reason.as_ref() == Some(&reason.text)
        {
            set.reason = None;
        }

        let mut outcome = Outcome::measured(&answer);
        outcome.affected = vec![part.to_string()];
        outcome.quotes_outside_text = outside;
        // The kinds that take their numbers from the rules engine.
        if let Some(err) = refused
            && CHOICES
                .iter()
                .any(|choice| field_at(&inputs, choice).is_some())
        {
            outcome.warnings.push(
                Warning::new("NUMBERS_UNKNOWN")
                    .in_part(part)
                    .at_feature(id)
                    .saying(err.to_string()),
            );
        }
        Ok(outcome)
    }

    fn check(&self, part: &str, check: PrintCheck) -> Result<Outcome, ToolError> {
        self.part(part)?;
        let target = made_for(self.model, part)?;
        let rules = acw_checks::rules().map_err(|e| ToolError::denied(e.to_string()))?;
        let limits = acw_checks::explain::limits(check, &target, rules);
        if limits.is_empty() {
            let limits = acw_checks::Limits::of(&target, None, rules);
            let unknown = limits.unknown(check);
            return Err(invalid(
                "check",
                unknown.map_or_else(
                    || format!("{check} has no limit for {part:?}"),
                    |why| format!("{check} has no limit for {part:?}: {why}"),
                ),
            ));
        }
        let mut answer = Explanation {
            numbers: limits.into_iter().map(number).collect(),
            ..Explanation::default()
        };
        let outside = self.made_for(part, &mut answer);
        let mut outcome = Outcome::measured(&answer);
        outcome.affected = vec![part.to_string()];
        outcome.quotes_outside_text = outside;
        Ok(outcome)
    }

    fn part(&self, part: &str) -> Result<&Value, ToolError> {
        let graph = self.model.part(part);
        graph.ok_or_else(|| invalid("part", format!("there is no part {part:?}")))
    }

    /// Names what the part is made for. True when that quotes text from
    /// outside: an imported printer's name (NF-12).
    fn made_for(&self, part: &str, answer: &mut Explanation) -> bool {
        let Some((name, Ok(target))) = target::made_for(self.model, part) else {
            return false;
        };
        answer.made_for = Some(target.made_for());
        target::imported_printer(self.model, &name)
    }

    /// Whether `part` is made for an imported printer, also when its target
    /// does not read.
    fn for_imported(&self, part: &str) -> bool {
        let name = self.model.target_of(part);
        name.is_some_and(|name| target::imported_printer(self.model, name))
    }

    /// What a field's value is: as it is written, and what that comes to.
    fn worth(&self, path: &str, now: &Value, answer: &mut Explanation) {
        let Some((written, quantity)) = written(path, now) else {
            return;
        };
        if quantity {
            (answer.value_resolved, answer.unit) = self.resolved(&written);
            if let Ok(parsed) = expr::parse(&written) {
                answer.parameters = self.behind_all(parsed.names());
            }
        }
        answer.written = Some(written);
    }

    fn resolved(&self, text: &str) -> (Option<f64>, Option<ParameterUnit>) {
        let value = expr::parse(text)
            .and_then(|parsed| parsed.eval(&|name| self.values.value(name)))
            .ok();
        (value.map(|v| v.value), value.and_then(unit_of))
    }

    /// The parameters `names`, and those they follow themselves, the nearest
    /// first.
    fn behind_all(&self, names: BTreeSet<String>) -> Vec<ParameterBehind> {
        let mut seen = names.clone();
        let mut next: Vec<String> = names.into_iter().collect();
        let mut all = Vec::new();
        while !next.is_empty() {
            let uses = next.iter().flat_map(|name| self.model.params().uses(name));
            let further = uses.filter(|name| seen.insert(name.clone())).collect();
            all.extend(next.iter().filter_map(|name| self.behind(name)));
            next = further;
        }
        all
    }

    fn behind(&self, name: &str) -> Option<ParameterBehind> {
        let written = self.model.params().source(name)?.to_string();
        let value = self.values.value(name);
        let reason = self.model.intent(&intent_record(name)).map(reason_of);
        let mut set_by = self.story.set_by(&Asked::Parameter {
            name,
            now: &written,
        });
        if let (Some(set), Some(reason)) = (&mut set_by, &reason)
            && set.reason.as_ref() == Some(&reason.text)
        {
            set.reason = None;
        }
        Some(ParameterBehind {
            name: name.to_string(),
            written,
            value_resolved: value.map(|v| v.value),
            unit: value.and_then(unit_of),
            reason,
            set_by,
        })
    }
}

/// A single value of a feature as text, and whether it is a quantity, which
/// an expression can stand for. None for a value with several parts, such as
/// the face a hole is on.
fn written(path: &str, value: &Value) -> Option<(String, bool)> {
    let text = match value {
        Value::Number(n) => {
            let last = path.rsplit('.').next().unwrap_or(path);
            let key = last.split('[').next().unwrap_or(last);
            let unit = match key {
                _ if key.ends_with("_mm") => " mm",
                _ if key.ends_with("_deg") => " deg",
                _ => "",
            };
            format!("{}{unit}", n.as_f64()?)
        }
        Value::Object(map) if map.len() == 1 => map.get("expr")?.as_str()?.to_string(),
        Value::String(word) => return Some((word.clone(), false)),
        Value::Bool(on) => return Some((on.to_string(), false)),
        _ => return None,
    };
    Some((text, true))
}

fn reason_of(record: &Intent) -> Reason {
    Reason {
        text: record.text.clone(),
        by: match record.author {
            Author::User => By::User,
            Author::Ai => By::Ai,
        },
        at: record.at.clone(),
    }
}

/// The rule, the tables and the standard part of `drawn`, into `answer`.
fn explain_drawn(drawn: Drawn, answer: &mut Explanation) {
    answer.rule = Some(drawn.rule.name().to_string());
    answer.standard_part = drawn.standard;
    answer.fits = drawn.rows.into_iter().map(row).collect();
    if let Some(fit) = drawn.fit {
        answer.fit_source = Some(fit.source);
        answer.calibrated = Some(fit.calibrated);
        answer.corrected = fit.own;
    }
    answer.hook = drawn.hook.map(|hook| HookBend {
        strain_pct: hook.strain_pct,
        repeated: hook.use_ == SnapUse::Repeated,
    });
}

fn number(worked: Worked) -> WorkedNumber {
    WorkedNumber {
        name: worked.name.to_string(),
        // A tenth of a micrometre, as its terms are kept: 1.5 nozzles are
        // 0.6 mm and not a hair more.
        value_resolved: (worked.value * 1e4).round() / 1e4,
        from: worked
            .terms
            .into_iter()
            .map(|term| NumberTerm {
                what: name_of(&term.what),
                times: term.times,
                value_resolved: term.value,
                sources: term.sources,
            })
            .collect(),
    }
}

fn row(row: Row) -> FitRow {
    FitRow {
        value: name_of(&row.value),
        table_mm: row.table_mm,
        per_side_mm: row.per_side_mm,
        at_mm: row.at_mm,
        not_measured: row.stand_in.map(|stand_in| name_of(&stand_in)),
        sources: row.sources,
    }
}

/// The name of a unit variant, as serde writes it.
fn name_of<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name,
        _ => String::new(),
    }
}

/// The target `part` is made for, or why there is none.
fn made_for(model: &ProjectState, part: &str) -> Result<Target, ToolError> {
    match target::made_for(model, part) {
        Some((_, Ok(target))) => Ok(target),
        Some((name, Err(err))) => {
            let err = invalid("part", err.to_string()).in_part(part);
            // An entry that does not read is quoted by its error (NF-12).
            Err(if target::imported_printer(model, &name) {
                err.quoting_outside_text()
            } else {
                err
            })
        }
        None => Err(invalid(
            "part",
            format!(
                "part {part:?} has no manufacturing target, and the project has no default; \
                 set_target gives it one"
            ),
        )
        .in_part(part)),
    }
}

/// `get_fit@1`: what a hole kind and size, or a fit class, comes to in the
/// fit table `part` is built with, before a feature uses it.
pub fn get_fit(input: &GetFitInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    if model.part(part).is_none() {
        return Err(invalid("part", format!("there is no part {part:?}")));
    }
    let wanted = input
        .wanted()
        .map_err(|problem| ToolError::invalid(problem.field, problem.message))?;
    let target = made_for(model, part)?;
    let table = &target.fit_table;
    let refused = |e: acw_rules::Error| invalid("size", e.to_string());
    let (standard_part, numbers, rows) = match wanted {
        FitFor::Class(class) => (None, Vec::new(), vec![(row_of(class), 0.0)]),
        FitFor::Hole(kind, size) => {
            let parts = standard::builtin().map_err(|e| ToolError::denied(e.to_string()))?;
            let sized = hole::hole(parts, kind.into(), size.as_str(), table).map_err(refused)?;
            let numbers = worked::hole(&sized, parts, table).map_err(refused)?;
            let rows = sized.uses.iter().map(|value| (*value, sized.held_mm));
            let rows = rows.collect();
            (Some(sized.part), numbers, rows)
        }
    };
    let uses: Vec<hole::FitValue> = rows.iter().map(|(value, _)| *value).collect();
    let rows: Result<Vec<Row>, _> = rows
        .into_iter()
        .map(|(value, at_mm)| worked::row(value, at_mm, table))
        .collect();
    let mut outcome = Outcome::measured(&FoundFit {
        made_for: target.made_for(),
        standard_part,
        numbers: numbers.into_iter().map(number).collect(),
        fits: rows.map_err(refused)?.into_iter().map(row).collect(),
        fit_source: table.fit_source_of(&uses),
        calibrated: uses.iter().all(|value| table.knows(*value)),
    });
    outcome.affected = vec![part.to_string()];
    outcome.quotes_outside_text = model
        .target_of(part)
        .is_some_and(|name| target::imported_printer(model, name));
    Ok(outcome)
}

fn row_of(class: FitClass) -> hole::FitValue {
    match class {
        FitClass::Press => hole::FitValue::Press,
        FitClass::Sliding => hole::FitValue::Sliding,
        FitClass::Loose => hole::FitValue::Loose,
    }
}
