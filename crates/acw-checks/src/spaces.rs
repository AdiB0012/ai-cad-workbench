//! Whether things have the room they need (F-407; architecture, "Components
//! to build around"): a component in a space of the skeleton, and one that
//! runs into a printed body.
//!
//! All of it is plain arithmetic on the component's own sizes ([`Block`]), so
//! a battery that is too long is named before anything is built, and it costs
//! no kernel.
//!
//! - **A thing fits a space** when all of it lies within, along X, Y and Z. A
//!   [`Misfit`] says how far it sticks out, what is too long and by how much,
//!   how far to move it when it only stands wrong, and whether a quarter turn
//!   would help.
//! - **The room it keeps free counts too.** When the thing itself fits and
//!   only a zone does not, the misfit names the zone.
//! - **Against a printed body** the worker measures how much is free along
//!   the component's own axes ([`Free`]), and [`remedy`] says what follows.

use acw_rules::component::ZoneKind;
use acw_rules::component::room::Block;
use serde::{Deserialize, Serialize};

/// A thing may stick out this much (mm) and fits: the core settles a place to
/// a millionth, and no printer or caliper sees it.
const TOLERANCE_MM: f64 = 1e-6;

/// The least and the greatest coordinate along X, Y and Z, in mm.
pub type Extent = [[f64; 2]; 3];

/// How far `blocks` reach along X, Y and Z once they are turned by the rows of
/// `rotation` and moved by `move_mm`. None without a block.
pub fn extent<'b>(
    blocks: impl IntoIterator<Item = &'b Block>,
    rotation: [[f64; 3]; 3],
    move_mm: [f64; 3],
) -> Option<Extent> {
    blocks
        .into_iter()
        .map(|block| {
            std::array::from_fn(|i| block.reach(rotation[i]).map(|along| along + move_mm[i]))
        })
        .reduce(around)
}

/// The extent of two things together.
pub fn around(a: Extent, b: Extent) -> Extent {
    std::array::from_fn(|i| [a[i][0].min(b[i][0]), a[i][1].max(b[i][1])])
}

/// An axis along which a thing is longer than its space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct TooLong {
    /// 0 for X, 1 for Y and 2 for Z.
    pub axis: usize,
    pub needs_mm: f64,
    pub has_mm: f64,
}

/// Why something does not fit its space.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Misfit {
    /// The zone that has no room, when the thing itself is not too long.
    pub zone: Option<ZoneKind>,
    /// Whether the thing itself sticks out, and not only a zone it keeps free.
    pub sticks_out: bool,
    /// How far it sticks out below and above along X, Y and Z; 0 where it
    /// does not.
    pub out_mm: Extent,
    /// Where it is longer than the space, the worst first.
    pub too_long: Vec<TooLong>,
    /// The shortest way to go to fit; none for one that is too long.
    pub move_mm: Option<[f64; 3]>,
    /// Whether one that is too long fits after a quarter turn about Z.
    pub fits_turned: bool,
}

