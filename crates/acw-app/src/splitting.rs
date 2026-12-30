//! The automatic split mode (F-804; docs/architecture.md, "Split parts"):
//! what the app does by itself when a part, or a piece of one, is too big
//! for its printer. It does nothing, asks, or splits the part.
//!
//! This module only says for which part, and whether to ask first. The
//! window then sends the same call as its button does, so a split the app
//! starts is an undo step like one of the user's, with a name in their
//! language. What the user took back or did not want is not brought up
//! again, until the part fits its printer once more.

use std::collections::{BTreeMap, BTreeSet};

use acw_checks::{Check, Status};
use serde::{Deserialize, Serialize};

use crate::checks::{ChecksState, PartChecksView};
use crate::workbench::PartView;

/// What the app does when a part is too big for its printer (F-804).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitMode {
    /// Nothing: the checks say so, and the user splits the part.
    Off,
    /// It asks whether to split it.
    #[default]
    Ask,
    /// It splits it, and splits it anew when a piece gets too big.
    Auto,
}

impl SplitMode {
    /// Whether it is what the app starts with.
    pub fn is_first(&self) -> bool {
        *self == Self::default()
    }
}

/// The splitting slice.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SplittingView {
    pub mode: SplitMode,
    /// The part to split now. `None` while none is too big, while something
    /// waits for the user, and for one they said no to.
    pub offer: Option<SplitOffer>,
}

/// A part that is too big, or has a piece that is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SplitOffer {
    pub part: String,
    /// Whether the window splits it without a question.
    pub by_itself: bool,
}

/// Whether what prints for a part is too big for its printer, once the
/// checks know, and what tells this state of the part from another.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fit {
    too_big: bool,
    state: String,
}

/// A part as the window is about to show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    part: String,
    /// Whether it prints in pieces.
    split: bool,
    /// Whether new cuts could lose what the user made: a cut or a joint they
    /// picked, or a feature of one piece alone.
    touched: bool,
    /// `None` while the checks do not know.
    fit: Option<Fit>,
}

/// The parts that stand for themselves, with what their `checks` say. `has_own`
/// says of a split part whether one of its pieces has features of its own.
pub fn looks(
    parts: &[PartView],
    checks: &[PartChecksView],
    has_own: impl Fn(&str) -> bool,
) -> Vec<Look> {
    let whole = parts.iter().filter(|part| part.piece.is_none());
    whole
        .map(|part| Look {
            part: part.id.clone(),
            split: !part.printed_as.is_empty(),
            touched: part.cuts_picked || has_own(&part.id),
            fit: fit(part, checks),
        })
        .collect()
}

/// A part as the last look found it.
#[derive(Debug, Clone, Default)]
struct Seen {
    split: bool,
    too_big: bool,
}

/// Follows the parts of the open project from one patch to the next.
#[derive(Debug, Default)]
pub struct Splitting {
    /// The project's folder and the revision it opened with.
    opened: Option<(String, u64)>,
    /// Whether the user changed anything since. A project that only opens
    /// is not changed by the app.
    at_work: bool,
    seen: BTreeMap<String, Seen>,
    /// The parts the user does not want split.
    declined: BTreeSet<String>,
    /// The states of a part in which it was split, or could not be.
    tried: BTreeSet<(String, String)>,
    offer: Option<(SplitOffer, String)>,
}

impl Splitting {
    /// Takes the parts as they are now. `project` is the open one's folder
    /// and its model's revision, with whether an undo or a redo led to it, and
    /// `free` says that nothing waits for the user.
    pub fn follow(
        &mut self,
        mode: SplitMode,
        project: Option<(&str, u64, bool)>,
        free: bool,
        looks: Vec<Look>,
    ) {
        self.offer = None;
        let Some((folder, revision, replayed)) = project else {
            *self = Self::default();
            return;
        };
        match &self.opened {
            Some((opened, at)) if opened == folder => self.at_work |= *at != revision,
            _ => {
                *self = Self {
                    opened: Some((folder.to_string(), revision)),
                    ..Self::default()
                }
            }
        }
        self.seen
            .retain(|id, _| looks.iter().any(|l| l.part == *id));
        for look in looks {
            let Look {
                part,
                split,
                touched,
                fit,
            } = look;
            let seen = self.seen.entry(part.clone()).or_default();
            if seen.split && !split {
                // Undone, or put together again.
                self.declined.insert(part.clone());
            }
            seen.split = split;
            let Some(fit) = fit else {
                continue;
            };
            let key = (part, fit.state);
            if !fit.too_big {
                self.declined.remove(&key.0);
            } else if !seen.too_big && self.tried.contains(&key) {
                // It was split like this before. Undo or redo brought it back,
                // or it is this big once more after another edit.
                if replayed {
                    self.declined.insert(key.0.clone());
                } else {
                    self.tried.remove(&key);
                }
            }
            seen.too_big = fit.too_big;
            let wanted = fit.too_big && !self.declined.contains(&key.0);
            if wanted && free && mode != SplitMode::Off && self.offer.is_none() {
                let new = !self.tried.contains(&key);
                let offer = SplitOffer {
                    part: key.0,
                    by_itself: mode == SplitMode::Auto && self.at_work && new && !touched,
                };
                self.offer = Some((offer, key.1));
            }
        }
    }

