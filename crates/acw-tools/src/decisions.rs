//! The two tools of the project's memory (F-212; architecture, "Project
//! memory").
//!
//! `propose_decision@1` changes nothing: it checks what the assistant offers
//! to remember against what the project keeps, and the offer waits on a card.
//! `set_decisions@1` is the user's word: a hand edit, or the offer they
//! clicked. It takes the whole list, so what the user saw is what is kept.

pub use acw_core::decisions::same;
use acw_core::decisions::{self, Decision};
use acw_core::{ChangeSet, ProjectState};

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::tools::propose_decision::{OfferMeasure, ProposeDecisionInput};
use crate::tools::set_decisions::{DecisionsMeasure, SetDecisionsInput};

/// `set_decisions@1`. One the list has already, word for word, keeps its
/// date; the command path stamps every other one.
pub fn set(input: &SetDecisionsInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let kept = |entry: &Decision| {
        let as_it_was = |old: &&Decision| old.decision == entry.decision && old.why == entry.why;
        model.decisions().iter().find(as_it_was).cloned()
    };
    let list: Vec<Decision> = input
        .decisions
        .iter()
        .map(|entry| {
            decision(
                entry.decision.as_str(),
                entry.why.as_ref().map(|t| t.as_str()),
            )
        })
        .map(|entry| kept(&entry).unwrap_or(entry))
        .collect();
    if let Some(problem) = decisions::problem(&list) {
        return Err(ToolError::invalid("decisions", problem));
    }
    let mut outcome = Outcome::measured(&DecisionsMeasure {
        decision_count: list.len(),
    });
    outcome.change = serde_json::to_value(ChangeSet::default().set_decisions(list)).ok();
    Ok(outcome)
}

/// `propose_decision@1`: whether the project could keep it.
pub fn propose(input: &ProposeDecisionInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let there = model.decisions();
    let replaces = match input.replaces {
        None => None,
        Some(number) => Some(number_of(there, number).ok_or_else(|| {
            ToolError::invalid(
                "replaces",
                format!(
                    "there is no decision {number}: leave it out for a new one, or give the \
                     number of one the user made before"
                ),
            )
        })?),
    };
    let entry = decision(
        input.decision.as_str(),
        input.why.as_ref().map(|t| t.as_str()),
    );
    let twin = there
        .iter()
        .find(|old| same(&old.decision, &entry.decision));
    if twin.is_some_and(|old| Some(old) != replaces || old.why == entry.why) {
        return Err(ToolError::invalid(
            "decision",
            "the project keeps this decision already: go on without offering it",
        ));
    }
    let after = with(there, entry, replaces.map(|old| old.decision.as_str()));
    if let Some(problem) = decisions::problem(&after) {
        return Err(ToolError::invalid("decision", problem));
    }
    Ok(Outcome::measured(&OfferMeasure {
        offered: true,
        decision_count: there.len(),
    }))
}

/// The decision with this number, as the list counts them: from 1.
pub fn number_of(list: &[Decision], number: u32) -> Option<&Decision> {
    list.get(usize::try_from(number).ok()?.checked_sub(1)?)
}

/// `list` as it is once the user keeps `entry`: in place of the decision that
/// says `replaces`, or of one that says the same, or else at the end. The
/// list may have changed since it was offered, so one that is gone by now is
/// replaced by nothing.
pub fn with(list: &[Decision], entry: Decision, replaces: Option<&str>) -> Vec<Decision> {
    let named = |it: &Decision| replaces.is_some_and(|old| it.decision == old);
    let twin = |it: &Decision| same(&it.decision, &entry.decision);
    let mut list = list.to_vec();
    if list.iter().any(named) {
        list.retain(|it| named(it) || !twin(it));
    }
    let at = list.iter().position(|it| named(it) || twin(it));
    match at {
        Some(at) => list[at] = entry,
        None => list.push(entry),
    }
    list
}

