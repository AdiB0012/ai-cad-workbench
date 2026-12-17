//! A project's named parameters (F-102), and which features a change to one
//! of them rebuilds.
//!
//! Each parameter is an expression that may use other parameters. The set is
//! evaluated in dependency order. A parameter with an error does not stop the
//! others: it gets its own error, and the parameters that use it get
//! [`Error::Upstream`]. Parameters that depend on each other in a loop each
//! get [`Error::Cycle`] with the loop's path.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::Error;
use crate::expr::{Expr, Func, parse};
use crate::units::{Dimension, Quantity, unit};

/// The longest parameter name allowed.
pub const MAX_NAME_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq)]
struct Parameter {
    source: String,
    expr: Expr,
}

/// Named parameters, in name order so every evaluation runs the same way.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParameterSet {
    params: BTreeMap<String, Parameter>,
}

/// The result of evaluating a [`ParameterSet`]: a value or an error for
/// every parameter.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Evaluation {
    pub values: BTreeMap<String, Quantity>,
    pub errors: BTreeMap<String, Error>,
}

impl Evaluation {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }

    pub fn value(&self, name: &str) -> Option<Quantity> {
        self.values.get(name).copied()
    }

    /// Evaluate an expression that uses these parameters, as a feature input
    /// does, and check that it has the dimension the input needs.
    pub fn resolve(&self, source: &str, expected: Dimension) -> Result<f64, Error> {
        let expr = parse(source)?;
        for name in expr.names() {
            if self.errors.contains_key(&name) {
                return Err(Error::Upstream { failed: name });
            }
        }
        let q = expr.eval(&|name: &str| self.value(name))?;
        if q.dimension != expected {
            return Err(Error::WrongDimension {
                expected,
                found: q.dimension,
            });
        }
        Ok(q.value)
    }
}

/// Check a parameter name: lower case letters, digits and `_`, starting with
/// a letter, at most [`MAX_NAME_LEN`] long, and not a unit or a function.
pub fn check_name(name: &str) -> Result<(), Error> {
    let bad = |reason| {
        Err(Error::BadName {
            name: name.to_string(),
            reason,
        })
    };
    let mut chars = name.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_lowercase()) {
        return bad("it must start with a lower-case letter");
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return bad("it may only hold lower-case letters, digits and _");
    }
    if name.len() > MAX_NAME_LEN {
        return bad("it is longer than 64 characters");
    }
    if unit(name).is_some() {
        return bad("it is the name of a unit");
    }
    if Func::NAMES.contains(&name) {
        return bad("it is the name of a function");
    }
    Ok(())
}

impl ParameterSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add or change a parameter. The name and the syntax are checked here;
    /// units, unknown names and cycles show up in [`Self::evaluate`], since
    /// they depend on the other parameters.
    pub fn set(&mut self, name: &str, source: &str) -> Result<(), Error> {
        check_name(name)?;
        let expr = parse(source)?;
        self.params.insert(
            name.to_string(),
            Parameter {
                source: source.to_string(),
                expr,
            },
        );
        Ok(())
    }

    /// Remove a parameter and return its expression.
    pub fn remove(&mut self, name: &str) -> Option<String> {
        self.params.remove(name).map(|p| p.source)
    }

    /// The expression of a parameter, as written.
    pub fn source(&self, name: &str) -> Option<&str> {
        self.params.get(name).map(|p| p.source.as_str())
    }

    /// Every parameter name, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.params.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.params.len()
    }

    pub fn is_empty(&self) -> bool {
        self.params.is_empty()
    }

    /// The parameters an expression of this set uses directly.
    pub fn uses(&self, name: &str) -> BTreeSet<String> {
        self.params
            .get(name)
            .map(|p| p.expr.names())
            .unwrap_or_default()
    }

    /// Every parameter whose value can change when `name` changes: `name`
    /// itself and everything that uses it, directly or not.
    pub fn dependents(&self, name: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::from([name.to_string()]);
        let mut frontier = vec![name.to_string()];
        while let Some(current) = frontier.pop() {
            for (other, p) in &self.params {
                if !found.contains(other) && p.expr.names().contains(&current) {
                    found.insert(other.clone());
                    frontier.push(other.clone());
                }
            }
        }
        found
    }

    /// Evaluate every parameter, dependencies first.
    pub fn evaluate(&self) -> Evaluation {
        let mut walk = Walk {
            set: self,
            state: BTreeMap::new(),
            stack: Vec::new(),
            out: Evaluation::default(),
        };
        for name in self.params.keys() {
            walk.visit(name);
        }
        walk.out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Visiting,
    Done,
}

