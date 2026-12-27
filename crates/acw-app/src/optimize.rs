//! "Optimize for printing" in the window (F-505, F-506; architecture,
//! "Optimize for printing"): the ways to lie the core tried, each with the
//! changes it needs, and what the user picked of them.
//!
//! The core finds all of it ([`acw_tools::optimize`]). The workbench runs the
//! search in the background, one step per command, then stages the best way
//! with its changes as a preview. The user picks another way or leaves a
//! change out, and the preview follows. The model stays as it is until the
//! user accepts, which is one undo step.

use std::collections::{BTreeMap, BTreeSet};

use acw_checks::CheckResult;
use acw_checks::orientation::Way;
use acw_tools::optimize::{Change, Choice, Left, Optimization};
use acw_tools::{CommandPath, FixCall, fixable};
use serde::Serialize;

/// The optimization the window shows.
pub(crate) struct Optimizing {
    search: Optimization,
    /// The model's revision it is about.
    revision: u64,
    /// When the user asked for it, until the search has ended.
    since: Option<String>,
    picked: Picked,
    /// Whether the staged workspace holds what is picked.
    previewing: bool,
    /// Why the preview of the best way did not come, in the core's words.
    unopened: Option<String>,
}

/// What the user picked: a way to lie, and of each way the changes that go
/// with it, by place.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Picked {
    way: usize,
    kept: BTreeMap<usize, BTreeSet<usize>>,
}

/// A click in the list of an optimization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pick {
    /// Another way to lie, by its place.
    Way(usize),
    /// A change of the picked way, by its place, to make or to leave out.
    Change(usize, bool),
}

/// The `optimize` slice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OptimizeView {
    pub part: String,
    pub searching: bool,
    /// How many ways to lie were tried with their changes, and how many are
    /// to be; the second is 0 until that is known.
    pub tried: usize,
    pub to_try: usize,
    /// How many ways to lie were compared by their score.
    pub compared: usize,
    /// How the part lies now; `None` for one that cannot lie as it was laid.
    pub now: Option<Way>,
    /// What the checks find of the part as it is, but what the user accepted.
    /// `None` until they said so.
    pub findings: Option<Vec<CheckResult>>,
    pub choices: Vec<ChoiceView>,
    /// The place in `choices` of the one the core would take, and of the one
    /// that is picked.
    pub best: usize,
    pub picked: usize,
    /// The changes of the picked one that go with it, by place.
    pub kept: Vec<usize>,
    /// Whether what is picked shows as a preview. Without a change there is
    /// none.
    pub previewing: bool,
    /// Why the search ended early, or its result does not show, in the core's
    /// words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
}

/// One way to lie, with its changes, as data: the window words them in the
/// user's language (NF-19).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChoiceView {
    /// How the part scores laid so, as it is.
    pub way: Way,
    /// How it scores with every change.
    pub after: Way,
    /// Whether the part has to be turned for it.
    pub turned: bool,
    /// Whether anything here is needed. Else its changes are only good
    /// practice.
    pub needed: bool,
    pub changes: Vec<Change>,
    pub left: Vec<Left>,
    /// What the checks still find with every change.
    pub open: Vec<CheckResult>,
}

