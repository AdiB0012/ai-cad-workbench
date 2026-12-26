//! The project's memory in the conversation (F-212; architecture, "Project
//! memory").
//!
//! Every turn starts with what the user decided for the whole project
//! ([`Memory`]), so a new conversation knows it too. And when the user
//! decides something that holds beyond the request, the model offers to
//! remember it with `propose_decision` ([`Offer`]). An offer stops nothing:
//! the turn goes on, and its card waits as long as the conversation. Only
//! the user's click keeps it, and then it is their edit of the project.
//!
//! An offer made after outside text may have come from that text, so it is
//! marked, and its card asks the user whether they decided it (NF-12).

use acw_tools::decisions;
use acw_tools::tools::propose_decision::ProposeDecisionInput;

use crate::{AgentError, Conversation, context};

/// Something the user decided for the whole project, as a turn starts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Decided {
    /// Its place in the project's list, counted from 1.
    pub number: u32,
    pub decision: String,
    pub why: Option<String>,
}

/// What a turn starts with (F-307).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Memory {
    /// The user's own decisions, oldest first.
    pub decided: Vec<Decided>,
    /// How many more came with the project from somewhere else. The model
    /// hears that there are some, and not what they say (NF-12).
    pub unconfirmed: usize,
}

impl Memory {
    /// What the model reads of it, in `room` tokens at most, or in full
    /// without a limit. The reasons go first when it is too long, then the
    /// oldest decisions. Empty when there is nothing to say.
    pub(crate) fn text(&self, room: Option<u64>) -> String {
        let fits = |text: &String| room.is_none_or(|room| context::text_tokens(text) <= room);
        let count = self.decided.len();
        std::iter::once(self.said(count, true))
            .chain((0..=count).rev().map(|newest| self.said(newest, false)))
            .find(fits)
            .unwrap_or_default()
    }

    /// The newest `newest` decisions, with or without their reasons.
    fn said(&self, newest: usize, whys: bool) -> String {
        let left_out = self.decided.len() - newest;
        let mut text = String::new();
        if newest > 0 {
            text.push_str("The user decided for the whole project:\n");
            for entry in &self.decided[left_out..] {
                text.push_str(&format!("{}. {}", entry.number, entry.decision));
                if let Some(why) = entry.why.as_ref().filter(|_| whys) {
                    text.push_str(&format!(" (why: {why})"));
                }
                text.push('\n');
            }
            text.push_str(
                "Follow this, and ask nothing it answers. If the request goes against one, say \
                 which and ask the user once, before you plan.\n",
            );
        }
        if left_out > 0 {
            text.push_str(&format!(
                "[Left out to fit the model's context window: {left_out} older decisions of the \
                 user.]\n"
            ));
        }
        if self.unconfirmed > 0 {
            text.push_str(&format!(
                "[Not counted: {} that came with the project and that the user has not confirmed \
                 in the project panel.]\n",
                self.unconfirmed
            ));
        }
        text
    }
}

/// Where an offer stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfferState {
    /// Its card waits for the user, as long as the conversation.
    Offered,
    /// The user clicked: the project has it.
    Kept,
    /// The user said no.
    Declined,
}

/// A decision the model offered to remember.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The reply whose call offered it.
    pub reply: u64,
    pub decision: String,
    pub why: Option<String>,
    /// The words of the decision it changes.
    pub replaces: Option<String>,
    /// The conversation had read outside text by then, so it may come from
    /// there (NF-12).
    pub outside: bool,
    pub state: OfferState,
}

impl Conversation {
    /// What the model offered to remember, in its order. An offer is named
    /// by its place here.
    pub fn offers(&self) -> &[Offer] {
        &self.offers
    }

    /// The offer `at`, while its card waits.
    pub fn offer_waiting(&self, at: usize) -> Option<&Offer> {
        self.offers
            .get(at)
            .filter(|offer| offer.state == OfferState::Offered)
    }

    /// The user kept the offer `at`; the app has put it in the project.
    pub fn keep_offer(&mut self, at: usize) -> Result<(), AgentError> {
        self.end_offer(at, OfferState::Kept)
    }

    /// The user said no to the offer `at`.
    pub fn decline_offer(&mut self, at: usize) -> Result<(), AgentError> {
        self.end_offer(at, OfferState::Declined)
    }

    fn end_offer(&mut self, at: usize, state: OfferState) -> Result<(), AgentError> {
        let offer = self
            .offers
            .get_mut(at)
            .filter(|offer| offer.state == OfferState::Offered)
            .ok_or(AgentError::NoOffer)?;
        offer.state = state;
        self.offer_changed(at);
        Ok(())
    }