/// A decision of these words, not dated yet.
pub fn decision(decision: &str, why: Option<&str>) -> Decision {
    Decision {
        decision: decisions::tidy(decision),
        why: why.map(decisions::tidy).filter(|why| !why.is_empty()),
        made: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn model(list: Value) -> ProjectState {
        let list: Vec<Decision> = serde_json::from_value(list).unwrap();
        let mut model = ProjectState::new();
        model
            .apply(&ChangeSet::default().set_decisions(list))
            .unwrap();
        model
    }

    fn two() -> ProjectState {
        model(json!([
            {"decision": "Always M3", "why": "One key", "made": "2026-12-01T10:00:00Z"},
            {"decision": "PLA only", "made": "2026-12-02T10:00:00Z"}
        ]))
    }

    fn after(outcome: Outcome) -> Vec<Decision> {
        let change: ChangeSet = serde_json::from_value(outcome.change.unwrap()).unwrap();
        change.decisions.unwrap()
    }

    #[test]
    fn what_the_user_leaves_as_it_was_keeps_its_date() {
        let input = serde_json::from_value(json!({"decisions": [
            {"decision": "Always M3", "why": "One key"},
            {"decision": "PLA only", "why": "It prints  best"},
            {"decision": "Walls\n of 2 mm"}
        ]}))
        .unwrap();
        let list = after(set(&input, &two()).unwrap());
        assert_eq!(list[0].made, "2026-12-01T10:00:00Z");
        // Its reason is new, so it is a new word of the user.
        assert_eq!(list[1].made, "");
        assert_eq!(list[1].why.as_deref(), Some("It prints best"));
        assert_eq!(list[2].decision, "Walls of 2 mm");
    }

    #[test]
    fn a_list_that_cannot_be_kept_is_refused() {
        let twice = json!({"decisions": [{"decision": "M3"}, {"decision": "m3"}]});
        let err = set(&serde_json::from_value(twice).unwrap(), &two()).unwrap_err();
        assert!(err.message.contains("say the same"), "{}", err.message);
    }

    #[test]
    fn an_offer_changes_nothing_and_fits_what_there_is() {
        let offer = |value: Value| propose(&serde_json::from_value(value).unwrap(), &two());
        let good = offer(json!({"decision": "Walls of 2 mm"})).unwrap();
        assert_eq!(good.change, None);
        let measure = json!({"offered": true, "decision_count": 2});
        assert_eq!(Value::Object(good.measure), measure);
        assert!(offer(json!({"decision": "Always M4", "replaces": 1})).is_ok());
        // A new reason for the one it replaces is worth an offer.
        let anew = json!({"decision": "Always M3", "why": "I have a box", "replaces": 1});
        assert!(offer(anew).is_ok());
        let said = |value: Value| offer(value).unwrap_err().to_string();
        assert!(said(json!({"decision": "always m3."})).contains("already"));
        assert!(
            said(json!({"decision": "Always M3", "why": "One key", "replaces": 1}))
                .contains("already")
        );
        assert!(said(json!({"decision": "PLA only", "replaces": 1})).contains("already"));
        assert!(said(json!({"decision": "Always M4", "replaces": 3})).contains("no decision 3"));
        assert!(said(json!({"decision": "Always M4", "replaces": 0})).contains("no decision 0"));
    }

    #[test]
    fn a_full_list_takes_no_more_offers() {
        let full: Vec<Value> = (0..20)
            .map(|n| json!({"decision": format!("Rule {n}")}))
            .collect();
        let model = model(json!(full));
        let offer = |value: Value| propose(&serde_json::from_value(value).unwrap(), &model);
        let err = offer(json!({"decision": "One more"})).unwrap_err();
        assert!(err.message.contains("at most 20"), "{}", err.message);
        assert!(offer(json!({"decision": "One more", "replaces": 4})).is_ok());
    }

    #[test]
    fn a_kept_offer_takes_the_place_of_the_one_it_names_while_that_is_there() {
        let model = two();
        let texts = |list: Vec<Decision>| -> Vec<String> {
            list.into_iter().map(|entry| entry.decision).collect()
        };
        let m4 = || decision(" Always  M4 ", Some(" "));
        assert_eq!(m4().why, None);
        assert_eq!(
            texts(with(model.decisions(), m4(), Some("Always M3"))),
            ["Always M4", "PLA only"]
        );
        assert_eq!(
            texts(with(model.decisions(), m4(), Some("Always M2"))),
            ["Always M3", "PLA only", "Always M4"]
        );
        // The user wrote the same by hand meanwhile.
        let pla = || decision("PLA only.", Some("Strong enough"));
        for replaces in [None, Some("Always M3")] {
            let list = with(model.decisions(), pla(), replaces);
            let left = usize::from(replaces.is_none());
            assert_eq!(list.len(), 1 + left);
            assert_eq!(list[left], pla());
        }
    }
}
