//! What Analyze mode reads of the parts together (F-600, F-608; spec
//! section 7, "Modes"; architecture, "Analyze mode"): the size and the mass
//! of each part, the sum of the masses, and the centre of mass of the parts
//! where they stand.
//!
//! The core works every number out, so the window adds nothing up (AD-04).
//! A part's own mass is the estimate of [`acw_tools::mass`] for the target
//! it is made for. A part counts as often as on the shopping list
//! ([`acw_core::shopping::pieces`]): once for each place it stands at, and
//! once while it has none.
//!
//! Only printed parts weigh. The standard sizes of screws, nuts, inserts,
//! bearings and shafts hold no mass, so a sum with some of the bought parts
//! would look complete and not be: the window says that they are left out.
//!
//! The shopping list takes its grams from here too ([`shopping`], F-706).

use std::collections::BTreeMap;

use acw_core::shopping::pieces;
use acw_core::{Pose, ProjectState};
use acw_rules::mass::together;
pub use acw_tools::mass::Missing;
use acw_tools::mass::Weight;
use acw_tools::references::is_made;
use acw_tools::shopping::{self, ShoppingList};
use serde::Serialize;

use crate::assembly::Stood;
use crate::preview::{Measured, Weigher};

/// The analysis slice.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Analysis {
    /// Every part, in the model's order.
    pub parts: Vec<Analysed>,
    /// The mass of all pieces together, in g. `None` while no part has one.
    pub mass_g: Option<f64>,
    /// How far a slicer's answer may lie from that sum, to each side, in %
    /// (F-608): as far as it may from the least exact of its parts.
    pub mass_accuracy_pct: Option<f64>,
    /// How many pieces that is.
    pub pieces: u32,
    /// The centre of mass of the pieces together, in mm. `None` while none
    /// of them weighs or stands anywhere.
    pub centre_of_mass_mm: Option<[f64; 3]>,
    /// The mass of the pieces that centre is of, in g: without the pieces
    /// that stand nowhere yet.
    pub centre_mass_g: Option<f64>,
    /// Whether the centre is that of the parts at their places. While no
    /// part has a place it is that of all parts as modeled.
    pub placed: bool,
    /// The parts that count in the sum and not in the centre, since a piece
    /// of them stands nowhere yet.
    pub adrift: Vec<String>,
}

/// One part.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Analysed {
    pub part: String,
    /// How many pieces of it the project holds
    /// ([`acw_core::shopping::pieces`]).
    pub count: u32,
    /// The box around its bodies along X, Y and Z as modeled, in mm. `None`
    /// until its rebuild is known.
    pub size_mm: Option<[f64; 3]>,
    /// Where that box begins, so the window can lay two parts side by side.
    pub min_mm: Option<[f64; 3]>,
    pub volume_mm3: Option<f64>,
    /// The mass of all its pieces, in g. One piece's is the part's
    /// `weight`.
    pub mass_g: Option<f64>,
    /// Why it has no mass.
    pub missing: Option<Missing>,
}

/// What the viewport's rebuild says of a part.
#[derive(Debug, Clone, Copy)]
pub enum Built<'a> {
    Waits,
    Failed,
    /// `None` for a part without a body.
    Done(Option<&'a Measured>),
}

