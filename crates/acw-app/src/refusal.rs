//! A refused edit as the window gets it (F-107, F-214).
//!
//! A tool's error is written for the assistant: it names the place by its
//! ids, and its codes and fields are part of the tools' contract (Appendix
//! A, 2.2). The window needs more to say the same in plain words: the
//! message without the ids, and what is wrong with a value as data, which it
//! words in the user's language (NF-19). Both stay out of what the assistant
//! reads.

use std::ops::Deref;

use acw_core::Why;
use acw_tools::ToolError;
use serde::Serialize;

/// Why a tool refused a hand edit, with what the window words it by.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Refusal {
    #[serde(flatten)]
    error: ToolError,
    /// The message without the ids of the place before it. `None` when the
    /// message names none.
    #[serde(skip_serializing_if = "Option::is_none")]
    bare: Option<String>,
    /// What is wrong with a value. `None` where only the message says it.
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<Why>,
}

impl From<ToolError> for Refusal {
    fn from(error: ToolError) -> Self {
        Self {
            bare: error.bare.clone(),
            why: error.why.clone(),
            error,
        }
    }
}

impl Deref for Refusal {
    type Target = ToolError;

    fn deref(&self) -> &ToolError {
        &self.error
    }
}

#[cfg(test)]
mod tests {
    use acw_core::Error;
    use acw_tools::core_executor::from_core;
    use serde_json::json;

    use super::*;

    /// The window gets the reason and the bare message, the assistant
    /// neither.
    #[test]
    fn the_window_gets_words_the_assistant_does_not() {
        let refused = ToolError::invalid_value("value", &Error::DivisionByZero);
        assert_eq!(
            serde_json::to_value(&refused).unwrap(),
            json!({ "code": "INVALID_INPUT", "field": "value", "fixes": [],
                "message": "the expression divides by zero" })
        );
        assert_eq!(
            serde_json::to_value(Refusal::from(refused)).unwrap(),
            json!({ "code": "INVALID_INPUT", "field": "value", "fixes": [],
                "message": "the expression divides by zero", "why": { "kind": "no_number" } })
        );

        let placed = from_core(Error::Feature {
            part: "plate".into(),
            feature: "pocket".into(),
            field: "distance".into(),
            message: "\"t\" is 0 mm; it must be above zero".into(),
            slip: false,
            why: Some(Box::new(Why::NotAboveZero { value: "0".into() })),
        });
        let window = serde_json::to_value(Refusal::from(placed)).unwrap();
        assert_eq!(window["bare"], "\"t\" is 0 mm; it must be above zero");
        assert_eq!(
            window["why"],
            json!({ "kind": "not_above_zero", "value": "0" })
        );
        assert_eq!(window["feature"], "pocket");
    }
}
