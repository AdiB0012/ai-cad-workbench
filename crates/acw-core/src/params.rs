//! A project's named parameters (F-102), and which features a change to one
//! of them rebuilds.
//!
//! Each parameter is an expression that may use other parameters. The set is
//! evaluated in dependency order. A parameter with an error does not stop the
//! others: it gets its own error, and the parameters that use it get
//! [`Error::Upstream`]. Parameters that depend on each other in a loop each
//! get [`Error::Cycle`] with a loop through them.
//!
//! The walk is iterative (Tarjan's strongly connected components), so a long
//! chain of parameters cannot overflow the stack. Its work grows with the
//! number of parameters and uses, and its result does not depend on the
//! order it visits the parameters in.
//!
//! One name is built in: [`SCALE`] is the 7 of a project of 1:7 (F-103), so
//! `3400 mm / scale` is a size of the real thing at the size of the model.
//! It is a plain number and no parameter: it is set with the project's scale
//! and stands in no list. A project from before it was built in may have a
//! parameter of that name, which then counts.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::error::Error;
use crate::expr::{Expr, Func, parse};
use crate::memo::Memo;
use crate::units::{Dimension, Quantity, unit};

/// The longest parameter name allowed.
pub const MAX_NAME_LEN: usize = 64;

/// How many times larger the real thing is than the project (F-103).
pub const SCALE: &str = "scale";

#[derive(Debug, Clone, PartialEq)]
struct Parameter {
    source: String,
    expr: Expr,
    /// The names the expression uses, found once when it is set.
    names: BTreeSet<String>,
}

/// Named parameters, in name order so every evaluation runs the same way.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParameterSet {
    params: BTreeMap<String, Parameter>,
    /// What [`SCALE`] is worth; 1 when absent.
    one_to: Option<f64>,
    evaluated: Memo<Arc<Evaluation>>,
}

/// The result of evaluating a [`ParameterSet`]: a value or an error for
/// every parameter.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Evaluation {
    pub values: BTreeMap<String, Quantity>,
    pub errors: BTreeMap<String, Error>,
    /// The parameters that hold what was typed for them: their own
    /// expression uses no other one, or is the bare name of one that holds
    /// what was typed.
    typed: BTreeSet<String>,
    /// What [`SCALE`] is worth, unless a parameter has the name.
    one_to: Option<f64>,
}

impl Evaluation {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }

    pub fn value(&self, name: &str) -> Option<Quantity> {
        let built_in = || {
            let is_scale = name == SCALE && !self.errors.contains_key(name);
            is_scale.then(|| Quantity::new(self.one_to(), Dimension::NONE))
        };
        self.values.get(name).copied().or_else(built_in)
    }

    /// How many times larger the real thing is than the project (F-103): the
    /// 7 of 1:7.
    pub fn one_to(&self) -> f64 {
        self.one_to.unwrap_or(1.0)
    }

    /// Whether `source` holds a value as it was typed: it uses no parameter,
    /// or is the bare name of one that holds what was typed. When such a
    /// value is wrong, the typing is at fault. A size worked out from others,
    /// such as `plate_t - 3 mm`, goes wrong by a change that is right in
    /// itself (F-107).
    pub fn is_typed(&self, source: &str) -> bool {
        parse(source).is_ok_and(|expr| self.holds_typed(&expr))
    }

    fn holds_typed(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Name(name) => self.typed.contains(name),
            other => other.names().is_empty(),
        }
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
        let names = expr.names();
        self.evaluated = Memo::default();
        self.params.insert(
            name.to_string(),
            Parameter {
                source: source.to_string(),
                expr,
                names,
            },
        );
        Ok(())
    }

    /// Sets what [`SCALE`] is worth; 1 is as large as the real thing.
    pub(crate) fn set_one_to(&mut self, one_to: f64) {
        let one_to = (one_to != 1.0).then_some(one_to);
        if self.one_to != one_to {
            self.evaluated = Memo::default();
            self.one_to = one_to;
        }
    }

    /// Everything that follows the project's scale: each parameter that uses
    /// [`SCALE`], directly or not, and the name itself for an expression of a
    /// feature that uses it. Empty where a parameter has the name, since that
    /// one is a number of the user's own.
    pub fn followers(&self) -> BTreeSet<String> {
        if self.params.contains_key(SCALE) {
            return BTreeSet::new();
        }
        self.dependents(SCALE)
    }

    /// Remove a parameter and return its expression.
    pub fn remove(&mut self, name: &str) -> Option<String> {
        self.evaluated = Memo::default();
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
            .map(|p| p.names.clone())
            .unwrap_or_default()
    }

    /// Every parameter whose value can change when `name` changes: `name`
    /// itself and everything that uses it, directly or not.
    pub fn dependents(&self, name: &str) -> BTreeSet<String> {
        let mut users: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (other, p) in &self.params {
            for used in &p.names {
                users.entry(used.as_str()).or_default().push(other.as_str());
            }
        }
        let mut found = BTreeSet::from([name.to_string()]);
        let mut frontier = vec![name];
        while let Some(current) = frontier.pop() {
            for user in users.get(current).into_iter().flatten() {
                if found.insert((*user).to_string()) {
                    frontier.push(user);
                }
            }
        }
        found
    }

    /// Every parameter, evaluated, dependencies first. It is worked out once
    /// and kept until a parameter changes.
    pub fn evaluate(&self) -> Arc<Evaluation> {
        self.evaluated.get(|| Arc::new(self.worked_out())).clone()
    }

    fn worked_out(&self) -> Evaluation {
        let mut out = Evaluation {
            one_to: self.one_to,
            ..Evaluation::default()
        };
        let graph = self.graph();
        // Tarjan emits each group of parameters after every group it uses,
        // which is the order to evaluate them in.
        for group in groups(&graph) {
            let looped = group.len() > 1
                || group.first().is_some_and(|n| {
                    graph
                        .get(n.as_str())
                        .is_some_and(|used| used.contains(&n.as_str()))
                });
            if looped {
                for (member, path) in loops(&graph, &group) {
                    out.errors.insert(member, Error::Cycle { path });
                }
                continue;
            }
            for name in group {
                let Some(param) = self.params.get(name.as_str()) else {
                    continue; // groups hold only parameters of this set
                };
                if out.holds_typed(&param.expr) {
                    out.typed.insert(name.clone());
                }
                if let Some(failed) = param.names.iter().find(|d| out.errors.contains_key(*d)) {
                    let failed = failed.clone();
                    out.errors.insert(name, Error::Upstream { failed });
                    continue;
                }
                match param.expr.eval(&|n: &str| out.value(n)) {
                    Ok(q) => {
                        out.values.insert(name, q);
                    }
                    Err(err) => {
                        out.errors.insert(name, err);
                    }
                }
            }
        }
        out
    }

    /// For each parameter, the parameters of this set it uses, in name
    /// order. Names that are not parameters are left out; evaluation reports
    /// them.
    fn graph(&self) -> Graph<'_> {
        self.params
            .iter()
            .map(|(name, p)| {
                let used = p
                    .names
                    .iter()
                    .filter(|n| self.params.contains_key(*n))
                    .map(String::as_str)
                    .collect();
                (name.as_str(), used)
            })
            .collect()
    }
}

