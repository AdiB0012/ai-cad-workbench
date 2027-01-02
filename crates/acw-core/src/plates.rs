//! What lies on which build plate, for a print of several parts at once
//! (F-511; architecture, "Several parts on one plate").
//!
//! [`Plates`] is what `plates.json` holds: each plate with its pieces, and
//! where each piece lies on it. A part that the project needs four times is
//! there as four pieces, told apart by their number. How large a piece is,
//! and how it lies on the plate, is not in here: that follows from the part
//! (F-506). A change replaces the plates whole, so undo brings back exactly
//! the ones before.
//!
//! **One target per plate.** A plate prints on one printer with one nozzle
//! and in one material, so its pieces are made for the same target. The file
//! names none: [`Plates::standing`] works out what each plate is made for
//! from the parts as they are, and leaves out a piece that is made for
//! something else since, or whose part is gone.
//!
//! **A plate has a version** ([`version`]), as a part has (AD-14): the hash
//! of everything a file for the slicer takes from it. So a change of one
//! part, or of where it lies, shows which plates need a new file.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::names::is_identifier;
use crate::params::Evaluation;
use crate::pieces;
use crate::prints::PrintRecord;
use crate::rebuild::{self, part_build};
use crate::state::ProjectState;

/// The schema version of `plates.json` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The most plates of a project.
pub const MAX_PLATES: usize = 99;

/// The most pieces on all plates together.
pub const MAX_PIECES: usize = 300;

/// How far from the plate's corner a piece may be put, in mm. Every printer
/// is smaller.
pub const MAX_MM: f64 = 10_000.0;

/// The furthest a piece is turned. One degree more is not turned at all.
pub const MAX_TURN_DEG: u16 = 359;

/// The project's build plates, by their number.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Plates(pub Vec<BuildPlate>);

/// One build plate and what lies on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildPlate {
    /// Its number, from 1. No two plates share one.
    pub number: u32,
    /// The user wants it left as it is: arranging the plates goes round it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// What lies on it, by part and number.
    pub pieces: Vec<Piece>,
}

/// Which piece of which part: `wheel`, number 2.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PieceId {
    pub part: String,
    /// From 1. A part needed four times has the pieces 1 to 4.
    pub copy: u32,
}

/// A piece of a part where it lies on a plate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    pub part: String,
    /// As in [`PieceId`].
    pub copy: u32,
    /// The middle of the part's box as it lies, from the plate's front-left
    /// corner.
    pub x_mm: f64,
    pub y_mm: f64,
    /// How far it is turned about Z, in whole degrees from 0 to 359,
    /// counter-clockwise from above, from the way the part lies (F-506).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn_deg: u16,
}

// serde hands a field over by reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(turn: &u16) -> bool {
    *turn == 0
}

impl Piece {
    pub fn id(&self) -> PieceId {
        PieceId {
            part: self.part.clone(),
            copy: self.copy,
        }
    }

    /// Whether it is the piece `id` names.
    pub fn is(&self, id: &PieceId) -> bool {
        self.part == id.part && self.copy == id.copy
    }

    fn problem(&self) -> Option<String> {
        if !is_identifier(&self.part) {
            return Some(format!("{:?} is not a part id", self.part));
        }
        if self.copy == 0 {
            return Some("the pieces of a part are counted from 1".into());
        }
        let on = |at: f64| at.is_finite() && at.abs() <= MAX_MM;
        if !(on(self.x_mm) && on(self.y_mm)) {
            return Some(format!("a piece lies at most {MAX_MM} mm from the corner"));
        }
        (self.turn_deg > MAX_TURN_DEG)
            .then(|| format!("a piece is turned by 0 to {MAX_TURN_DEG} degrees"))
    }
}

/// A plate as its parts are now.
#[derive(Debug, Clone, PartialEq)]
pub struct Standing<'a> {
    pub plate: &'a BuildPlate,
    /// The name of the target its pieces are made for, in `targets.lock`.
    pub target: &'a str,
    /// The pieces that print on it.
    pub pieces: Vec<&'a Piece>,
}