/// The analysis of `state`, whose parts are rebuilt as `built` says and
/// stand as `stood` says.
pub fn of(state: &ProjectState, built: &BTreeMap<&str, Built<'_>>, stood: &[Stood]) -> Analysis {
    let mut weigher = Weigher::new(state);
    let mut found = Analysis {
        placed: !stood.is_empty(),
        ..Analysis::default()
    };
    let mut masses: Vec<(f64, [f64; 3])> = Vec::new();
    let mut standing: Vec<(f64, [f64; 3])> = Vec::new();
    let pieces = pieces(state, &state.params().evaluate());
    // Nothing of a file to design around or of a bought component is printed
    // (F-704, F-404).
    // A part that is printed in pieces counts as itself (F-803).
    let counts =
        |part: &&str| is_made(state, part) && acw_core::pieces::stands_for(state, part).is_none();
    for part in state.part_ids().filter(counts) {
        let measured = measured(built, part);
        let weight = measured.and_then(|measured| weighed(&mut weigher, part, measured));
        let places: Vec<Option<Pose>> = stood
            .iter()
            .filter(|s| s.part == part)
            .map(|s| s.pose)
            .collect();
        let count = pieces.get(part).copied().unwrap_or(1);
        if let Ok(weight) = &weight {
            let (mass, centre) = (weight.mass_g, weight.centre_of_mass_mm);
            found.pieces = found.pieces.saturating_add(count);
            let least = found.mass_accuracy_pct.unwrap_or_default();
            found.mass_accuracy_pct = Some(least.max(weight.accuracy_pct));
            masses.push((mass * f64::from(count), centre));
            if found.placed {
                let poses = places.iter().flatten();
                standing.extend(poses.map(|pose| (mass, pose.apply(centre))));
                // A joint's loose pin may stand at fewer places than there
                // are pieces of it.
                if places.len() < count as usize || places.contains(&None) {
                    found.adrift.push(part.to_string());
                }
            } else {
                standing.push((mass * f64::from(count), centre));
            }
        }
        let measured = measured.ok().flatten();
        found.parts.push(Analysed {
            part: part.to_string(),
            count,
            size_mm: measured.map(|m| m.size_mm),
            min_mm: measured.map(|m| m.min_mm),
            volume_mm3: measured.map(|m| m.volume_mm3),
            mass_g: weight.as_ref().ok().map(|w| w.mass_g * f64::from(count)),
            missing: weight.err(),
        });
    }
    found.mass_g = together(&masses).map(|(mass, _)| mass);
    let standing = together(&standing);
    found.centre_mass_g = standing.map(|(mass, _)| mass);
    found.centre_of_mass_mm = standing.map(|(_, centre)| centre);
    found
}

/// The shopping list of `state` (F-706), with the grams of the parts as
/// `built` says.
pub fn shopping(state: &ProjectState, built: &BTreeMap<&str, Built<'_>>) -> ShoppingList {
    let mut weigher = Weigher::new(state);
    shopping::of(state, &mut |part| {
        weighed(&mut weigher, part, measured(built, part)?)
    })
}

/// What `built` says of `part`: `None` for one without a body.
fn measured<'a>(
    built: &BTreeMap<&str, Built<'a>>,
    part: &str,
) -> Result<Option<&'a Measured>, Missing> {
    match built.get(part) {
        Some(Built::Done(measured)) => Ok(*measured),
        Some(Built::Failed) => Err(Missing::NotBuilt),
        Some(Built::Waits) | None => Err(Missing::Waits),
    }
}

/// What `part` weighs for its target, or why it does not.
fn weighed(
    weigher: &mut Weigher<'_>,
    part: &str,
    measured: Option<&Measured>,
) -> Result<Weight, Missing> {
    let bodies = measured.map(|m| m.bodies.as_slice()).unwrap_or_default();
    if bodies.is_empty() {
        return Err(Missing::Empty);
    }
    match weigher.ask(part, bodies) {
        None => Err(Missing::NoTarget),
        Some(weight) => weight.map_err(|why| Missing::from(&why)),
    }
}

#[cfg(test)]
mod tests {
    use acw_core::ChangeSet;
    use acw_print::Catalog;
    use acw_rules::mass::BodyGeometry;
    use serde_json::json;

    use super::*;

    const PLA: &str = "p1s_pla";

    /// A model with these parts. Those of `aimed` are made for PLA on the
    /// P1S.
    fn model(aimed: &[&str], aimless: &[&str]) -> ProjectState {
        let catalog = Catalog::builtin().unwrap();
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        let pinned = serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap();
        let graph = json!({ "schema_version": 1, "bodies": [], "features": [] });
        let mut change = ChangeSet::default().set_target(PLA, pinned);
        for part in aimed {
            let mut own = graph.clone();
            own["target"] = json!(PLA);
            change = change.set_part(part, own);
        }
        for part in aimless {
            change = change.set_part(part, graph.clone());
        }
        let mut state = ProjectState::new();
        state.apply(&change).unwrap();
        state
    }

