//! The project plans the model proposes, each on a card of its own (F-901,
//! UC-10).
//!
//! A proposal says what it adds to the project plan or changes in it, and
//! stays in the conversation as the model made it. The card shows the plan
//! as it would be, worked out by the app from the plan there is
//! (`acw_tools::project_plan::merged`). Nothing of it is in the project
//! until the user accepts it, and then it is the user's edit: one undo step.

pub use acw_tools::tools::propose_project_plan::ProposeProjectPlanInput as ProposalInput;

use crate::{AgentError, Conversation, Waiting};

/// Where a proposed project plan stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalState {
    /// It waits for the user to accept it, edited or not, or to decline it.
    Proposed,
    /// The user sent a message instead: nothing of it was kept.
    SetAside,
    /// The user accepted it: the project has it.
    Accepted,
    /// The user declined it: nothing of it was kept.
    Declined,
}

/// A project plan the model proposed with `propose_project_plan`.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    /// The reply whose call proposed it.
    pub reply: u64,
    /// What it adds or changes, as the model gave it.
    pub input: ProposalInput,
    pub state: ProposalState,
    /// The user changed it before they accepted it.
    pub edited: bool,
}

impl Proposal {
    /// What came of it, as the model reads it. The plan itself is in the
    /// core's summary from the next turn on.
    pub(crate) fn outcome(&self) -> Option<&'static str> {
        match self.state {
            ProposalState::Proposed => None,
            ProposalState::SetAside => {
                Some("The user has not accepted this project plan: nothing of it was kept.")
            }
            ProposalState::Accepted if self.edited => Some(
                "The user edited this project plan and accepted it. Their version counts: the \
                 core's summary has it.",
            ),
            ProposalState::Accepted => Some("The user accepted this project plan."),
            ProposalState::Declined => {
                Some("The user declined this project plan: nothing of it was kept.")
            }
        }
    }
}

impl Conversation {
    /// The project plans the model proposed, in their order.
    pub fn proposals(&self) -> &[Proposal] {
        &self.proposals
    }

    /// The proposal that waits for the user, if one does.
    pub fn proposal_waiting(&self) -> Option<&Proposal> {
        if self.waiting() != Some(Waiting::ProjectPlan) {
            return None;
        }
        self.proposals
            .last()
            .filter(|p| p.state == ProposalState::Proposed)
    }

    /// The user accepted the proposal of the reply `reply`; the app has put
    /// the plan in the project. `edited`: they changed it first.
    pub fn accept_proposal(&mut self, reply: u64, edited: bool) -> Result<(), AgentError> {
        self.end_proposal(reply, ProposalState::Accepted, edited)
    }

    /// The user declined the proposal of the reply `reply`.
    pub fn decline_proposal(&mut self, reply: u64) -> Result<(), AgentError> {
        self.end_proposal(reply, ProposalState::Declined, false)
    }

    fn end_proposal(
        &mut self,
        reply: u64,
        state: ProposalState,
        edited: bool,
    ) -> Result<(), AgentError> {
        if self.proposal_waiting().is_none_or(|p| p.reply != reply) {
            return Err(AgentError::NoPlan);
        }
        if let Some(proposal) = self.proposals.last_mut() {
            proposal.state = state;
            proposal.edited = edited;
        }
        self.waiting = None;
        self.proposal_changed(reply);
        Ok(())
    }

    /// The reply `reply` proposed `input`: its card waits for the user.
    pub(crate) fn propose(&mut self, reply: u64, input: ProposalInput) {
        self.proposal_changed(reply);
        self.proposals.push(Proposal {
            reply,
            input,
            state: ProposalState::Proposed,
            edited: false,
        });
    }

    /// The user sent a message: a proposal that waited waits no more.
    pub(crate) fn set_proposals_aside(&mut self) {
        for proposal in &mut self.proposals {
            if proposal.state == ProposalState::Proposed {
                proposal.state = ProposalState::SetAside;
                self.unsaved.proposals.insert(proposal.reply);
            }
        }
    }

    /// The message that set the last proposal, of the reply `reply`, aside
    /// never reached the model: the proposal waits again (F-307). Whether
    /// there is one.
    pub(crate) fn propose_again(&mut self, reply: u64) -> bool {
        let Some(proposal) = self.proposals.last_mut().filter(|p| p.reply == reply) else {
            return false;
        };
        proposal.state = ProposalState::Proposed;
        self.proposal_changed(reply);
        true
    }

    fn proposal_changed(&mut self, reply: u64) {
        self.unsaved.any = true;
        self.unsaved.proposals.insert(reply);
    }
}