impl Plates {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn plate(&self, number: u32) -> Option<&BuildPlate> {
        self.0.iter().find(|plate| plate.number == number)
    }

    /// The plate `id` lies on, and the piece.
    pub fn find(&self, id: &PieceId) -> Option<(&BuildPlate, &Piece)> {
        self.0.iter().find_map(|plate| {
            let piece = plate.pieces.iter().find(|piece| piece.is(id))?;
            Some((plate, piece))
        })
    }

    /// The lowest number no plate has.
    pub fn free_number(&self) -> u32 {
        (1..)
            .find(|number| self.plate(*number).is_none())
            .unwrap_or(u32::MAX)
    }

    /// The lowest number no piece of `part` has.
    pub fn free_copy(&self, part: &str) -> u32 {
        let taken: BTreeSet<u32> = self
            .0
            .iter()
            .flat_map(|plate| &plate.pieces)
            .filter(|piece| piece.part == part)
            .map(|piece| piece.copy)
            .collect();
        (1..).find(|copy| !taken.contains(copy)).unwrap_or(u32::MAX)
    }

    /// These plates without the pieces `gone` names. A plate that holds
    /// nothing any more goes too.
    pub fn without(&self, gone: impl Fn(&Piece) -> bool) -> Self {
        let mut left = self.clone();
        for plate in &mut left.0 {
            plate.pieces.retain(|piece| !gone(piece));
        }
        left.0.retain(|plate| !plate.pieces.is_empty());
        left
    }

    /// These plates in the order the file keeps: by number, the pieces by
    /// part and number. An empty plate is none.
    pub fn sorted(mut self) -> Self {
        self.0.retain(|plate| !plate.pieces.is_empty());
        self.0.sort_by_key(|plate| plate.number);
        for plate in &mut self.0 {
            plate.pieces.sort_by_key(Piece::id);
        }
        self
    }

    /// What is wrong with the plates, in a sentence, or `None` when they can
    /// be kept.
    pub fn problem(&self) -> Option<String> {
        if self.0.len() > MAX_PLATES {
            return Some(format!("a project has at most {MAX_PLATES} plates"));
        }
        if self.0.iter().map(|plate| plate.pieces.len()).sum::<usize>() > MAX_PIECES {
            return Some(format!("at most {MAX_PIECES} pieces lie on plates"));
        }
        let mut numbers = BTreeSet::new();
        let mut pieces = BTreeSet::new();
        for plate in &self.0 {
            if plate.number == 0 || !numbers.insert(plate.number) {
                return Some("plates are counted from 1, each number once".into());
            }
            if plate.pieces.is_empty() {
                return Some(format!("plate {} is empty", plate.number));
            }
            for piece in &plate.pieces {
                if let Some(why) = piece.problem() {
                    return Some(format!("plate {}: {why}", plate.number));
                }
                if !pieces.insert(piece.id()) {
                    return Some(format!(
                        "piece {} of {} lies in two places",
                        piece.copy, piece.part
                    ));
                }
            }
        }
        None
    }

    /// The plates as the parts of `state` are now, with what each is made
    /// for: what most of its pieces are made for, the one named first of
    /// equally many. A piece that is made for something else, or for
    /// nothing, or whose part is gone, bought or printed in pieces since
    /// (F-803), is left out, and so is a plate without a piece.
    pub fn standing<'a>(&'a self, state: &'a ProjectState) -> Vec<Standing<'a>> {
        let elsewhere: BTreeSet<&str> = state
            .part_ids()
            .filter(|part| pieces::is_split(state, part) || state.is_bought(part))
            .collect();
        let target_of = |part: &str| match elsewhere.contains(part) {
            true => None,
            false => state.target_of(part),
        };
        self.0
            .iter()
            .filter_map(|plate| {
                let mut count: BTreeMap<&str, usize> = BTreeMap::new();
                for piece in &plate.pieces {
                    if let Some(target) = target_of(&piece.part) {
                        *count.entry(target).or_default() += 1;
                    }
                }
                let most = count.values().copied().max()?;
                let (target, _) = count.into_iter().find(|(_, n)| *n == most)?;
                let pieces = plate
                    .pieces
                    .iter()
                    .filter(|piece| target_of(&piece.part) == Some(target))
                    .collect();
                Some(Standing {
                    plate,
                    target,
                    pieces,
                })
            })
            .collect()
    }
}

