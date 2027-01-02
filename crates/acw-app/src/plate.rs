//! How each part lies on the plate it will print on, as the window's Print
//! prep mode shows it (F-506, F-801, F-802; architecture, "Viewport").
//!
//! The core works every number out, so the window draws the part where the
//! file for the slicer puts it: turned as the worker turns it, with the
//! middle of its box over the point [`export_slicer_3mf::placement`] picks.
//! The plate and its exclusion zones are those of the target `targets.lock`
//! pins (AD-13).
//!
//! [`export_slicer_3mf::placement`]: acw_tools::tools::export_slicer_3mf::placement

use std::collections::BTreeMap;

use acw_checks::orientation::Lying;
use acw_core::{Pose, ProjectState};
use acw_print::{Target, Usable};
use acw_tools::tools::export_slicer_3mf::placement;
use serde::Serialize;

/// A part on its plate. A part without a target that can be used has none.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OnPlate {
    pub part: String,
    pub plate: Plate,
    /// Where the part's own mesh lies, in plate coordinates: X and Y from
    /// the printable area's front-left corner, Z up from the plate. `None`
    /// until the part is rebuilt, and for one that has no body or cannot
    /// lie as it was laid.
    pub pose: Option<Pose>,
    /// The steepest overhang that prints there without support, from the
    /// vertical (F-504): Analyze mode's overhang map ends its calm colours
    /// at it. `None` when the shipped rules cannot be read.
    pub overhang_max_deg: Option<f64>,
}

/// The printable area of a target's plate (F-801).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plate {
    /// Its length along X and Y.
    pub size_mm: [f64; 2],
    /// How high the printer prints.
    pub height_mm: f64,
    /// Kept free on every side of the area.
    pub edge_margin_mm: f64,
    /// What the tool head must not print on.
    pub zones: Vec<Zone>,
}

/// An exclusion zone: a rectangle of the plate, by two corners.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Zone {
    /// Why it is kept free, from the printer's profile.
    pub name: String,
    pub min_mm: [f64; 2],
    pub max_mm: [f64; 2],
}

impl Plate {
    pub(crate) fn of(usable: &Usable) -> Self {
        Self {
            size_mm: [usable.x_mm, usable.y_mm],
            height_mm: usable.height_mm,
            edge_margin_mm: usable.edge_margin_mm,
            zones: usable
                .exclusion_zones
                .iter()
                .map(|zone| Zone {
                    name: zone.name.clone(),
                    min_mm: [zone.x_min_mm, zone.y_min_mm],
                    max_mm: [zone.x_max_mm, zone.y_max_mm],
                })
                .collect(),
        }
    }
}

/// Where a part that lies as `lying` stands on the plate of `target`.
fn pose(target: &Target, lying: &Lying) -> Pose {
    let placed = placement(target, Some(lying));
    standing(lying, placed.turn_deg, placed.plate_center_mm)
}

/// The pose of the part's own mesh, as it lies and turned about Z by
/// `turn_deg`, with the middle of its box over `center_mm` of the plate.
pub(crate) fn standing(lying: &Lying, turn_deg: u16, center_mm: [f64; 2]) -> Pose {
    let middle = lying.outline().turned(turn_deg).middle_mm;
    Pose {
        move_mm: [
            center_mm[0] - middle[0],
            center_mm[1] - middle[1],
            0.0 - lying.min_mm[2],
        ],
        ..Pose::upright(lying.up).turned_about_z(f64::from(turn_deg))
    }
}