/// What keeps a thing that reaches over `itself`, with the zones it keeps free,
/// from fitting between the corners of `space`. None when it fits.
pub fn misfit(
    itself: Extent,
    zones: &[(ZoneKind, Extent)],
    space: [[f64; 3]; 2],
) -> Option<Misfit> {
    let has: Extent = std::array::from_fn(|i| [space[0][i], space[1][i]]);
    let all = zones.iter().map(|(_, extent)| *extent).fold(itself, around);
    if fits(all, has) {
        return None;
    }
    // The room for a zone is a question only for a thing that has its own.
    let own_size = !too_long(itself, has).is_empty();
    let sticks_out = !fits(itself, has);
    let judged = if own_size { itself } else { all };
    let too_long = too_long(judged, has);
    // How much further than the thing itself a zone reaches along an axis.
    let beyond = |extent: &Extent, axis: usize| {
        (itself[axis][0] - extent[axis][0]).max(0.0) + (extent[axis][1] - itself[axis][1]).max(0.0)
    };
    let zone = match too_long.first() {
        _ if own_size => None,
        // Its own length fits, so the length is one of the thing with a zone,
        // wherever the thing stands.
        Some(TooLong { axis, .. }) => zones
            .iter()
            .max_by(|(_, a), (_, b)| beyond(a, *axis).total_cmp(&beyond(b, *axis))),
        None if sticks_out => None,
        None => zones.iter().find(|(_, extent)| !fits(*extent, has)),
    };
    let zone = zone.map(|(zone, _)| *zone);
    let turned = [judged[1], judged[0], judged[2]];
    Some(Misfit {
        zone,
        sticks_out,
        out_mm: std::array::from_fn(|i| {
            [
                (has[i][0] - judged[i][0]).max(0.0),
                (judged[i][1] - has[i][1]).max(0.0),
            ]
        }),
        move_mm: too_long.is_empty().then(|| {
            std::array::from_fn(|i| {
                let (low, high) = (has[i][0] - judged[i][0], has[i][1] - judged[i][1]);
                if low > 0.0 { low } else { high.min(0.0) }
            })
        }),
        fits_turned: !too_long.is_empty() && self::too_long(turned, has).is_empty(),
        too_long,
    })
}

fn fits(thing: Extent, has: Extent) -> bool {
    (0..3)
        .all(|i| thing[i][0] >= has[i][0] - TOLERANCE_MM && thing[i][1] <= has[i][1] + TOLERANCE_MM)
}

fn too_long(thing: Extent, has: Extent) -> Vec<TooLong> {
    let size = |[low, high]: [f64; 2]| high - low;
    let mut long: Vec<TooLong> = (0..3)
        .map(|axis| TooLong {
            axis,
            needs_mm: size(thing[axis]),
            has_mm: size(has[axis]),
        })
        .filter(|one| one.needs_mm > one.has_mm + TOLERANCE_MM)
        .collect();
    let lacks = |one: &TooLong| one.needs_mm - one.has_mm;
    long.sort_by(|a, b| lacks(b).total_cmp(&lacks(a)));
    long
}

/// How much room a component has where it runs into a printed body, as the
/// worker measured it (`workers/acw_geometry/collide.py`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Free {
    /// Which of the two compared things the component is.
    pub of: Of,
    /// The component's own axes in the space of the first part.
    pub axes: [[f64; 3]; 3],
    /// The size of its body along them.
    pub size_mm: [f64; 3],
    /// How far it is free from its middle, back and ahead along each. None
    /// for an axis that says nothing, and for a way with nothing in it.
    pub free_mm: [Option<[Option<f64>; 2]>; 3],
}

/// The first or the second of two compared things.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Of {
    A,
    B,
}

impl Free {
    pub(crate) fn sound(&self) -> bool {
        let length = |mm: &f64| mm.is_finite() && *mm >= 0.0;
        self.axes.iter().flatten().all(|c| c.is_finite())
            && self.size_mm.iter().all(length)
            && self
                .free_mm
                .iter()
                .flatten()
                .flatten()
                .flatten()
                .all(length)
    }

    /// What is free when `other` was measured of the same component too, at
    /// another body.
    #[must_use]
    pub fn and(&self, other: &Self) -> Self {
        let nearer = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        Self {
            free_mm: std::array::from_fn(|i| {
                self.free_mm[i]
                    .zip(other.free_mm[i])
                    .map(|(a, b)| [nearer(a[0], b[0]), nearer(a[1], b[1])])
            }),
            ..self.clone()
        }
    }
}

/// What would make room for a component that runs into something.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Remedy {
    /// It is longer than what is free there.
    TooLong { needs_mm: f64, has_mm: f64 },
    /// It is free once it goes this far, in the space of the first part.
    Move { by_mm: [f64; 3] },
}