/// The version of a plate as the parts of `state` are now: a SHA-256 over
/// what it is made for, and over each piece's version, how it lies and
/// where. `None` when a part on it does not resolve, so it has none.
/// `values` are the state's parameters, evaluated.
pub fn version(
    state: &ProjectState,
    standing: &Standing<'_>,
    values: &Evaluation,
) -> Option<String> {
    let mut parts: BTreeMap<&str, (String, String)> = BTreeMap::new();
    for piece in &standing.pieces {
        if !parts.contains_key(piece.part.as_str()) {
            let built = part_build(state, &piece.part, values).ok().flatten()?;
            let made = (built.version().to_owned(), rebuild::lies(&built.request));
            parts.insert(&piece.part, made);
        }
    }
    let pieces: Vec<_> = standing
        .pieces
        .iter()
        .map(|piece| {
            let (version, lies) = &parts[piece.part.as_str()];
            json!([
                piece.part,
                piece.copy,
                version,
                lies,
                piece.x_mm,
                piece.y_mm,
                piece.turn_deg
            ])
        })
        .collect();
    let whole = json!([standing.target, pieces]).to_string();
    Some(rebuild::sha256_hex(whole.as_bytes()))
}

/// How many good pieces of `part` the user has at `version`, of the
/// `needed` ones: the sum over its records of that version that came out. A
/// record that names no number, from before there were build plates, is of
/// all that are needed. A test piece is none.
pub fn printed(state: &ProjectState, part: &str, version: &str, needed: u32) -> u32 {
    let good = |record: &PrintRecord| {
        record
            .is_of(version)
            .then(|| record.pieces.unwrap_or(needed))
    };
    state
        .prints_of(part)
        .filter_map(|(_, record)| good(record))
        .fold(0u32, u32::saturating_add)
        .min(needed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChangeSet;
    use crate::prints::{PrintResult, VERSION_LEN};

    fn piece(part: &str, copy: u32, x_mm: f64, y_mm: f64) -> Piece {
        Piece {
            part: part.into(),
            copy,
            x_mm,
            y_mm,
            turn_deg: 0,
        }
    }

    fn plate(number: u32, pieces: Vec<Piece>) -> BuildPlate {
        BuildPlate {
            number,
            locked: false,
            pieces,
        }
    }

    /// Four parts: `wheel`, `nose` and `floor` made for PLA, `tyre` for TPU.
    fn state() -> ProjectState {
        let graph = |part: &str, target: Option<&str>| {
            let mut graph =
                json!({ "schema_version": 1, "part": part, "bodies": [], "features": [] });
            if let Some(target) = target {
                graph["target"] = json!(target);
            }
            graph
        };
        let change = ChangeSet::default()
            .set_part("wheel", graph("wheel", None))
            .set_part("nose", graph("nose", None))
            .set_part("floor", graph("floor", None))
            .set_part("tyre", graph("tyre", Some("tpu")))
            .set_target("pla", json!({ "material": "pla" }))
            .set_target("tpu", json!({ "material": "tpu" }))
            .set_default_target(Some("pla"));
        let mut state = ProjectState::new();
        state.apply(&change).unwrap();
        state
    }

    #[test]
    fn plates_that_cannot_be_kept_say_why() {
        let on = |pieces| Plates(vec![plate(1, pieces)]);
        let wheel = piece("wheel", 1, 20.0, 20.0);
        assert_eq!(on(vec![wheel.clone()]).problem(), None);
        assert_eq!(Plates::default().problem(), None);
        let turned = |turn_deg| {
            on(vec![Piece {
                turn_deg,
                ..wheel.clone()
            }])
        };
        for turn in [45, 270, 359] {
            assert_eq!(turned(turn).problem(), None);
        }
        for (bad, why) in [
            (on(vec![]), "is empty"),
            (on(vec![piece("Wheel", 1, 1.0, 1.0)]), "not a part id"),
            (on(vec![piece("wheel", 0, 1.0, 1.0)]), "from 1"),
            (on(vec![piece("wheel", 1, f64::NAN, 1.0)]), "at most"),
            (on(vec![piece("wheel", 1, 1.0, 10_001.0)]), "at most"),
            (turned(360), "0 to 359"),
            (on(vec![wheel.clone(), wheel.clone()]), "two places"),
            (
                Plates(vec![
                    plate(1, vec![wheel.clone()]),
                    plate(2, vec![wheel.clone()]),
                ]),
                "two places",
            ),
            (
                Plates(vec![
                    plate(1, vec![wheel.clone()]),
                    plate(1, vec![piece("nose", 1, 1.0, 1.0)]),
                ]),
                "each number once",
            ),
            (Plates(vec![plate(0, vec![wheel.clone()])]), "from 1"),
            (
                on((1..=301).map(|n| piece("wheel", n, 1.0, 1.0)).collect()),
                "at most 300",
            ),
        ] {
            let said = bad.problem().unwrap_or_default();
            assert!(said.contains(why), "{said:?}, not {why:?}");
        }
    }

    #[test]
    fn the_file_names_no_target_and_only_what_is_not_the_default() {
        let mut one = plate(1, vec![piece("wheel", 2, 20.5, 30.0)]);
        let text = serde_json::to_value(Plates(vec![one.clone()])).unwrap();
        assert_eq!(
            text,
            json!([{ "number": 1, "pieces": [
                { "part": "wheel", "copy": 2, "x_mm": 20.5, "y_mm": 30.0 }
            ] }])
        );
        one.locked = true;
        one.pieces[0].turn_deg = 90;
        let both = Plates(vec![one]);
        let text = serde_json::to_string(&both).unwrap();
        assert!(text.contains(r#""locked":true"#) && text.contains(r#""turn_deg":90"#));
        assert_eq!(serde_json::from_str::<Plates>(&text).unwrap(), both);
    }

    #[test]
    fn a_plate_holds_the_parts_that_most_of_it_is_made_for() {
        let mut state = state();
        let plates = Plates(vec![
            plate(
                1,
                vec![
                    piece("gone", 1, 0.0, 0.0),
                    piece("nose", 1, 0.0, 0.0),
                    piece("tyre", 1, 0.0, 0.0),
                    piece("wheel", 1, 0.0, 0.0),
                ],
            ),
            plate(2, vec![piece("tyre", 2, 0.0, 0.0)]),
            plate(3, vec![piece("gone", 2, 0.0, 0.0)]),
        ]);
        let shown = |state: &ProjectState| -> Vec<(u32, String, Vec<String>)> {
            plates
                .standing(state)
                .iter()
                .map(|s| {
                    let parts = s.pieces.iter().map(|p| p.part.clone()).collect();
                    (s.plate.number, s.target.to_string(), parts)
                })
                .collect()
        };
        assert_eq!(
            shown(&state),
            [
                (1, "pla".into(), vec!["nose".into(), "wheel".into()]),
                (2, "tpu".into(), vec!["tyre".into()]),
            ]
        );
        // Made for nothing, a part lies on no plate.
        state
            .apply(&ChangeSet::default().set_default_target(None))
            .unwrap();
        assert_eq!(shown(&state).len(), 2);
        assert_eq!(shown(&state)[0].2, ["tyre"]);
    }

    #[test]
    fn a_plates_version_follows_its_parts_and_their_places() {
        let mut state = state();
        let mut plates = Plates(vec![plate(
            1,
            vec![piece("nose", 1, 20.0, 20.0), piece("wheel", 1, 80.0, 20.0)],
        )]);
        let of = |state: &ProjectState, plates: &Plates| {
            let values = state.params().evaluate();
            version(state, &plates.standing(state)[0], &values).unwrap()
        };
        let first = of(&state, &plates);
        assert_eq!(first.len(), VERSION_LEN);
        assert_eq!(first, of(&state, &plates));
        // The number and the lock are not what is printed.
        plates.0[0].number = 4;
        plates.0[0].locked = true;
        assert_eq!(first, of(&state, &plates));
        for change in [
            |p: &mut Piece| p.x_mm = 21.0,
            |p: &mut Piece| p.turn_deg = 90,
        ] {
            let mut other = plates.clone();
            change(&mut other.0[0].pieces[0]);
            assert_ne!(first, of(&state, &other));
        }
        let fewer = plates.without(|p| p.part == "wheel");
        assert_ne!(first, of(&state, &fewer));
        // Another target of the whole plate is another file.
        let change = ChangeSet::default()
            .set_target("petg", json!({ "material": "petg" }))
            .set_default_target(Some("petg"));
        state.apply(&change).unwrap();
        assert_ne!(first, of(&state, &plates));
    }

    #[test]
    fn numbers_and_pieces_are_reused_once_they_are_free() {
        let plates = Plates(vec![
            plate(
                3,
                vec![piece("wheel", 3, 0.0, 0.0), piece("nose", 1, 0.0, 0.0)],
            ),
            plate(1, vec![piece("wheel", 1, 0.0, 0.0)]),
        ]);
        assert_eq!(plates.free_number(), 2);
        assert_eq!(plates.free_copy("wheel"), 2);
        assert_eq!(plates.free_copy("nose"), 2);
        assert_eq!(plates.free_copy("floor"), 1);
        let id = |part: &str, copy| PieceId {
            part: part.into(),
            copy,
        };
        assert_eq!(plates.find(&id("wheel", 3)).map(|(p, _)| p.number), Some(3));
        assert_eq!(plates.find(&id("wheel", 2)), None);
        let left = plates.without(|p| p.part == "wheel");
        assert_eq!(left.0.len(), 1);
        let sorted = plates.sorted();
        assert_eq!(sorted.0[0].number, 1);
        assert_eq!(sorted.0[1].pieces[0].part, "nose");
    }

    #[test]
    fn good_pieces_add_up_to_what_is_needed() {
        let version = "a".repeat(VERSION_LEN);
        let record = |result, pieces, version: &str| PrintRecord {
            part: "wheel".into(),
            name: None,
            version: version.into(),
            target: "pla".into(),
            pinned: json!({}),
            result,
            note: None,
            at: "2026-12-26T10:00:00Z".into(),
            pieces,
            drawn_mm: BTreeMap::new(),
            fit: None,
            outdated_by: None,
            test_piece: false,
            failure: None,
            answers: None,
        };
        let mut state = state();
        assert_eq!(printed(&state, "wheel", &version, 4), 0);
        let change = ChangeSet::default()
            .add_print(1, record(PrintResult::Ok, Some(2), &version))
            .add_print(2, record(PrintResult::Failed, Some(1), &version))
            .add_print(3, record(PrintResult::Ok, Some(4), &"b".repeat(64)));
        state.apply(&change).unwrap();
        assert_eq!(printed(&state, "wheel", &version, 4), 2);
        // Never more than what is needed.
        assert_eq!(printed(&state, "wheel", &version, 1), 1);
        // A record without a number is of all of them.
        let change = ChangeSet::default().add_print(4, record(PrintResult::Ok, None, &version));
        state.apply(&change).unwrap();
        assert_eq!(printed(&state, "wheel", &version, 4), 4);
    }
}