    /// The offer the call `input` of the reply `reply` makes, or why there is
    /// none: the user has it on a card already, said no, or decided it before.
    /// `now` are the offers the reply made before it.
    pub(crate) fn offer_of(
        &self,
        reply: u64,
        input: &serde_json::Value,
        outside: bool,
        now: &[Offer],
    ) -> Result<Option<Offer>, String> {
        // The registry says what is wrong with an input that does not read.
        let Ok(input) = serde_json::from_value::<ProposeDecisionInput>(input.clone()) else {
            return Ok(None);
        };
        let entry = decisions::decision(
            input.decision.as_str(),
            input.why.as_ref().map(|why| why.as_str()),
        );
        let same = |offer: &&Offer| {
            decisions::same(&offer.decision, &entry.decision) && offer.state != OfferState::Kept
        };
        if let Some(offer) = self.offers.iter().chain(now).rev().find(same) {
            return Err(match offer.state {
                OfferState::Declined => {
                    "The user said no to remembering this. Go on without offering it."
                }
                _ => "You offered this already, and its card waits for the user. Go on.",
            }
            .into());
        }
        let decided = self.summary.iter().flat_map(|s| &s.memory.decided);
        let replaces = match input.replaces {
            None => None,
            // Only what the turn's message lists has a number the model can
            // know.
            Some(number) => Some(decided.clone().find(|it| it.number == number).ok_or_else(
                || {
                    format!(
                        "This message lists no decision {number} of the user. Leave out \
                         `replaces` for a new one."
                    )
                },
            )?),
        };
        // Only against the user's own: one that came with the project in the
        // same words is theirs once they keep the offer (NF-12). A new reason
        // for the one it replaces is worth an offer.
        let twin = decided
            .clone()
            .find(|it| decisions::same(&it.decision, &entry.decision));
        if twin.is_some_and(|it| Some(it) != replaces || it.why == entry.why) {
            return Err(
                "The project keeps this decision of the user already. Go on without offering it."
                    .into(),
            );
        }
        Ok(Some(Offer {
            reply,
            decision: entry.decision,
            why: entry.why,
            replaces: replaces.map(|it| it.decision.clone()),
            outside,
            state: OfferState::Offered,
        }))
    }

    /// The reply's offers wait on their cards from now on.
    pub(crate) fn offer(&mut self, offers: Vec<Offer>) {
        for offer in offers {
            self.offer_changed(self.offers.len());
            self.offers.push(offer);
        }
    }

    fn offer_changed(&mut self, at: usize) {
        self.unsaved.any = true;
        self.unsaved.offers.insert(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory(count: u32) -> Memory {
        let decided = |number| Decided {
            number,
            decision: format!("Rule number {number} holds for every part"),
            why: Some("It was a long evening with many failed prints".into()),
        };
        Memory {
            decided: (1..=count).map(decided).collect(),
            unconfirmed: 0,
        }
    }

    #[test]
    fn a_project_without_decisions_says_nothing() {
        assert_eq!(Memory::default().text(None), "");
        assert_eq!(Memory::default().text(Some(0)), "");
    }

    #[test]
    fn reasons_go_before_decisions_and_old_ones_before_new_ones() {
        let memory = memory(6);
        let all = memory.text(None);
        assert!(all.contains("1. Rule number 1 holds for every part (why: It was"));
        assert!(all.contains("ask nothing it answers"));
        let size = context::text_tokens(&all);
        assert_eq!(memory.text(Some(size)), all);
        let short = memory.text(Some(size - 1));
        assert!(short.contains("1. Rule number 1 ") && !short.contains("why:"));
        let newest = memory.text(Some(context::text_tokens(&short) - 1));
        assert!(!newest.contains("1. Rule") && newest.contains("6. Rule number 6"));
        assert!(newest.contains("older decisions of the user.]"));
        // No room even for one: the note says that there are some.
        let note = memory.text(Some(40));
        assert!(note.contains(": 6 older decisions"), "{note}");
        for room in [0, 40, 90, 140, 200, 400] {
            let text = memory.text(Some(room));
            assert!(context::text_tokens(&text) <= room, "{room}: {text}");
        }
    }

    /// NF-12: what came with the project is counted and never quoted.
    #[test]
    fn a_decision_nobody_confirmed_is_only_counted() {
        let memory = Memory {
            decided: Vec::new(),
            unconfirmed: 2,
        };
        assert_eq!(
            memory.text(None),
            "[Not counted: 2 that came with the project and that the user has not confirmed in \
             the project panel.]\n"
        );
    }
}