/// Each parameter and the parameters it uses.
type Graph<'a> = BTreeMap<&'a str, Vec<&'a str>>;

/// The parameters `name` uses.
fn edges<'g, 'a>(graph: &'g Graph<'a>, name: &str) -> &'g [&'a str] {
    graph.get(name).map_or(&[], Vec::as_slice)
}

/// Strongly connected components, by Tarjan's algorithm without recursion.
/// Each group comes after every group its members use, and holds its
/// members in name order.
fn groups(graph: &Graph<'_>) -> Vec<Vec<String>> {
    struct Node {
        index: usize,
        low: usize,
        on_stack: bool,
    }
    let mut nodes: BTreeMap<&str, Node> = BTreeMap::new();
    let mut stack: Vec<&str> = Vec::new();
    let mut groups = Vec::new();
    let mut next_index = 0;
    for &root in graph.keys() {
        if nodes.contains_key(root) {
            continue;
        }
        // Each frame is a parameter and the position of its next edge.
        let mut frames: Vec<(&str, usize)> = Vec::new();
        let mut enter = Some(root);
        loop {
            if let Some(v) = enter.take() {
                nodes.insert(
                    v,
                    Node {
                        index: next_index,
                        low: next_index,
                        on_stack: true,
                    },
                );
                next_index += 1;
                stack.push(v);
                frames.push((v, 0));
            }
            let Some(frame) = frames.last_mut() else {
                break;
            };
            let v = frame.0;
            if let Some(&w) = edges(graph, v).get(frame.1) {
                frame.1 += 1;
                match nodes.get(w) {
                    None => enter = Some(w),
                    Some(n) if n.on_stack => {
                        let w_index = n.index;
                        if let Some(node) = nodes.get_mut(v) {
                            node.low = node.low.min(w_index);
                        }
                    }
                    Some(_) => {}
                }
                continue;
            }
            // Every edge of v is done.
            frames.pop();
            let (v_index, v_low) = nodes.get(v).map_or((0, 0), |n| (n.index, n.low));
            if let Some(&(parent, _)) = frames.last()
                && let Some(node) = nodes.get_mut(parent)
            {
                node.low = node.low.min(v_low);
            }
            if v_low == v_index {
                let mut group = Vec::new();
                while let Some(w) = stack.pop() {
                    if let Some(node) = nodes.get_mut(w) {
                        node.on_stack = false;
                    }
                    group.push(w.to_string());
                    if w == v {
                        break;
                    }
                }
                group.sort();
                groups.push(group);
            }
        }
    }
    groups
}

/// The longest loop an [`Error::Cycle`] spells out. A longer loop shows its
/// first names, then `…`, then the name it started from.
pub const MAX_LOOP_SHOWN: usize = 8;

