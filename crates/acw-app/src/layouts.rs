//! The layout the open project started from, as the window shows it (F-413;
//! architecture, "Layouts to start from"): what is in each slot and whether
//! each rule holds.
//!
//! The rules are in [`acw_core::layout`], and the files a new project starts
//! from in [`acw_tools::layouts`].

use std::collections::BTreeMap;

use acw_core::layout::{Beside, Miss, Published};
use acw_core::{Evaluation, ProjectState};
use acw_rules::component::Category;
use acw_tools::assembly::slot_input;
use serde::Serialize;
use serde_json::{Map, Value};

/// The layout slice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LayoutView {
    pub name: String,
    pub slots: Vec<SlotView>,
    pub rules: Vec<RuleView>,
    /// Where its proportions were published.
    pub sources: Vec<Published>,
}

/// A place for a bought component.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlotView {
    pub id: String,
    pub name: String,
    pub kinds: Vec<Category>,
    /// The component in it, by its id. `None` while it waits for one.
    pub component: Option<String>,
    /// The part that brings it along, when it does not stand there by itself.
    pub brought_by: Option<String>,
    /// What a part holds for it beside it, while it waits for one.
    pub beside: Option<BesideView>,
    /// The component of the library that suits it, by its id.
    pub proposed: Option<String>,
    /// Its place as `place_part@1` takes it, without the component.
    pub input: Map<String, Value>,
}

/// A component that a part holds, and why it does not fill the slot it may be
/// meant for.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BesideView {
    pub component: String,
    pub part: String,
    #[serde(flatten)]
    pub why: Beside,
}

/// A rule of the layout.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuleView {
    pub id: String,
    pub text: String,
    /// What is wrong, while it does not hold.
    pub miss: Option<Miss>,
    /// Why the user let go of it. It is checked no more.
    pub left: Option<String>,
}

/// A rule that a waiting change lets go of or takes up again.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuleChange {
    pub rule: String,
    pub text: String,
    /// Why it goes. `None` when it is taken up again.
    pub why: Option<String>,
}

/// The slice of `state`. `None` for a project that started empty.
pub fn view(state: &ProjectState, evaluation: &Evaluation) -> Option<LayoutView> {
    let layout = state.layout();
    if layout.is_empty() {
        return None;
    }
    let mut beside = layout.beside(state, evaluation);
    let slots = layout.slots.iter().map(|slot| {
        let alone = slot.holds(state).map(str::to_string);
        let brought = match alone {
            None => layout.brings(&slot.id, state, evaluation),
            Some(_) => None,
        };
        let (component, brought_by) = match brought {
            Some((it, _)) => (Some(it.component), Some(it.part.to_string())),
            None => (alone, None),
        };
        SlotView {
            id: slot.id.clone(),
            name: slot.name.clone(),
            kinds: slot.kinds.clone(),
            component,
            brought_by,
            beside: beside.remove(slot.id.as_str()).map(|(it, why)| BesideView {
                component: it.component,
                part: it.part.to_string(),
                why,
            }),
            proposed: slot.proposed.clone(),
            input: slot_input(slot),
        }
    });
    let rules = layout.rules.iter().map(|rule| RuleView {
        id: rule.id.clone(),
        text: rule.text.clone(),
        miss: match rule.left {
            Some(_) => None,
            None => layout.miss(rule, state, evaluation),
        },
        left: rule.left.clone(),
    });
    Some(LayoutView {
        name: layout.name.clone(),
        slots: slots.collect(),
        rules: rules.collect(),
        sources: layout.sources.clone(),
    })
}

/// The rules that `staged` lets go of or takes up again, in the layout's
/// order.
pub fn rule_changes(committed: &ProjectState, staged: &ProjectState) -> Vec<RuleChange> {
    let was: BTreeMap<&str, bool> = committed
        .layout()
        .rules
        .iter()
        .map(|rule| (rule.id.as_str(), rule.left.is_some()))
        .collect();
    let rules = staged.layout().rules.iter();
    rules
        .filter(|rule| {
            let was = was.get(rule.id.as_str());
            was.is_some_and(|was| *was != rule.left.is_some())
        })
        .map(|rule| RuleChange {
            rule: rule.id.clone(),
            text: rule.text.clone(),
            why: rule.left.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    // Tests build their fixtures with unwrap.
    #![allow(clippy::unwrap_used)]

    use super::*;
    use acw_core::{ChangeSet, Layout};
    use serde_json::json;

    fn state(track: &str, left: Option<&str>) -> ProjectState {
        let mut rule = json!({ "id": "width", "text": "The wheels stay within the width.",
            "checks": [{ "kind": "size", "value": "track", "most": "200 mm" }] });
        if let Some(why) = left {
            rule["left"] = json!(why);
        }
        let layout: Layout = serde_json::from_value(json!({
            "id": "rc_car", "name": "RC car",
            "slots": [{ "id": "motor", "name": "Motor", "kinds": ["motor_brushless"], "proposed": "some-motor",
                        "place": { "part": "motor", "on": { "skeleton": "motor_axis" },
                                   "offset": ["0 mm", "track / 2", "0 mm"] } }],
            "rules": [rule]
        }))
        .unwrap();
        let change = ChangeSet::default()
            .set_parameter("track", track)
            .set_layout(layout);
        let mut state = ProjectState::new();
        state.apply(&change).unwrap();
        state
    }

    #[test]
    fn a_slot_shows_what_it_waits_for_and_a_rule_what_is_wrong() {
        let shown = |state: &ProjectState| view(state, &state.params().evaluate()).unwrap();
        let good = shown(&state("180 mm", None));
        assert_eq!(good.slots[0].proposed.as_deref(), Some("some-motor"));
        assert_eq!(good.slots[0].component, None);
        assert_eq!(
            Value::Object(good.slots[0].input.clone()),
            json!({ "part": "motor", "on": { "skeleton": "motor_axis" },
                    "offset_mm": [0.0, { "expr": "track / 2" }, 0.0] })
        );
        assert_eq!(good.rules[0].miss, None);
        let wide = shown(&state("210 mm", None));
        assert_eq!(
            json!(wide.rules[0].miss),
            json!({ "why": "out", "is_mm": 210.0, "most_mm": 200.0 })
        );
        // One that was let go of is not looked at.
        let left = shown(&state("210 mm", Some("Wide tyres")));
        assert_eq!(left.rules[0].miss, None);
        assert_eq!(left.rules[0].left.as_deref(), Some("Wide tyres"));
        let empty = ProjectState::new();
        assert_eq!(view(&empty, &empty.params().evaluate()), None);
    }

    #[test]
    fn a_change_names_the_rules_that_go_and_come_back() {
        let (kept, gone) = (state("180 mm", None), state("180 mm", Some("Wide tyres")));
        let why = |was: &ProjectState, now: &ProjectState| -> Vec<Option<String>> {
            rule_changes(was, now).into_iter().map(|c| c.why).collect()
        };
        assert_eq!(why(&kept, &gone), [Some("Wide tyres".to_string())]);
        assert_eq!(why(&gone, &kept), [None]);
        assert!(why(&gone, &gone).is_empty());
        // A project that starts from a layout leaves none of its rules.
        assert!(why(&ProjectState::new(), &kept).is_empty());
    }
}
