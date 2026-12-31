//! What the assistant is told when the user asks it to repair what a swapped
//! component left (F-405; architecture, "Components to build around").
//!
//! The app has done its part first ([`acw_tools::swap`]): what was made for
//! the old component follows, and what no longer fits is measured. The model
//! gets both lists, so it changes only what is left. The names in it come from
//! the library, which the user or a datasheet filled, so a conversation with
//! such a text counts as one that read text from outside (NF-12;
//! [`crate::Conversation::context`]).
//!
//! The text goes with the user's message ([`crate::Conversation::ask`]), so
//! no other turn pays for it (F-307).

use std::fmt::Write as _;

use acw_tools::Warning;
use acw_tools::swap::SwapAt;
use serde_json::json;

/// The most lines of each list that go to the model.
const LINES: usize = 40;

/// The swap at `at`: what `followed` it by itself, and the `warnings` with
/// what did not.
pub fn facts(at: &SwapAt, followed: &[String], warnings: &[Warning]) -> String {
    let now = json!(at.is);
    let did = if at.was == at.is {
        format!(
            "given the component {now} the sizes that the library has for it now, in every part \
             that holds it, such as"
        )
    } else {
        format!("swapped the component {} for {now}:", json!(at.was))
    };
    let mut text = format!(
        "[From the app, not typed by the user] The user has just {did} feature {} of part {}.",
        json!(at.feature),
        json!(at.part)
    );
    if followed.is_empty() {
        text.push_str(" Nothing else had to follow it.");
    } else {
        text.push_str("\nThe app has made this follow it already:");
        for line in followed.iter().take(LINES) {
            let _ = write!(text, "\n- {line}");
        }
    }
    text.push_str("\nWhat no longer fits, as the app measured it on the rebuilt parts:");
    for warning in warnings
        .iter()
        .filter(|one| one.code.starts_with("SWAP_"))
        .take(LINES)
    {
        let said = warning.message.as_deref().unwrap_or(&warning.code);
        let _ = write!(text, "\n- {}: {said}", warning.code);
        let at = [&warning.part, &warning.feature].map(|name| name.as_deref());
        if let [Some(part), Some(feature)] = at {
            let _ = write!(text, " ({part}/{feature})");
        }
    }
    text.push_str(
        "\nRepair that with the smallest change: submit a plan for it. Keep the new component, \
         where it stands and what has followed it. What no change of the model repairs, such as \
         a shaft too short for what sits on it or a size nobody has measured, say to the user in \
         plain words instead.",
    );
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_reads_what_followed_and_what_is_left() {
        let at = SwapAt {
            part: "mount".into(),
            feature: "motor".into(),
            was: "old".into(),
            is: "new".into(),
        };
        let followed = ["mount/screws: size M3 to M4".to_string()];
        let warnings = [
            Warning::new("SWAP_EDGE")
                .in_part("mount")
                .at_feature("screws")
                .saying("too close to an edge"),
            Warning::new("FIT_UNCALIBRATED").saying("not of the swap"),
        ];
        let text = facts(&at, &followed, &warnings);
        assert!(text.contains("\"old\" for \"new\": feature \"motor\" of part \"mount\""));
        assert!(text.contains("\n- mount/screws: size M3 to M4"));
        assert!(text.contains("\n- SWAP_EDGE: too close to an edge (mount/screws)"));
        assert!(!text.contains("not of the swap"));

        // The same one with new sizes is not swapped for itself (ACW-264).
        let measured = SwapAt {
            was: "new".into(),
            ..at
        };
        let text = facts(&measured, &followed, &warnings);
        assert!(text.contains(
            "just given the component \"new\" the sizes that the library has for it now, in every \
             part that holds it, such as feature \"motor\" of part \"mount\"."
        ));
        assert!(!text.contains("swapped"));
    }
}