/// A loop through every member of a looped `group`, as a path that starts
/// and ends with that member. A member gets the shortest loop from itself,
/// unless it lies on a loop found for an earlier member: that loop is then
/// turned round to start at it. So a ring of any length costs one search.
fn loops(graph: &Graph<'_>, group: &[String]) -> BTreeMap<String, Vec<String>> {
    let inside: BTreeSet<&str> = group.iter().map(String::as_str).collect();
    let mut out = BTreeMap::new();
    for member in group {
        if out.contains_key(member) {
            continue;
        }
        // The graph's own copy of the name lives as long as the graph.
        let Some((&start, _)) = graph.get_key_value(member.as_str()) else {
            continue;
        };
        let ring = shortest_loop(graph, &inside, start);
        for (i, on) in ring.iter().enumerate() {
            if !out.contains_key(*on) {
                out.insert((*on).to_string(), shown(&ring, i));
            }
        }
    }
    out
}

/// The loop `ring` read from position `start`, closed, and shortened to
/// [`MAX_LOOP_SHOWN`] names.
fn shown(ring: &[&str], start: usize) -> Vec<String> {
    let len = ring.len();
    let mut path: Vec<String> = (0..len.min(MAX_LOOP_SHOWN))
        .map(|k| ring[(start + k) % len].to_string())
        .collect();
    if len > MAX_LOOP_SHOWN {
        path.push("…".to_string());
    }
    path.push(ring[start].to_string());
    path
}

/// The shortest loop from `start` back to itself inside a group, without
/// the closing repeat of `start`. Neighbours are taken in name order, so the
/// loop is always the same one.
fn shortest_loop<'a>(graph: &Graph<'a>, inside: &BTreeSet<&str>, start: &'a str) -> Vec<&'a str> {
    let mut came_from: BTreeMap<&str, &str> = BTreeMap::new();
    let mut queue = std::collections::VecDeque::from([start]);
    while let Some(v) = queue.pop_front() {
        for &w in edges(graph, v) {
            if w == start {
                // Follow the parents back from v to start, then turn the
                // list round.
                let mut ring = vec![v];
                let mut at = v;
                while at != start {
                    at = came_from.get(at).copied().unwrap_or(start);
                    ring.push(at);
                }
                ring.reverse();
                return ring;
            }
            if inside.contains(w) && !came_from.contains_key(w) {
                came_from.insert(w, v);
                queue.push_back(w);
            }
        }
    }
    // Not reached for a looped group; a lone name is the safe answer.
    vec![start]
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

    /// F-103: `scale` is built in, and a size that uses it follows the scale.
    /// Nothing else moves.
    #[test]
    fn the_scale_is_a_name_every_expression_knows() {
        let mut s = set(&[
            ("wheelbase", "3400 mm / scale"),
            ("half", "wheelbase / 2"),
            ("wall_t", "2 mm"),
        ]);
        let mm = |s: &ParameterSet, name: &str| s.evaluate().value(name).unwrap().display();
        assert_eq!(
            mm(&s, "wheelbase"),
            "3400.00 mm",
            "as large as the real thing"
        );
        s.set_one_to(7.0);
        assert_eq!(mm(&s, "half"), "242.86 mm");
        s.set_one_to(8.0);
        assert_eq!(mm(&s, "wheelbase"), "425.00 mm");
        assert_eq!(mm(&s, "wall_t"), "2.00 mm");
        let size = s
            .evaluate()
            .resolve("400 mm / scale + wall_t", Dimension::LENGTH);
        assert_eq!(size, Ok(52.0), "a feature's input knows it too");
        assert_eq!(s.evaluate().one_to(), 8.0);
        // It is no parameter: no list has it, and no set of values.
        assert!(!s.names().any(|name| name == SCALE));
        assert!(!s.evaluate().values.contains_key(SCALE));
        let followers: Vec<String> = s.followers().into_iter().collect();
        assert_eq!(followers, ["half", "scale", "wheelbase"]);
        assert!(!s.evaluate().is_typed("400 mm / scale"));
    }

    /// A project from before the name was built in keeps its sizes.
    #[test]
    fn a_parameter_called_scale_counts_before_the_built_in_one() {
        let mut s = set(&[("scale", "5"), ("length", "100 mm / scale")]);
        s.set_one_to(7.0);
        assert_eq!(s.evaluate().value("length").unwrap().display(), "20.00 mm");
        assert!(s.followers().is_empty());
        // One that is wrong is wrong, and not 7.
        s.set("scale", "nothing").unwrap();
        assert_eq!(s.evaluate().value("scale"), None);
        assert!(s.evaluate().errors.contains_key("length"));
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
        // Every member names the loop, starting from itself.
        for (member, path) in [
            ("a", ["a", "b", "c", "a"]),
            ("b", ["b", "c", "a", "b"]),
            ("c", ["c", "a", "b", "c"]),
        ] {
            let path = path.iter().map(|n| n.to_string()).collect();
            assert_eq!(
                e.errors.get(member),
                Some(&Error::Cycle { path }),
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