/// What follows from `free`: the shortest move along one of the component's
/// axes that takes it out of the way, or how much too long it is along the
/// axis it has the most room on. None when the component is in the way with its
/// whole cross-section, and no axis says more.
pub fn remedy(free: &Free) -> Option<Remedy> {
    let ways = free
        .free_mm
        .iter()
        .enumerate()
        .filter_map(|(axis, ways)| Some((axis, (*ways)?)));
    let mut best: Option<(f64, Remedy)> = None;
    let mut longest: Option<(f64, Remedy)> = None;
    for (axis, [back, ahead]) in ways {
        let needs_mm = free.size_mm[axis];
        let half = needs_mm / 2.0;
        // How far it has to go along the axis, below zero to go back.
        let lacks = |way: Option<f64>| way.map_or(0.0, |mm| (half - mm).max(0.0));
        let by = lacks(back) - lacks(ahead);
        let has_mm = back.zip(ahead).map(|(back, ahead)| back + ahead);
        if has_mm.is_some_and(|has| has + TOLERANCE_MM < needs_mm) {
            let has_mm = has_mm.unwrap_or_default();
            let share = has_mm / needs_mm;
            if has_mm > 0.0 && longest.is_none_or(|(most, _)| share > most) {
                longest = Some((share, Remedy::TooLong { needs_mm, has_mm }));
            }
        } else if by != 0.0 && best.is_none_or(|(least, _)| by.abs() < least) {
            let by_mm = free.axes[axis].map(|c| c * by + 0.0);
            best = Some((by.abs(), Remedy::Move { by_mm }));
        }
    }
    best.or(longest).map(|(_, remedy)| remedy)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AS_IT_IS: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    /// A quarter turn about Z.
    const TURNED: [[f64; 3]; 3] = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];

    /// The battery of the built-in library: 139 x 47 x 18.5 mm.
    fn battery() -> Block {
        Block::Square {
            min_mm: [-69.5, -23.5, 0.0],
            max_mm: [69.5, 23.5, 18.5],
        }
    }

    fn space(length: f64, width: f64) -> [[f64; 3]; 2] {
        [
            [-length / 2.0, -width / 2.0, 4.0],
            [length / 2.0, width / 2.0, 30.0],
        ]
    }

    #[test]
    fn a_battery_longer_than_its_space_says_by_how_much() {
        let stands = extent([&battery()], AS_IT_IS, [0.0, 0.0, 4.0]).unwrap();
        assert_eq!(misfit(stands, &[], space(139.0, 50.0)), None);
        let short = misfit(stands, &[], space(120.0, 50.0)).unwrap();
        assert_eq!(short.out_mm, [[9.5, 9.5], [0.0, 0.0], [0.0, 0.0]]);
        let TooLong {
            axis,
            needs_mm,
            has_mm,
        } = short.too_long[0];
        assert_eq!((axis, needs_mm, has_mm), (0, 139.0, 120.0));
        assert_eq!((short.move_mm, short.fits_turned), (None, false));
        // In a space that is long the other way it only has to turn.
        let across = misfit(stands, &[], space(60.0, 150.0)).unwrap();
        assert!(across.fits_turned);
        let turned = extent([&battery()], TURNED, [0.0, 0.0, 4.0]).unwrap();
        assert_eq!(misfit(turned, &[], space(60.0, 150.0)), None);
    }

    #[test]
    fn one_that_only_stands_wrong_says_how_far_to_move_it() {
        let stands = extent([&battery()], AS_IT_IS, [12.0, 0.0, 3.0]).unwrap();
        let off = misfit(stands, &[], space(145.0, 50.0)).unwrap();
        assert!(off.too_long.is_empty());
        assert_eq!(off.move_mm, Some([-9.0, 0.0, 1.0]));
        assert_eq!(off.out_mm, [[0.0, 9.0], [0.0, 0.0], [1.0, 0.0]]);
    }

    #[test]
    fn the_room_for_a_plug_is_named_when_only_that_is_missing() {
        let plug = Block::Square {
            min_mm: [69.5, -23.5, 0.0],
            max_mm: [84.5, 23.5, 18.5],
        };
        let at = |x: f64| {
            let extent = |block| extent([block], AS_IT_IS, [x, 0.0, 4.0]).unwrap();
            (extent(&battery()), [(ZoneKind::Connector, extent(&plug))])
        };
        let (itself, zones) = at(0.0);
        let off = misfit(itself, &zones, space(160.0, 50.0)).unwrap();
        assert_eq!(off.zone, Some(ZoneKind::Connector));
        // Both fit once it goes back.
        assert_eq!(off.move_mm, Some([-4.5, 0.0, 0.0]));
        let (itself, zones) = at(-4.5);
        assert_eq!(misfit(itself, &zones, space(160.0, 50.0)), None);
        let short = misfit(itself, &zones, space(150.0, 50.0)).unwrap();
        assert_eq!(short.zone, Some(ZoneKind::Connector));
        assert_eq!(short.too_long[0].needs_mm, 154.0);
        // What is too long itself is said of the thing, not of its plug.
        let far = misfit(itself, &zones, space(120.0, 50.0)).unwrap();
        assert_eq!((far.zone, far.too_long[0].needs_mm), (None, 139.0));
        // A thing that also stands too low is no longer for it: the length is
        // still the one with its plug.
        let mut low = itself;
        low[2] = low[2].map(|z| z - 1.0);
        let short = misfit(low, &zones, space(150.0, 50.0)).unwrap();
        assert_eq!(
            (short.zone, short.sticks_out),
            (Some(ZoneKind::Connector), true)
        );
        assert_eq!(short.too_long[0].needs_mm, 154.0);
        // Where only the place is wrong, the thing itself is what stands out.
        let off = misfit(low, &zones, space(160.0, 50.0)).unwrap();
        assert_eq!((off.zone, off.sticks_out), (None, true));
        assert_eq!(off.move_mm, Some([0.0, 0.0, 1.0]));
    }

    #[test]
    fn a_round_thing_is_as_wide_as_it_is_at_any_angle() {
        let motor = Block::Round {
            at_mm: [0.0, 0.0],
            d_mm: 36.0,
            inner_d_mm: None,
            from_mm: 0.0,
            to_mm: 52.0,
        };
        // Its axis along X, and turned about it by 45 degrees.
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let lies = [[0.0, 0.0, 1.0], [s, -s, 0.0], [s, s, 0.0]];
        let reach = extent([&motor], lies, [10.0, 0.0, 0.0]).unwrap();
        for (axis, ends) in [[10.0, 62.0], [-18.0, 18.0], [-18.0, 18.0]]
            .iter()
            .enumerate()
        {
            for (is, should) in reach[axis].iter().zip(ends) {
                assert!((is - should).abs() < 1e-9, "{axis}: {reach:?}");
            }
        }
    }

    fn free(free_mm: [Option<[Option<f64>; 2]>; 3]) -> Free {
        Free {
            of: Of::B,
            axes: AS_IT_IS,
            size_mm: [139.0, 47.0, 18.5],
            free_mm,
        }
    }

    #[test]
    fn what_makes_room_follows_from_what_is_free() {
        let blocked = Some([Some(0.0), Some(0.0)]);
        // Between two walls, on a floor: each wall alone would only push it
        // away, and both together say that it is too long.
        let front = free([Some([None, Some(60.0)]), blocked, blocked]);
        let back = free([Some([Some(60.0), None]), blocked, blocked]);
        assert_eq!(
            remedy(&front),
            Some(Remedy::Move {
                by_mm: [-9.5, 0.0, 0.0]
            })
        );
        assert_eq!(
            remedy(&front.and(&back)),
            Some(Remedy::TooLong {
                needs_mm: 139.0,
                has_mm: 120.0
            })
        );
        // The shortest way out counts: up from a floor it is 1 mm deep in.
        let floor = free([Some([Some(3.0), Some(3.0)]), None, Some([Some(8.25), None])]);
        assert_eq!(
            remedy(&floor),
            Some(Remedy::Move {
                by_mm: [0.0, 0.0, 1.0]
            })
        );
        assert_eq!(remedy(&free([blocked, blocked, blocked])), None);
    }
}