    /// A thin box whose walls fill it, so it weighs its volume times the
    /// density, with its centre at `centre`.
    fn solid(volume_mm3: f64, centre: [f64; 3]) -> Measured {
        Measured {
            size_mm: [volume_mm3, 1.0, 1.0],
            min_mm: [0.0; 3],
            volume_mm3,
            weight: None,
            bodies: vec![BodyGeometry {
                volume_mm3,
                centre_mm: centre,
                inertia_mm5: [0.0; 6],
                area_mm2: 1e6,
                area_centre_mm: centre,
                area_inertia_mm4: [0.0; 6],
            }],
            swings: Vec::new(),
            kept: Vec::new(),
        }
    }

    fn at(part: &str, place: &str, pose: Option<Pose>) -> Stood {
        Stood {
            place: place.into(),
            part: part.into(),
            pose,
            waits: false,
            error: None,
        }
    }

    /// `state` with the places of `stood`.
    fn placed(mut state: ProjectState, stood: &[Stood]) -> ProjectState {
        let mut change = ChangeSet::default();
        for at in stood {
            let on = json!({ "part": at.part, "on": { "skeleton": "axle" } });
            change = change.set_placement(&at.place, serde_json::from_value(on).unwrap());
        }
        state.apply(&change).unwrap();
        state
    }

    fn moved(x: f64) -> Option<Pose> {
        Some(Pose {
            move_mm: [x, 0.0, 0.0],
            ..Pose::AS_MODELED
        })
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9 * a.abs().max(b.abs()).max(1.0)
    }

    #[test]
    fn a_part_counts_once_for_each_place_and_the_centre_is_where_they_stand() {
        let state = model(&["floor", "wheel"], &[]);
        let (floor, wheel) = (solid(4000.0, [0.0; 3]), solid(1000.0, [0.0, 0.0, 5.0]));
        let built = BTreeMap::from([
            ("floor", Built::Done(Some(&floor))),
            ("wheel", Built::Done(Some(&wheel))),
        ]);
        let stood = [
            at("floor", "floor", moved(0.0)),
            at("wheel", "front", moved(100.0)),
            at("wheel", "rear", moved(-20.0)),
        ];
        let found = of(&placed(state, &stood), &built, &stood);
        let density = 4000.0 / found.parts[0].mass_g.unwrap();
        assert_eq!((found.parts[1].count, found.pieces), (2, 3));
        assert!(close(found.parts[1].mass_g.unwrap(), 2000.0 / density));
        assert!(close(found.mass_g.unwrap(), 6000.0 / density));
        assert_eq!(found.mass_accuracy_pct, Some(15.0));
        // 1000 mm³ at 100 and one at -20 beside 4000 mm³ at 0.
        let centre = found.centre_of_mass_mm.unwrap();
        assert!(close(centre[0], 80.0 / 6.0) && close(centre[2], 10.0 / 6.0));
        assert!(found.placed && found.adrift.is_empty());
    }

    /// A file to design around weighs nothing and is no part to weigh
    /// (F-704).
    #[test]
    fn a_part_that_only_holds_a_file_is_left_out() {
        let mut state = model(&["floor", "motor"], &[]);
        let mut motor = state.part("motor").unwrap().clone();
        motor["features"] = json!([{ "type": "import", "id": "file", "intent": "i",
            "file": format!("{}.step", "a".repeat(64)), "on": { "plane": "XY" } }]);
        let change = ChangeSet::default().set_part("motor", motor);
        state.apply(&change).unwrap();
        let floor = solid(4000.0, [0.0; 3]);
        let built = BTreeMap::from([
            ("floor", Built::Done(Some(&floor))),
            ("motor", Built::Done(None)),
        ]);
        let found = of(&state, &built, &[]);
        assert_eq!((found.parts.len(), found.pieces), (1, 1));
        assert_eq!(found.parts[0].part, "floor");
    }