impl Optimizing {
    /// An optimization the user asked for `at` that moment.
    pub(crate) fn new(search: Optimization, revision: u64, at: &str) -> Self {
        Self {
            search,
            revision,
            since: Some(at.to_string()),
            picked: Picked::default(),
            previewing: false,
            unopened: None,
        }
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn is_searching(&self) -> bool {
        self.search.is_searching()
    }

    pub(crate) fn previewing(&self) -> bool {
        self.previewing
    }

    /// The next step of the search. Once it has ended, the best way is picked
    /// with every change it needs, and the answer is the time to stage it
    /// with.
    pub(crate) fn step(&mut self, path: &mut CommandPath) -> Option<String> {
        if path.optimize(&mut self.search) {
            return None;
        }
        let kept = self.search.choices().iter().enumerate();
        self.picked = Picked {
            way: self.search.best(),
            kept: kept
                .filter(|(_, choice)| choice.needed())
                .map(|(at, choice)| (at, (0..choice.changes.len()).collect()))
                .collect(),
        };
        self.since.take()
    }

    pub(crate) fn picked(&self) -> &Picked {
        &self.picked
    }

    fn choice(&self) -> Option<&Choice> {
        self.search.choices().get(self.picked.way)
    }

    fn kept(&self) -> BTreeSet<usize> {
        let kept = self.picked.kept.get(&self.picked.way);
        kept.cloned().unwrap_or_default()
    }

    /// What `pick` makes of the choice. `None` when it names nothing in the
    /// list, or the search still runs.
    pub(crate) fn with(&self, pick: Pick) -> Option<Picked> {
        if self.is_searching() {
            return None;
        }
        let mut picked = self.picked.clone();
        match pick {
            Pick::Way(way) => {
                self.search.choices().get(way)?;
                picked.way = way;
            }
            Pick::Change(at, keep) => {
                let changes = &self.choice()?.changes;
                changes.get(at)?;
                let kept = picked.kept.entry(picked.way).or_default();
                with_change(changes, kept, at, keep);
            }
        }
        Some(picked)
    }

    /// Takes `picked`, which the staged workspace holds unless it changes
    /// nothing.
    pub(crate) fn show(&mut self, picked: Picked) {
        self.picked = picked;
        self.previewing = !self.calls().is_empty();
        self.unopened = None;
    }

    /// Nothing is staged any more.
    pub(crate) fn hide(&mut self) {
        self.previewing = false;
    }

    /// The best way was to show by itself and did not, for `reason`.
    pub(crate) fn not_opened(&mut self, reason: String) {
        self.unopened = Some(reason);
    }

    /// The calls that make what is picked.
    pub(crate) fn calls(&self) -> Vec<FixCall> {
        self.calls_of(&self.picked)
    }

    /// The calls that make `picked`.
    pub(crate) fn calls_of(&self, picked: &Picked) -> Vec<FixCall> {
        let none = BTreeSet::new();
        let kept = picked.kept.get(&picked.way).unwrap_or(&none);
        let choice = self.search.choices().get(picked.way);
        choice.map(|choice| choice.calls(kept)).unwrap_or_default()
    }

    pub(crate) fn view(&self) -> OptimizeView {
        let looked = self.search.looked();
        let (tried, to_try) = self.search.progress();
        let open = |results: &Vec<CheckResult>| -> Vec<CheckResult> {
            let found = results.iter();
            found
                .filter(|r| fixable(r) && !looked.accepted.contains(&r.check))
                .cloned()
                .collect()
        };
        let stopped = self.search.stopped().map(ToString::to_string);
        OptimizeView {
            part: self.search.part().to_string(),
            searching: self.is_searching(),
            tried,
            to_try,
            compared: looked.ways,
            now: looked.way.clone(),
            findings: looked.results.as_ref().map(open),
            choices: self.search.choices().iter().map(ChoiceView::from).collect(),
            best: self.search.best(),
            picked: self.picked.way,
            kept: self.kept().into_iter().collect(),
            previewing: self.previewing,
            stopped: stopped.or_else(|| self.unopened.clone()),
        }
    }
}

impl From<&Choice> for ChoiceView {
    fn from(choice: &Choice) -> Self {
        Self {
            way: choice.way.clone(),
            after: choice.after.clone(),
            turned: choice.turn.is_some(),
            needed: choice.needed(),
            changes: choice.changes.clone(),
            left: choice.left.clone(),
            open: choice.open.clone(),
        }
    }
}

/// Makes the change at `at` part of `kept` with what it needs, or takes it
/// out with what needs it. A change only needs ones before it.
fn with_change(changes: &[Change], kept: &mut BTreeSet<usize>, at: usize, keep: bool) {
    if keep {
        kept.insert(at);
        for before in (0..=at).rev() {
            if kept.contains(&before) {
                kept.extend(changes[before].needs.iter().copied());
            }
        }
        return;
    }
    kept.remove(&at);
    for after in at + 1..changes.len() {
        if changes[after]
            .needs
            .iter()
            .any(|needed| !kept.contains(needed))
        {
            kept.remove(&after);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use acw_tools::FixAction;
    use acw_tools::optimize::Change;

    use super::with_change;

    fn change(needs: &[usize]) -> Change {
        Change {
            label: String::new(),
            action: FixAction::Foot { edges: 4, mm: 0.4 },
            check: None,
            needs: needs.to_vec(),
            calls: Vec::new(),
        }
    }

    /// The third change stands on the second, which stands on the first; the
    /// fourth stands alone.
    #[test]
    fn a_tick_takes_what_it_needs_and_leaves_with_it() {
        let changes = [change(&[]), change(&[0]), change(&[1]), change(&[])];
        let mut kept: BTreeSet<usize> = (0..4).collect();
        with_change(&changes, &mut kept, 0, false);
        assert_eq!(kept, BTreeSet::from([3]));
        with_change(&changes, &mut kept, 2, true);
        assert_eq!(kept, BTreeSet::from([0, 1, 2, 3]));
        with_change(&changes, &mut kept, 3, false);
        assert_eq!(kept, BTreeSet::from([0, 1, 2]));
        with_change(&changes, &mut kept, 1, false);
        assert_eq!(kept, BTreeSet::from([0]));
    }
}