    pub fn offer(&self) -> Option<&SplitOffer> {
        self.offer.as_ref().map(|(offer, _)| offer)
    }

    /// Notes that `part` is split now, by a click or without one: this state
    /// of it is not split again without a question.
    pub fn starts(&mut self, part: &str) {
        if let Some((offer, state)) = &self.offer
            && offer.part == part
        {
            self.tried.insert((offer.part.clone(), state.clone()));
        }
    }

    /// The user does not want the part of the offer split.
    pub fn decline(&mut self) {
        if let Some((offer, _)) = self.offer.take() {
            self.declined.insert(offer.part);
        }
    }

    /// The user picked another mode: it is for the parts there are too, also
    /// for those they said no to.
    pub fn begin_again(&mut self) {
        self.declined.clear();
        self.tried.clear();
        self.at_work = true;
    }
}

/// Whether what prints for `part` fits its printer: the part, or each of its
/// pieces. `None` while the checks do not know. A part that fits once it lies
/// another way is turned, not cut (F-506).
fn fit(part: &PartView, checks: &[PartChecksView]) -> Option<Fit> {
    let printer = &part.made_for.as_ref()?.target.as_ref()?.printer.id;
    let mut fit = Fit {
        too_big: false,
        state: printer.clone(),
    };
    let own = std::slice::from_ref(&part.id);
    let printed = match part.printed_as.is_empty() {
        true => own,
        false => &part.printed_as,
    };
    for id in printed {
        let row = checks.iter().find(|row| row.part == *id)?;
        if row.state != ChecksState::Checked {
            return None;
        }
        let size = row.results.iter().find(|r| r.check == Check::BuildVolume)?;
        if size.status == Status::Fail {
            if row.orientation.scoring {
                return None;
            }
            fit.too_big |= !row.orientation.ways.iter().any(|way| way.fits);
        }
        fit.state.push_str(&format!(" {id} {:?}", size.size_mm));
    }
    Some(fit)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project with one part, and the app that follows it.
    struct Bench {
        splitting: Splitting,
        mode: SplitMode,
        revision: u64,
        /// Whether undo or redo led to the revision.
        replayed: bool,
        touched: bool,
    }

    impl Bench {
        fn new(mode: SplitMode) -> Self {
            Self {
                splitting: Splitting::default(),
                mode,
                revision: 7,
                replayed: false,
                touched: false,
            }
        }

        /// The offer, once the tray is this long, whole or in two pieces of
        /// which the second has what the first leaves.
        fn at(&mut self, long: u32, split: bool) -> Option<bool> {
            let printed = if split { long - 200 } else { long };
            self.look(split, Some((printed > 250, long)))
        }

        fn look(&mut self, split: bool, fit: Option<(bool, u32)>) -> Option<bool> {
            let look = Look {
                part: "tray".into(),
                split,
                touched: self.touched,
                fit: fit.map(|(too_big, long)| Fit {
                    too_big,
                    state: format!("{split} {long}"),
                }),
            };
            let project = Some(("/tray", self.revision, self.replayed));
            self.splitting.follow(self.mode, project, true, vec![look]);
            self.offer()
        }

        /// An edit, and the offer after it.
        fn edit(&mut self, long: u32, split: bool) -> Option<bool> {
            self.replayed = false;
            self.step(long, split)
        }

        /// An undo or a redo, and the offer after it.
        fn replay(&mut self, long: u32, split: bool) -> Option<bool> {
            self.replayed = true;
            self.step(long, split)
        }

        fn step(&mut self, long: u32, split: bool) -> Option<bool> {
            self.revision += 1;
            // The checks run a moment later.
            assert_eq!(self.look(split, None), None);
            self.at(long, split)
        }

        fn split(&mut self, long: u32) -> Option<bool> {
            self.splitting.starts("tray");
            self.edit(long, true)
        }

        fn offer(&self) -> Option<bool> {
            self.splitting.offer().map(|offer| offer.by_itself)
        }
    }

    const ASKS: Option<bool> = Some(false);
    const BY_ITSELF: Option<bool> = Some(true);

    /// F-804: the three modes, for a part that gets too big.
    #[test]
    fn each_mode_does_what_it_says_when_a_part_gets_too_big() {
        for (mode, offer) in [
            (SplitMode::Off, None),
            (SplitMode::Ask, ASKS),
            (SplitMode::Auto, BY_ITSELF),
        ] {
            let mut app = Bench::new(mode);
            assert_eq!(app.at(200, false), None);
            assert_eq!(app.edit(486, false), offer, "{mode:?}");
            // It stands until somebody splits the part, also when the checks
            // of another part come in.
            assert_eq!(app.at(486, false), offer);
            assert_eq!(app.split(440), None);
        }
    }

    /// F-804: a piece that gets too big is a reason to split anew.
    #[test]
    fn a_part_is_split_anew_when_a_piece_gets_too_big() {
        let mut app = Bench::new(SplitMode::Auto);
        app.at(200, false);
        app.edit(440, false);
        assert_eq!(app.split(440), None);
        assert_eq!(app.edit(445, true), None);
        assert_eq!(app.edit(600, true), BY_ITSELF);
        // New cuts could lose what the user made, so the app asks.
        app.touched = true;
        assert_eq!(app.edit(610, true), ASKS);
    }

    /// F-804: undo of a split stays, and so does the edit before it, once
    /// redo brings it back.
    #[test]
    fn what_the_user_takes_back_is_not_split_again() {
        let mut app = Bench::new(SplitMode::Auto);
        app.at(200, false);
        assert_eq!(app.edit(440, false), BY_ITSELF);
        app.split(440);
        // Undo of the split, then a small edit.
        assert_eq!(app.replay(440, false), None);
        assert_eq!(app.edit(441, false), None);
        // Undo of both edits, and redo of the first.
        assert_eq!(app.replay(440, false), None);
        assert_eq!(app.replay(200, false), None);
        assert_eq!(app.replay(440, false), None);
        // It has fitted since, so an edit that makes it too big is a new
        // case, also one to the size it had.
        assert_eq!(app.edit(200, false), None);
        assert_eq!(app.edit(440, false), BY_ITSELF);
        app.split(440);
        assert_eq!(app.replay(440, false), None);
        assert_eq!(app.edit(200, false), None);
        assert_eq!(app.edit(460, false), BY_ITSELF);
    }

    /// F-804: the same for a split that was made anew.
    #[test]
    fn a_new_split_that_is_undone_is_not_made_again() {
        let mut app = Bench::new(SplitMode::Auto);
        app.at(440, true);
        assert_eq!(app.edit(600, true), BY_ITSELF);
        app.splitting.starts("tray");
        // Three pieces, each of which fits.
        app.revision += 1;
        assert_eq!(app.look(true, Some((false, 600))), None);
        assert_eq!(app.replay(600, true), None);
    }

    /// F-804: a no holds until the part has fitted once.
    #[test]
    fn a_part_the_user_does_not_want_split_is_left_alone() {
        let mut app = Bench::new(SplitMode::Ask);
        assert_eq!(app.at(486, false), ASKS);
        app.splitting.decline();
        assert_eq!(app.at(486, false), None);
        assert_eq!(app.edit(500, false), None);
        assert_eq!(app.edit(200, false), None);
        assert_eq!(app.edit(500, false), ASKS);
        // And until the user picks a mode.
        app.splitting.decline();
        app.mode = SplitMode::Auto;
        app.splitting.begin_again();
        assert_eq!(app.at(500, false), BY_ITSELF);
    }

    /// F-804: a project that only opens is not changed.
    #[test]
    fn what_is_too_big_when_a_project_opens_is_asked_for() {
        let mut app = Bench::new(SplitMode::Auto);
        assert_eq!(app.at(486, false), ASKS);
        assert_eq!(app.at(486, false), ASKS);
        assert_eq!(app.edit(486, false), BY_ITSELF);
        let project = Some(("/another", app.revision, false));
        app.splitting
            .follow(app.mode, project, true, vec![look_too_big()]);
        assert_eq!(app.offer(), ASKS);
    }

    /// F-804: a split that did not work is not tried twice, and what waits
    /// for the user comes first.
    #[test]
    fn a_split_that_was_refused_becomes_a_question() {
        let mut app = Bench::new(SplitMode::Auto);
        app.at(200, false);
        assert_eq!(app.edit(486, false), BY_ITSELF);
        app.splitting.starts("tray");
        assert_eq!(app.at(486, false), ASKS);
        let project = Some(("/tray", app.revision, false));
        app.splitting
            .follow(app.mode, project, false, vec![look_too_big()]);
        assert_eq!(app.offer(), None);
        app.splitting.follow(app.mode, None, true, Vec::new());
        assert_eq!(app.offer(), None);
    }

    fn look_too_big() -> Look {
        Look {
            part: "tray".into(),
            split: false,
            touched: false,
            fit: Some(Fit {
                too_big: true,
                state: "false 486".into(),
            }),
        }
    }
}
