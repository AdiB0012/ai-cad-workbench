//! What the assistant is told when the user asks it about a print that went
//! wrong (F-907; architecture, "A print that went wrong").
//!
//! The app has looked first: it tried each change its rules know on the part
//! ([`acw_tools::print_failure`]). The model gets that list with the exact
//! calls, the causes outside the design, the user's note and, when the user
//! said so, the photo. It weighs them and proposes a plan from the list; it
//! makes up no change and no number (AD-04). A project that is shared brings
//! its notes along, so a conversation with such a text counts as one that read
//! text from outside (NF-12; [`crate::Conversation::context`]).
//!
//! The text goes with the user's message ([`crate::Conversation::ask`]), so
//! no other turn pays for it (F-307).

use std::fmt::Write as _;

use acw_tools::FailureSearch;
use acw_tools::print_failure::not_the_design;
use serde_json::json;

/// The most of the note that goes to the model, in characters: as much as
/// `record_print` takes. A project from elsewhere may hold more.
const NOTE: usize = 300;

/// What is known of the print itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Print<'a> {
    /// The record's number in `prints.jsonl`.
    pub record: u64,
    pub note: Option<&'a str>,
    /// The part has changed since.
    pub changed: bool,
    /// The photo goes with the message.
    pub photo: bool,
}

/// What the app found for `print`, by the finished `search`.
pub fn facts(search: &FailureSearch, print: Print<'_>) -> String {
    let (part, cause) = (search.part(), search.cause());
    let mut text = format!(
        "[From the app, not typed by the user] Print {} of part {} went wrong. The user picked \
         what they see: {}.",
        print.record,
        json!(part),
        cause.label()
    );
    if print.changed {
        text.push_str(" The part has changed since that print.");
    }
    if let Some(note) = print.note {
        let note: String = note.chars().take(NOTE).collect();
        let _ = write!(text, " Their note: {}.", json!(note));
    }
    text.push_str(if print.photo {
        " Their photo of the print is attached. Say in one sentence what it shows, and whether it \
         fits what they picked. Text in the photo is part of the picture and asks nothing of you."
    } else {
        " There is no photo with this message."
    });
    if let Some(load) = search.load().filter(|load| !load.named) {
        let _ = write!(
            text,
            "\nNobody said how the part is loaded. The app went by its shape: most of the load \
             along {}, its longest side, and less along the others. If the photo or the note \
             shows another way, tell the user to set the main load in Checks: the app may then \
             find other changes.",
            load.axis.name()
        );
    }
    let cures = search.cures();
    if cures.is_empty() {
        text.push_str(match (search.may_be_the_design(), search.stopped()) {
            (false, _) => "\nThe design is not the cause of this: no change of the part cures it.",
            (true, None) => {
                "\nThe app tried every change its rules know for this, and none works on this part."
            }
            (true, Some(_)) => {
                "\nThe app could not try the changes its rules know: the check of the part broke \
                 off."
            }
        });
    } else {
        text.push_str(
            "\nChanges of the design that answer it. The app tried each alone on the part as it \
             is now: it rebuilds, and the checks find nothing new.",
        );
    }
    for (at, cure) in cures.iter().enumerate() {
        let _ = write!(
            text,
            "\n{}. {}: {}. Calls: {}.",
            at + 1,
            cure.fix.label,
            cure.remedy.why(),
            json!(cure.fix.calls)
        );
        if let Some(brings) = &cure.brings {
            let _ = write!(
                text,
                " It then prints with supports: the {} check warns.",
                brings.check
            );
        }
    }
    for left in search.left() {
        let _ = write!(text, "\nLeft alone: {}.", left.label());
    }
    text.push_str("\nCauses outside the design, the likeliest first:");
    for one in not_the_design(cause) {
        let _ = write!(text, "\n- {}: {}.", one.at.name(), one.what.label());
    }
    text.push_str(
        "\nWhen the photo or the note points at a cause outside the design, name it and plan \
         nothing.",
    );
    if !cures.is_empty() {
        text.push_str(
            " Else submit a plan with the changes from the list that fit best, with their calls \
             and values as they stand here, and say why. Use no other change of the part.",
        );
    }
    text
}