struct Walk<'a> {
    set: &'a ParameterSet,
    state: BTreeMap<String, State>,
    stack: Vec<String>,
    out: Evaluation,
}

impl Walk<'_> {
    fn visit(&mut self, name: &str) {
        match self.state.get(name) {
            Some(State::Done) => return,
            Some(State::Visiting) => {
                // A loop: every parameter from the first visit of `name` to
                // the top of the stack is part of it.
                let start = self.stack.iter().position(|n| n == name).unwrap_or(0);
                let mut path: Vec<String> = self.stack[start..].to_vec();
                path.push(name.to_string());
                for member in &self.stack[start..] {
                    self.out
                        .errors
                        .entry(member.clone())
                        .or_insert_with(|| Error::Cycle { path: path.clone() });
                }
                return;
            }
            None => {}
        }
        let Some(param) = self.set.params.get(name) else {
            return; // an unknown name: the parameter that uses it reports it
        };
        self.state.insert(name.to_string(), State::Visiting);
        self.stack.push(name.to_string());
        let deps = param.expr.names();
        for dep in &deps {
            self.visit(dep);
        }
        self.stack.pop();
        self.state.insert(name.to_string(), State::Done);
        if self.out.errors.contains_key(name) {
            return; // part of a loop, already reported
        }
        if let Some(failed) = deps.iter().find(|d| self.out.errors.contains_key(*d)) {
            self.out.errors.insert(
                name.to_string(),
                Error::Upstream {
                    failed: failed.clone(),
                },
            );
            return;
        }
        let values = &self.out.values;
        match param.expr.eval(&|n: &str| values.get(n).copied()) {
            Ok(q) => {
                self.out.values.insert(name.to_string(), q);
            }
            Err(err) => {
                self.out.errors.insert(name.to_string(), err);
            }
        }
    }
}

/// Which features use which parameters, built from the expressions in each
/// feature's inputs. A parameter change rebuilds every feature that uses the
/// parameter or a parameter that depends on it (F-102), and no other.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeatureUses {
    uses: BTreeMap<String, BTreeSet<String>>,
}