/// The parts `lying` names, each on the plate of the target it is made for
/// in `model`. Parts share targets, so each target is read once.
pub fn of_parts<'a>(
    model: &ProjectState,
    lying: impl Iterator<Item = (&'a str, Option<&'a Lying>)>,
) -> Vec<OnPlate> {
    let mut targets: BTreeMap<&str, Option<Target>> = BTreeMap::new();
    let overhang_max_deg = acw_checks::rules().ok().map(|rules| rules.overhang.max_deg);
    lying
        .filter_map(|(part, lying)| {
            let name = model.target_of(part)?;
            let target = targets
                .entry(name)
                .or_insert_with(|| acw_tools::target::pinned(model, name).ok())
                .as_ref()?;
            Some(OnPlate {
                part: part.to_string(),
                plate: Plate::of(&target.printer.usable),
                pose: lying.map(|lying| pose(target, lying)),
                overhang_max_deg,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use acw_core::ChangeSet;
    use acw_print::Catalog;
    use serde_json::json;

    use super::*;

    const PLA: &str = "p1s_pla";

    /// A model with a `wing` made for PLA on the P1S.
    fn model() -> ProjectState {
        let catalog = Catalog::builtin().unwrap();
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        let pinned = serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap();
        let mut state = ProjectState::new();
        let graph = json!({ "schema_version": 1, "bodies": [], "features": [] });
        let change = ChangeSet::default()
            .set_part("wing", graph)
            .set_target(PLA, pinned)
            .set_default_target(Some(PLA));
        state.apply(&change).unwrap();
        state
    }

    fn on_plate(state: &ProjectState, lying: Option<&Lying>) -> OnPlate {
        let mut found = of_parts(state, [("wing", lying)].into_iter());
        assert_eq!(found.len(), 1);
        found.remove(0)
    }

    #[test]
    fn a_part_as_modeled_sits_in_the_middle_of_its_plate() {
        let state = model();
        let lying = Lying {
            up: [0.0, 0.0, 1.0],
            min_mm: [10.0, -20.0, -3.0],
            max_mm: [70.0, 20.0, 2.0],
            reach_mm: Vec::new(),
        };
        let shown = on_plate(&state, Some(&lying));
        assert_eq!(shown.plate.size_mm, [256.0, 256.0]);
        assert_eq!(shown.overhang_max_deg, Some(45.0));
        let zones: Vec<&str> = shown.plate.zones.iter().map(|z| z.name.as_str()).collect();
        assert_eq!(zones, ["Filament cutter stopper"]);
        assert_eq!(shown.plate.zones[0].max_mm, [18.0, 28.0]);
        let pose = shown.pose.unwrap();
        assert_eq!(
            pose.box_of(lying.min_mm, lying.max_mm),
            ([98.0, 108.0, 0.0], [158.0, 148.0, 5.0])
        );
        // Without a rebuild the plate shows, and the part does not.
        assert_eq!(on_plate(&state, None).pose, None);
    }

    /// The pose turns the part's own mesh, whose box is that of the part as
    /// modeled, onto the box the worker measured of the turned part.
    #[test]
    fn a_part_laid_on_its_end_stands_as_the_worker_turns_it() {
        let state = model();
        let modeled = ([0.0, 0.0, 0.0], [60.0, 120.0, 10.0]);
        // What `orient.py` answers for a part with +Y, -Z and -X up.
        for (up, min_mm, max_mm) in [
            ([0.0, 1.0, 0.0], [0.0, -10.0, 0.0], [60.0, 0.0, 120.0]),
            ([0.0, 0.0, -1.0], [0.0, -120.0, -10.0], [60.0, 0.0, 0.0]),
            ([-1.0, 0.0, 0.0], [0.0, 0.0, -60.0], [10.0, 120.0, 0.0]),
        ] {
            let lying = Lying {
                up,
                min_mm,
                max_mm,
                reach_mm: Vec::new(),
            };
            let pose = on_plate(&state, Some(&lying)).pose.unwrap();
            let (low, high) = pose.box_of(modeled.0, modeled.1);
            let size = lying.size_mm();
            for axis in 0..3 {
                assert!(
                    (high[axis] - low[axis] - size[axis]).abs() < 1e-9,
                    "{up:?}: {low:?} {high:?}"
                );
            }
            assert!(low[2].abs() < 1e-9, "{up:?}: {low:?}");
            let middle = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
            assert!(middle.iter().all(|m| (m - 128.0).abs() < 1e-9), "{up:?}");
        }
    }

    #[test]
    fn a_large_part_lies_clear_of_the_zone_as_the_file_puts_it() {
        let state = model();
        let target = acw_tools::target::pinned(&state, PLA).unwrap();
        let lying = Lying {
            up: [0.0, 0.0, 1.0],
            min_mm: [0.0, 0.0, 0.0],
            max_mm: [250.0, 200.0, 4.0],
            reach_mm: Vec::new(),
        };
        let pose = on_plate(&state, Some(&lying)).pose.unwrap();
        let [x, y] = placement(&target, Some(&lying)).plate_center_mm;
        assert_eq!(pose.move_mm, [x - 125.0, y - 100.0, 0.0]);
        assert!(pose.move_mm[1] >= 28.0, "it lies on the cutter's zone");
    }

    /// ACW-281: what fits only on the slant is shown like that, over the
    /// middle of the plate, as the file for the slicer lays it.
    #[test]
    fn a_long_part_shows_on_the_slant() {
        let state = model();
        let lying = Lying {
            up: [0.0, 0.0, 1.0],
            min_mm: [-20.0, 5.0, 0.0],
            max_mm: [257.0, 85.2, 93.2],
            reach_mm: Vec::new(),
        };
        let pose = on_plate(&state, Some(&lying)).pose.unwrap();
        let (low, high) = pose.box_of(lying.min_mm, lying.max_mm);
        for axis in 0..2 {
            let (long, middle) = (high[axis] - low[axis], (high[axis] + low[axis]) / 2.0);
            assert!((long - 252.578).abs() < 1e-2, "{low:?} {high:?}");
            assert!((middle - 128.0).abs() < 1e-9, "{low:?} {high:?}");
        }
    }

    #[test]
    fn a_part_made_for_nothing_has_no_plate() {
        let mut state = model();
        let change = ChangeSet::default().set_default_target(None);
        state.apply(&change).unwrap();
        assert!(of_parts(&state, [("wing", None)].into_iter()).is_empty());
    }
}