    #[test]
    fn a_piece_that_stands_nowhere_weighs_but_moves_no_centre() {
        let state = model(&["floor", "nose", "wheel"], &[]);
        let one = solid(1000.0, [1.0, 2.0, 3.0]);
        let built = ["floor", "nose", "wheel"].map(|part| (part, Built::Done(Some(&one))));
        let built = BTreeMap::from(built);
        // The nose has no place, and one of the wheel's cannot be worked out.
        let stood = [
            at("floor", "floor", moved(0.0)),
            at("wheel", "front", None),
            at("wheel", "rear", moved(9.0)),
        ];
        let found = of(&placed(state.clone(), &stood), &built, &stood);
        assert_eq!((found.pieces, found.adrift.len()), (4, 2));
        assert_eq!(found.adrift, ["nose", "wheel"]);
        // The centre is that of two of the four pieces, and so is its mass.
        assert!(close(
            found.centre_mass_g.unwrap() * 2.0,
            found.mass_g.unwrap()
        ));
        let centre = found.centre_of_mass_mm.unwrap();
        assert!(close(centre[0], (1.0 + 10.0) / 2.0), "{centre:?}");
        // Without any place, every part counts as modeled.
        let loose = of(&state, &built, &[]);
        assert_eq!((loose.pieces, loose.placed), (3, false));
        let centre = loose.centre_of_mass_mm.unwrap();
        assert!(
            (0..3).all(|i| close(centre[i], [1.0, 2.0, 3.0][i])),
            "{centre:?}"
        );
        assert!(loose.adrift.is_empty());
        assert_eq!(loose.centre_mass_g, loose.mass_g);
    }

    #[test]
    fn a_joints_pin_that_stands_once_leaves_the_others_out_of_the_centre() {
        let holes = json!({ "type": "alignment_pin", "id": "seam_holes_a", "intent": "i",
            "on": { "face": "floor.end" }, "end": "hole", "diameter": "3 mm", "length": "8 mm",
            "fit": "press", "at": [{ "id": "p0", "at": ["0 mm", "0 mm"] },
                                   { "id": "p1", "at": ["9 mm", "0 mm"] }] });
        let front = json!({ "schema_version": 1, "target": PLA, "bodies": ["main"],
                            "features": [holes] });
        let mut state = model(&["front", "seam_pin"], &[]);
        let change = ChangeSet::default().set_part("front", front);
        state.apply(&change).unwrap();
        let one = solid(1000.0, [0.0; 3]);
        let built = ["front", "seam_pin"].map(|part| (part, Built::Done(Some(&one))));
        let built = BTreeMap::from(built);
        let mut stood = vec![
            at("front", "front", moved(0.0)),
            at("seam_pin", "pin", moved(6.0)),
        ];
        let found = of(&placed(state.clone(), &stood), &built, &stood);
        assert_eq!((found.parts[1].count, found.pieces), (2, 3));
        assert_eq!(found.adrift, ["seam_pin"]);
        stood.push(at("seam_pin", "pin_2", moved(9.0)));
        let found = of(&placed(state, &stood), &built, &stood);
        assert_eq!((found.pieces, found.adrift.len()), (3, 0));
    }

    #[test]
    fn a_part_without_a_mass_says_why_and_the_others_still_add_up() {
        let state = model(&["broken", "done", "empty", "waiting"], &["aimless"]);
        let one = solid(1000.0, [0.0; 3]);
        let built = BTreeMap::from([
            ("aimless", Built::Done(Some(&one))),
            ("broken", Built::Failed),
            ("done", Built::Done(Some(&one))),
            ("empty", Built::Done(None)),
            ("waiting", Built::Waits),
        ]);
        let found = of(&state, &built, &[]);
        let why: BTreeMap<&str, Option<Missing>> = found
            .parts
            .iter()
            .map(|p| (p.part.as_str(), p.missing))
            .collect();
        assert_eq!(why["aimless"], Some(Missing::NoTarget));
        assert_eq!(why["broken"], Some(Missing::NotBuilt));
        assert_eq!(why["done"], None);
        assert_eq!(why["empty"], Some(Missing::Empty));
        assert_eq!(why["waiting"], Some(Missing::Waits));
        assert_eq!(found.pieces, 1);
        let done = found.parts.iter().find(|p| p.part == "done").unwrap();
        assert_eq!(found.mass_g, done.mass_g);
        // A size needs no target.
        let aimless = found.parts.iter().find(|p| p.part == "aimless").unwrap();
        assert_eq!(aimless.volume_mm3, Some(1000.0));
        assert_eq!(aimless.min_mm, Some([0.0; 3]));
        let nothing = of(&state, &BTreeMap::new(), &[]);
        assert_eq!((nothing.mass_g, nothing.centre_of_mass_mm), (None, None));
        assert_eq!(nothing.mass_accuracy_pct, None);
    }
}