impl FeatureUses {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the expressions of one feature's inputs. Calling it again for
    /// the same feature replaces what it recorded before.
    pub fn record<'s>(
        &mut self,
        feature: &str,
        expressions: impl IntoIterator<Item = &'s str>,
    ) -> Result<(), Error> {
        let mut names = BTreeSet::new();
        for source in expressions {
            names.extend(parse(source)?.names());
        }
        self.uses.insert(feature.to_string(), names);
        Ok(())
    }

    pub fn forget(&mut self, feature: &str) {
        self.uses.remove(feature);
    }

    /// The parameters a feature uses directly.
    pub fn parameters_of(&self, feature: &str) -> BTreeSet<String> {
        self.uses.get(feature).cloned().unwrap_or_default()
    }

    /// The features to rebuild when `changed` changes.
    pub fn affected(&self, params: &ParameterSet, changed: &str) -> BTreeSet<String> {
        let reach = params.dependents(changed);
        self.uses
            .iter()
            .filter(|(_, names)| !names.is_disjoint(&reach))
            .map(|(feature, _)| feature.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(pairs: &[(&str, &str)]) -> ParameterSet {
        let mut s = ParameterSet::new();
        for (name, source) in pairs {
            s.set(name, source).unwrap();
        }
        s
    }

    #[test]
    fn parameters_resolve_in_dependency_order() {
        let s = set(&[
            ("wheelbase", "3400 mm / scale"),
            ("scale", "7"),
            ("half", "wheelbase / 2"),
        ]);
        let e = s.evaluate();
        assert!(e.is_ok(), "{:?}", e.errors);
        assert_eq!(e.value("wheelbase").unwrap().display(), "485.71 mm");
        assert_eq!(e.value("half").unwrap().display(), "242.86 mm");
        assert_eq!(e.value("scale").unwrap().dimension, Dimension::NONE);
    }

    #[test]
    fn a_loop_names_its_path_and_does_not_stop_the_rest() {
        let s = set(&[
            ("a", "b + 1 mm"),
            ("b", "c"),
            ("c", "a"),
            ("d", "a * 2"),
            ("e", "5 mm"),
        ]);
        let e = s.evaluate();
        let path = vec!["a".to_string(), "b".into(), "c".into(), "a".into()];
        for member in ["a", "b", "c"] {
            assert_eq!(
                e.errors.get(member),
                Some(&Error::Cycle { path: path.clone() }),
                "{member}"
            );
        }
        assert_eq!(
            e.errors.get("d"),
            Some(&Error::Upstream { failed: "a".into() })
        );
        assert_eq!(e.value("e"), Some(Quantity::length_mm(5.0)));
    }

    #[test]
    fn a_parameter_that_uses_itself_is_a_loop() {
        let e = set(&[("x", "x + 1")]).evaluate();
        assert_eq!(
            e.errors.get("x"),
            Some(&Error::Cycle {
                path: vec!["x".into(), "x".into()]
            })
        );
    }

    #[test]
    fn unit_mismatches_and_unknown_names_are_per_parameter() {
        let s = set(&[
            ("bad", "1 mm + 90 deg"),
            ("typo", "wal * 2"),
            ("ok", "2 mm"),
            ("uses_bad", "bad"),
        ]);
        let e = s.evaluate();
        assert!(matches!(
            e.errors.get("bad"),
            Some(Error::UnitMismatch { op: "+", .. })
        ));
        assert_eq!(
            e.errors.get("typo"),
            Some(&Error::UnknownName { name: "wal".into() })
        );
        assert_eq!(
            e.errors.get("uses_bad"),
            Some(&Error::Upstream {
                failed: "bad".into()
            })
        );
        assert_eq!(e.value("ok"), Some(Quantity::length_mm(2.0)));
    }

    #[test]
    fn names_are_checked() {
        let mut s = ParameterSet::new();
        for bad in [
            "Wall",
            "2wall",
            "wall-t",
            "",
            "mm",
            "deg",
            "sin",
            "max",
            &"a".repeat(65),
        ] {
            assert!(
                matches!(s.set(bad, "1"), Err(Error::BadName { .. })),
                "{bad:?}"
            );
        }
        assert!(s.set("wall_t2", "1 mm").is_ok());
        assert!(s.set(&"a".repeat(64), "1").is_ok());
        assert!(matches!(s.set("x", "1 mm +"), Err(Error::Parse { .. })));
        assert_eq!(s.source("wall_t2"), Some("1 mm"));
    }

    #[test]
    fn dependents_follow_every_path() {
        let s = set(&[
            ("a", "1 mm"),
            ("b", "a * 2"),
            ("c", "b + a"),
            ("d", "4 mm"),
            ("e", "c"),
        ]);
        let names: Vec<String> = s.dependents("a").into_iter().collect();
        assert_eq!(names, ["a", "b", "c", "e"]);
        assert_eq!(s.dependents("d").len(), 1);
        assert_eq!(s.uses("c").into_iter().collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn a_parameter_change_rebuilds_exactly_the_features_that_use_it() {
        let s = set(&[
            ("base_t", "4 mm"),
            ("plate_h", "50 mm"),
            ("axis_h", "base_t + plate_h / 2"),
        ]);
        let mut uses = FeatureUses::new();
        uses.record("base", ["base_t"]).unwrap();
        uses.record("motor_plate", ["plate_h", "3 mm"]).unwrap();
        uses.record("motor_bore", ["axis_h"]).unwrap();
        uses.record("gussets", ["2 mm"]).unwrap();
        let rebuild: Vec<String> = uses.affected(&s, "base_t").into_iter().collect();
        assert_eq!(rebuild, ["base", "motor_bore"]);
        let rebuild: Vec<String> = uses.affected(&s, "plate_h").into_iter().collect();
        assert_eq!(rebuild, ["motor_bore", "motor_plate"]);
        uses.forget("motor_bore");
        assert_eq!(uses.affected(&s, "base_t").len(), 1);
    }

    #[test]
    fn feature_inputs_resolve_with_their_expected_unit() {
        let e = set(&[("floor_t", "3 mm"), ("bad", "x")]).evaluate();
        assert_eq!(e.resolve("floor_t + 2 mm", Dimension::LENGTH), Ok(5.0));
        assert!(matches!(
            e.resolve("floor_t", Dimension::ANGLE),
            Err(Error::WrongDimension {
                expected: Dimension::ANGLE,
                found: Dimension::LENGTH
            })
        ));
        assert_eq!(
            e.resolve("bad * 2", Dimension::LENGTH),
            Err(Error::Upstream {
                failed: "bad".into()
            })
        );
        assert_eq!(
            e.resolve("nope", Dimension::LENGTH),
            Err(Error::UnknownName {
                name: "nope".into()
            })
        );
    }

    #[test]
    fn evaluation_is_the_same_every_time() {
        let s = set(&[
            ("a", "3400 mm / b"),
            ("b", "7"),
            ("c", "sqrt(a * a + 1 mm * 1 mm)"),
        ]);
        assert_eq!(s.evaluate(), s.evaluate());
    }
}
