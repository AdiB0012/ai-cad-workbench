//! Where a part that is too big for its printer is cut (F-803).
//!
//! The part is halved until every piece has a way to lie on the plate: a
//! region that is still too big is cut across the axis that takes the fewest
//! pieces, near where even pieces would meet, and each side is looked at
//! again on its own. This is the greedy form of the search that Luo, Baran,
//! Rusinkiewicz and Matusik describe ("Chopper: Partitioning Models into
//! 3D-Printable Parts", ACM Transactions on Graphics 31(6), 2012), with the
//! goals of theirs that hold for mechanical parts: few pieces, a cut with
//! room for a joint, and no cut through a detail.
//!
//! Between the places a cut could go, the worker's measurements decide
//! ([`Measure`]): a cut leaves both sides in one lump, and then goes clear of
//! holes, bosses and bought parts, through one island, where the part is
//! thick, and near the middle, in that order of weight.

use std::collections::BTreeMap;

use acw_core::pieces::{MOST_CUTS, Side};
use acw_print::{Usable, VolumeVerdict};
use acw_rules::orientation::Axis;
use serde_json::Value;

use crate::error::ToolError;

/// How far apart the places are that are measured, at the least, in mm. A cut
/// at a whole millimetre is easy to read and to move.
const STEP_MM: f64 = 1.0;
/// The most places that one cut is chosen from.
const PLACES: f64 = 48.0;
/// The most pieces one part falls into. The app's own cuts make fewer, since
/// each of them parts one piece in two.
pub const MOST_PIECES: usize = 16;

/// What the places of a cut are compared by, the lowest sum first: each
/// detail the cut goes through or comes near,
const PER_DETAIL: f64 = 1.0;
/// each island beyond the first,
const PER_ISLAND: f64 = 0.5;
/// a cut as far from even pieces as can be,
const UNEVEN: f64 = 0.6;
/// and one with nothing of the largest cut's area.
const THIN: f64 = 0.5;

/// A box, its lower and its upper corner, in mm.
pub type Corners = [[f64; 3]; 2];

/// What a cut at one place would do.
#[derive(Debug, Clone, PartialEq)]
pub struct Station {
    pub at_mm: f64,
    pub area_mm2: f64,
    /// How many separate areas the cut leaves.
    pub islands: usize,
    /// In how many lumps the part falls on each side.
    pub lumps: [usize; 2],
    /// The box round each side.
    pub boxes_mm: [Option<Corners>; 2],
    /// What the cut goes through or comes near.
    pub details: Vec<String>,
}

/// The worker's measurements of the part.
pub trait Measure {
    /// What a cut across `axis` at each of `places` does to what of the part
    /// lies in `region`.
    fn stations(
        &mut self,
        region: &Region,
        axis: Axis,
        places: &[f64],
    ) -> Result<Vec<Station>, ToolError>;
}

/// A cut that was planned, or that the call gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Plane {
    pub id: String,
    pub axis: Axis,
    pub at_mm: f64,
    /// On which sides of which earlier cuts it goes through the part. Empty:
    /// wherever it meets it.
    pub within: BTreeMap<String, Side>,
}

/// What of the part lies between some cuts.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// The cuts that bound it, and on which side of each it lies.
    pub sides: BTreeMap<String, Side>,
    /// Those cuts, along x, y and z.
    pub ends: [[Option<f64>; 2]; 3],
    /// The box round what is in it.
    pub corners: Corners,
}

impl Region {
    /// The whole part.
    pub fn whole(corners: Corners) -> Self {
        Self {
            sides: BTreeMap::new(),
            ends: [[None; 2]; 3],
            corners,
        }
    }

    pub fn size_mm(&self) -> [f64; 3] {
        let [low, high] = self.corners;
        std::array::from_fn(|i| high[i] - low[i])
    }

    /// The region on one side of `plane`, with this box round what is there.
    /// A cut farther out on the same side bounds it no more.
    fn part(&self, plane: &Plane, side: Side, corners: Corners, planes: &[Plane]) -> Self {
        let mut part = self.clone();
        part.corners = corners;
        part.sides.retain(|id, held| {
            let same = planes.iter().any(|p| p.id == *id && p.axis == plane.axis);
            !(same && *held == side)
        });
        part.sides.insert(plane.id.clone(), side);
        let end = match side {
            Side::Before => 1,
            Side::After => 0,
        };
        part.ends[number(plane.axis)][end] = Some(plane.at_mm);
        part
    }
}

pub fn number(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    }
}

/// The cuts, and the regions they leave, in order along them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub planes: Vec<Plane>,
    pub regions: Vec<Region>,
}

/// Why there is no plan.
#[derive(Debug, Clone, PartialEq)]
pub enum NoPlan {
    /// Every cut there is leaves something loose, or none goes through.
    NoCut,
    TooMany,
    Failed(ToolError),
}

impl From<ToolError> for NoPlan {
    fn from(err: ToolError) -> Self {
        Self::Failed(err)
    }
}

/// Whether a box has a way to lie on the plate: with any of its sides down.
pub fn fits(usable: &Usable, [x, y, z]: [f64; 3]) -> bool {
    [[x, y, z], [y, z, x], [z, x, y]]
        .into_iter()
        .any(|size| usable.fit(size).verdict == VolumeVerdict::Fits)
}

/// Cuts the part in `corners` until every piece fits `usable` with `room_mm`
/// to spare along the axis it was cut across, which the ends of its joints
/// take. The ids of the cuts are `c1`, `c2` and so on.
pub fn plan(
    measure: &mut dyn Measure,
    usable: &Usable,
    corners: Corners,
    room_mm: f64,
) -> Result<Plan, NoPlan> {
    let mut plan = Plan::default();
    let mut open = vec![Region::whole(corners)];
    while let Some(region) = open.pop() {
        if fits(usable, roomy(&region, room_mm)) {
            plan.regions.push(region);
            continue;
        }
        if plan.planes.len() >= MOST_CUTS {
            return Err(NoPlan::TooMany);
        }
        let id = format!("c{}", plan.planes.len() + 1);
        let (plane, before, after) =
            cut(measure, usable, &region, room_mm, &id, &plan.planes)?.ok_or(NoPlan::NoCut)?;
        plan.planes.push(plane);
        // The one before the cut comes next, so the pieces are in order.
        open.push(after);
        open.push(before);
    }
    Ok(plan)
}

/// The size of a region with the room its joints take. A side that no cut
/// bounds has none.
fn roomy(region: &Region, room_mm: f64) -> [f64; 3] {
    let mut size = region.size_mm();
    for (size, ends) in size.iter_mut().zip(region.ends) {
        if ends.iter().any(Option::is_some) {
            *size += room_mm;
        }
    }
    size
}

/// The best cut of a region that is too big, with what lies on each side.
fn cut(
    measure: &mut dyn Measure,
    usable: &Usable,
    region: &Region,
    room_mm: f64,
    id: &str,
    planes: &[Plane],
) -> Result<Option<(Plane, Region, Region)>, NoPlan> {
    // More pieces than it takes give a cut more places to go.
    for more in 0..3 {
        for way in ways(usable, region, room_mm) {
            let (axis, longest) = (way.axis, way.longest);
            let i = number(axis);
            let (low, high) = (region.corners[0][i], region.corners[1][i]);
            let count = way.count + more;
            let even = low + (high - low) / count as f64;
            let from = (high - (count - 1) as f64 * longest).max(low);
            let to = (low + longest).min(high);
            if to < from {
                continue;
            }
            let places = places(from, to, even);
            let stations = measure.stations(region, axis, &places)?;
            let Some(best) = best(&stations, even, (to - from).max(STEP_MM), way.thin) else {
                continue;
            };
            let plane = Plane {
                id: id.to_string(),
                axis,
                at_mm: best.at_mm,
                within: region.sides.clone(),
            };
            let [Some(before), Some(after)] = best.boxes_mm else {
                continue;
            };
            let before = region.part(&plane, Side::Before, before, planes);
            let after = region.part(&plane, Side::After, after, planes);
            return Ok(Some((plane, before, after)));
        }
    }
    Ok(None)
}

/// A way to cut a region.
struct Along {
    axis: Axis,
    /// How many pieces it takes when nothing else is cut.
    count: usize,
    /// How long one may be.
    longest: f64,
    /// What a thin cut costs.
    thin: f64,
}

/// The axes a region can be cut across, the best first. An axis along which
/// no length fits, since the region is too big the other ways as well, comes
/// later, with pieces as long as the plate. One along which the region is
/// short comes last: a cut there makes nothing shorter, but it takes the legs
/// of a U apart, whose tips would fall loose in a cut across them. That one
/// goes where the least holds the two together.
fn ways(usable: &Usable, region: &Region, room_mm: f64) -> Vec<Along> {
    let size = region.size_mm();
    let plate = usable.limits_mm().into_iter().fold(0.0, f64::max);
    let mut ways: Vec<(u8, f64, Along)> = [Axis::X, Axis::Y, Axis::Z]
        .into_iter()
        .filter_map(|axis| {
            let i = number(axis);
            let mut others = roomy(region, room_mm);
            // The longest piece that fits, by halving: whether one fits
            // only gets worse as it grows.
            let (mut fits_mm, mut too_long) = (0.0, plate + 1.0);
            for _ in 0..40 {
                let middle = f64::midpoint(fits_mm, too_long);
                others[i] = middle;
                if fits(usable, others) {
                    fits_mm = middle;
                } else {
                    too_long = middle;
                }
            }
            let alone = fits_mm > room_mm + STEP_MM;
            let longest = if alone { fits_mm } else { plate } - room_mm;
            if longest <= STEP_MM || size[i] <= 2.0 * STEP_MM {
                return None;
            }
            let count = (size[i] / longest - 1e-9).ceil().max(1.0) as usize;
            let rank = match (count > 1, alone) {
                (true, true) => 0,
                (true, false) => 1,
                (false, _) => 2,
            };
            let way = Along {
                axis,
                count: count.max(2),
                longest: longest.min(size[i]),
                thin: if rank == 2 { 0.0 } else { THIN },
            };
            Some((rank, size[i], way))
        })
        .collect();
    ways.sort_by(|a, b| {
        (a.0, a.2.count)
            .cmp(&(b.0, b.2.count))
            .then(b.1.total_cmp(&a.1))
            .then(a.2.axis.cmp(&b.2.axis))
    });
    ways.into_iter().map(|(_, _, way)| way).collect()
}

/// The places between `from` and `to` that are measured: every millimetre, or
/// fewer in a wide window, and where even pieces meet.
fn places(from: f64, to: f64, even: f64) -> Vec<f64> {
    let step = ((to - from) / PLACES).max(STEP_MM).ceil();
    let first = (from / step).ceil();
    let count = ((to / step).floor() - first).max(0.0) as usize;
    let mut places: Vec<f64> = (0..=count).map(|i| (first + i as f64) * step).collect();
    // To the hundredth, so the file holds a length that can be read.
    places.push((even * 100.0).round() / 100.0);
    places.retain(|at| (from..=to).contains(at));
    if places.is_empty() {
        places.push(f64::midpoint(from, to));
    }
    places.sort_by(f64::total_cmp);
    places.dedup();
    places
}

/// The place that costs least, of those that leave nothing loose.
fn best(stations: &[Station], even: f64, window: f64, thin: f64) -> Option<&Station> {
    let sound = |s: &&Station| s.islands > 0 && s.lumps == [1, 1];
    let widest = stations.iter().filter(sound).map(|s| s.area_mm2);
    let widest = widest.fold(0.0, f64::max).max(f64::MIN_POSITIVE);
    let costs = |s: &Station| {
        PER_DETAIL * s.details.len() as f64
            + PER_ISLAND * (s.islands - 1) as f64
            + UNEVEN * ((s.at_mm - even).abs() / window).min(1.0)
            + thin * (1.0 - s.area_mm2 / widest)
    };
    stations.iter().filter(sound).min_by(|a, b| {
        let near = |s: &Station| (s.at_mm - even).abs();
        costs(a)
            .total_cmp(&costs(b))
            .then(near(a).total_cmp(&near(b)))
    })
}

/// What is wrong with a cut the call gave, by its number.
#[derive(Debug, Clone, PartialEq)]
pub enum BadCut {
    /// It meets nothing of the part where it should go.
    Misses(usize),
    /// It leaves a piece in this many parts.
    Loose(usize, usize),
    TooMany,
    Failed(ToolError),
}

impl From<ToolError> for BadCut {
    fn from(err: ToolError) -> Self {
        Self::Failed(err)
    }
}

/// The regions that the cuts of a call leave, each cut going through every
/// region it may and meets.
pub fn given(
    measure: &mut dyn Measure,
    corners: Corners,
    planes: Vec<Plane>,
) -> Result<Plan, BadCut> {
    let mut regions = vec![Region::whole(corners)];
    for (n, plane) in planes.iter().enumerate() {
        let mut next = Vec::new();
        let mut met = false;
        for region in regions {
            let i = number(plane.axis);
            let meets = plane.at_mm > region.corners[0][i] && plane.at_mm < region.corners[1][i];
            let may = plane
                .within
                .iter()
                .all(|(id, side)| region.sides.get(id) == Some(side));
            if !(meets && may) {
                next.push(region);
                continue;
            }
            let stations = measure.stations(&region, plane.axis, &[plane.at_mm])?;
            let Some(station) = stations.into_iter().next().filter(|s| s.islands > 0) else {
                next.push(region);
                continue;
            };
            let loose = station.lumps[0].max(station.lumps[1]);
            if loose > 1 {
                return Err(BadCut::Loose(n, loose));
            }
            let [Some(before), Some(after)] = station.boxes_mm else {
                next.push(region);
                continue;
            };
            met = true;
            next.push(region.part(plane, Side::Before, before, &planes));
            next.push(region.part(plane, Side::After, after, &planes));
        }
        if !met {
            return Err(BadCut::Misses(n));
        }
        regions = next;
        if regions.len() > MOST_PIECES {
            return Err(BadCut::TooMany);
        }
    }
    Ok(Plan { planes, regions })
}

/// The pairs of regions that meet at a cut, by their places in `regions`: the
/// one before the cut, then the one after it. Two that lie on two sides of
/// another cut as well meet along an edge at the most, and so do two whose
/// boxes are not beside each other.
pub fn meetings(plan: &Plan) -> Vec<(usize, usize, String)> {
    let mut found = Vec::new();
    for plane in &plan.planes {
        for (i, before) in plan.regions.iter().enumerate() {
            for (j, after) in plan.regions.iter().enumerate() {
                let apart = |id: &String, side: &Side| {
                    after.sides.get(id).is_some_and(|other| other != side)
                };
                let across = before.sides.get(&plane.id) == Some(&Side::Before)
                    && after.sides.get(&plane.id) == Some(&Side::After);
                let elsewhere = before
                    .sides
                    .iter()
                    .any(|(id, side)| *id != plane.id && apart(id, side));
                let beside = (0..3).filter(|&k| k != number(plane.axis)).all(|k| {
                    let [ours, theirs] = [&before.corners, &after.corners];
                    ours[1][k].min(theirs[1][k]) - ours[0][k].max(theirs[0][k]) > STEP_MM
                });
                if across && beside && !elsewhere {
                    found.push((i, j, plane.id.clone()));
                }
            }
        }
    }
    found
}

/// The worker's answer to `cuts`: the box round the region, and each place.
pub fn read(answer: &Value) -> Option<(Option<Corners>, Vec<Station>)> {
    let answer = answer.get("cuts")?;
    let point = |value: &Value| -> Option<[f64; 3]> {
        let list = value.as_array()?;
        let [x, y, z] = list.as_slice() else {
            return None;
        };
        Some([x.as_f64()?, y.as_f64()?, z.as_f64()?])
    };
    // None where there is nothing, and no answer where it does not read.
    let corners = |value: &Value| -> Option<Option<Corners>> {
        if value.is_null() {
            return Some(None);
        }
        let list = value.as_array()?;
        let [low, high] = list.as_slice() else {
            return None;
        };
        Some(Some([point(low)?, point(high)?]))
    };
    let count = |value: &Value| usize::try_from(value.as_u64()?).ok();
    let station = |value: &Value| -> Option<Station> {
        let boxes = value.get("boxes_mm")?.as_array()?;
        let lumps = value.get("lumps")?.as_array()?;
        let ([before, after], [first, second]) = (boxes.as_slice(), lumps.as_slice()) else {
            return None;
        };
        let details = value.get("details")?.as_array()?.iter();
        Some(Station {
            at_mm: value.get("at_mm")?.as_f64()?,
            area_mm2: value.get("area_mm2")?.as_f64()?,
            islands: count(value.get("islands")?)?,
            lumps: [count(first)?, count(second)?],
            boxes_mm: [corners(before)?, corners(after)?],
            details: details
                .map(|d| d.as_str().map(str::to_string))
                .collect::<Option<_>>()?,
        })
    };
    let stations = answer.get("cuts")?.as_array()?.iter().map(station);
    Some((
        corners(answer.get("box_mm")?)?,
        stations.collect::<Option<_>>()?,
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    /// A part made of boxes, some of which are only details.
    struct Boxes {
        solid: Vec<Corners>,
        details: Vec<(&'static str, Corners)>,
        asked: usize,
    }

    fn boxes(solid: &[Corners]) -> Boxes {
        Boxes {
            solid: solid.to_vec(),
            details: Vec::new(),
            asked: 0,
        }
    }

    fn clipped(one: &Corners, ends: &[[Option<f64>; 2]; 3]) -> Option<Corners> {
        let low: [f64; 3] =
            std::array::from_fn(|i| ends[i][0].map_or(one[0][i], |e| e.max(one[0][i])));
        let high: [f64; 3] =
            std::array::from_fn(|i| ends[i][1].map_or(one[1][i], |e| e.min(one[1][i])));
        (0..3)
            .all(|i| high[i] - low[i] > 1e-9)
            .then_some([low, high])
    }

    fn round(list: &[Corners]) -> Option<Corners> {
        let first = *list.first()?;
        Some(list.iter().fold(first, |[low, high], [a, b]| {
            [
                std::array::from_fn(|i| low[i].min(a[i])),
                std::array::from_fn(|i| high[i].max(b[i])),
            ]
        }))
    }

    /// How many lumps boxes that touch make.
    fn lumps(list: &[Corners]) -> usize {
        let mut of: Vec<usize> = (0..list.len()).collect();
        for i in 0..list.len() {
            for j in 0..i {
                let touch = (0..3).all(|k| {
                    list[i][0][k] <= list[j][1][k] + 1e-9 && list[j][0][k] <= list[i][1][k] + 1e-9
                });
                if touch {
                    let (from, to) = (of[i], of[j]);
                    of.iter_mut().filter(|o| **o == from).for_each(|o| *o = to);
                }
            }
        }
        of.sort_unstable();
        of.dedup();
        of.len()
    }

    impl Measure for Boxes {
        fn stations(
            &mut self,
            region: &Region,
            axis: Axis,
            places: &[f64],
        ) -> Result<Vec<Station>, ToolError> {
            self.asked += places.len();
            let i = number(axis);
            let here: Vec<Corners> = self
                .solid
                .iter()
                .filter_map(|b| clipped(b, &region.ends))
                .collect();
            Ok(places
                .iter()
                .map(|&at_mm| {
                    let side = |end: usize| -> Vec<Corners> {
                        let mut ends = [[None; 2]; 3];
                        ends[i][end] = Some(at_mm);
                        here.iter().filter_map(|b| clipped(b, &ends)).collect()
                    };
                    let through: Vec<&Corners> = here
                        .iter()
                        .filter(|b| b[0][i] < at_mm && at_mm < b[1][i])
                        .collect();
                    let area = |b: &Corners| {
                        let [u, v] = [(i + 1) % 3, (i + 2) % 3];
                        (b[1][u] - b[0][u]) * (b[1][v] - b[0][v])
                    };
                    let (before, after) = (side(1), side(0));
                    Station {
                        at_mm,
                        area_mm2: through.iter().map(|b| area(b)).sum(),
                        islands: through.len(),
                        lumps: [lumps(&before), lumps(&after)],
                        boxes_mm: [round(&before), round(&after)],
                        details: self
                            .details
                            .iter()
                            .filter(|(_, b)| b[0][i] - 3.0 < at_mm && at_mm < b[1][i] + 3.0)
                            .map(|(name, _)| (*name).to_string())
                            .collect(),
                    }
                })
                .collect())
        }
    }

    fn plate() -> Usable {
        let printer = acw_print::builtin_profile("bambu-lab-p1s");
        printer.unwrap().unwrap().usable
    }

    fn planned(part: &mut Boxes) -> Plan {
        let corners = round(&part.solid).unwrap();
        plan(part, &plate(), corners, 0.0).unwrap()
    }

    fn at(plan: &Plan) -> Vec<(Axis, f64)> {
        plan.planes.iter().map(|p| (p.axis, p.at_mm)).collect()
    }

    #[test]
    fn a_long_plate_is_cut_in_the_middle() {
        let mut part = boxes(&[[[0.0, 0.0, 0.0], [486.0, 180.0, 6.0]]]);
        let plan = planned(&mut part);
        assert_eq!(at(&plan), [(Axis::X, 243.0)]);
        assert_eq!(plan.regions.len(), 2);
        let usable = plate();
        assert!(plan.regions.iter().all(|r| fits(&usable, r.size_mm())));
        assert_eq!(plan.regions[0].sides["c1"], Side::Before);
        assert_eq!(meetings(&plan), [(0, 1, "c1".to_string())]);
    }

    #[test]
    fn a_part_that_fits_standing_is_not_cut() {
        // 256 mm high, and flat it is 200 mm wide.
        let mut part = boxes(&[[[0.0, 0.0, 0.0], [250.0, 200.0, 6.0]]]);
        assert_eq!(planned(&mut part).planes, []);
    }

    #[test]
    fn a_cut_goes_round_a_hole() {
        let mut part = boxes(&[[[0.0, 0.0, 0.0], [486.0, 180.0, 6.0]]]);
        part.details
            .push(("seat[a]", [[238.0, 80.0, 0.0], [248.0, 90.0, 6.0]]));
        let plan = planned(&mut part);
        let [(Axis::X, cut)] = at(&plan)[..] else {
            panic!("{plan:?}")
        };
        assert!(cut <= 235.0 || cut >= 251.0, "{cut}");
        assert!((230.0..=256.0).contains(&cut), "{cut}");
    }

    #[test]
    fn what_is_too_long_twice_over_is_cut_in_even_pieces() {
        let mut part = boxes(&[[[-350.0, 0.0, 0.0], [350.0, 100.0, 6.0]]]);
        let plan = planned(&mut part);
        assert_eq!(plan.regions.len(), 3);
        let lengths: Vec<f64> = plan.regions.iter().map(|r| r.size_mm()[0]).collect();
        assert!(
            lengths.iter().all(|l| (230.0..=240.0).contains(l)),
            "{lengths:?}"
        );
        let pairs: Vec<(usize, usize)> = meetings(&plan).iter().map(|m| (m.0, m.1)).collect();
        assert_eq!(pairs, [(0, 1), (1, 2)]);
    }

    #[test]
    fn a_part_takes_as_many_cuts_as_its_file_holds() {
        let long = |length: f64| {
            let mut part = boxes(&[[[0.0, 0.0, 0.0], [length, 100.0, 6.0]]]);
            let corners = round(&part.solid).unwrap();
            plan(&mut part, &plate(), corners, 0.0)
        };
        let most = 250.0 * (MOST_CUTS + 1) as f64;
        assert_eq!(long(most).unwrap().planes.len(), MOST_CUTS);
        assert_eq!(long(most + 250.0), Err(NoPlan::TooMany));
    }

    #[test]
    fn a_wide_wing_is_cut_and_the_narrow_tail_behind_it_is_not() {
        // The wing at the front is 460 mm wide, the tail 60 mm.
        let mut part = boxes(&[
            [[0.0, -230.0, 0.0], [60.0, 230.0, 6.0]],
            [[60.0, -30.0, 0.0], [420.0, 30.0, 6.0]],
        ]);
        let plan = planned(&mut part);
        let usable = plate();
        assert!(plan.regions.iter().all(|r| fits(&usable, r.size_mm())));
        assert!(plan.regions.len() <= 4, "{:?}", at(&plan));
        // No region is a sliver of the tail cut lengthwise.
        for region in &plan.regions {
            let [x, y, _] = region.size_mm();
            assert!(x.min(y) > 25.0, "{:?}", region.size_mm());
        }
    }

    #[test]
    fn a_square_too_big_both_ways_falls_into_four_that_meet() {
        let mut part = boxes(&[[[0.0, 0.0, 0.0], [400.0, 400.0, 300.0]]]);
        let plan = planned(&mut part);
        let usable = plate();
        assert!(plan.regions.iter().all(|r| fits(&usable, r.size_mm())));
        assert_eq!(plan.regions.len(), 8);
        assert_eq!(meetings(&plan).len(), 12);
    }

    #[test]
    fn a_cut_through_two_legs_that_leaves_them_loose_is_none() {
        // A U: cut across its legs, the tips hang together with nothing.
        let u = [
            [[0.0, 0.0, 0.0], [20.0, 200.0, 6.0]],
            [[20.0, 0.0, 0.0], [400.0, 20.0, 6.0]],
            [[20.0, 180.0, 0.0], [400.0, 200.0, 6.0]],
        ];
        let mut part = boxes(&u);
        let corners = round(&part.solid).unwrap();
        let plane = Plane {
            id: "c1".into(),
            axis: Axis::X,
            at_mm: 200.0,
            within: BTreeMap::new(),
        };
        assert_eq!(
            given(&mut part, corners, vec![plane]),
            Err(BadCut::Loose(0, 2))
        );
        // The app cuts it lengthwise first, so both legs hold on to something.
        let plan = planned(&mut part);
        assert_eq!(plan.planes[0].axis, Axis::Y);
        let usable = plate();
        assert!(plan.regions.iter().all(|r| fits(&usable, r.size_mm())));
    }

    #[test]
    fn room_for_the_joints_makes_the_pieces_shorter() {
        let mut part = boxes(&[[[0.0, 0.0, 0.0], [500.0, 100.0, 6.0]]]);
        let corners = round(&part.solid).unwrap();
        let tight = plan(&mut part, &plate(), corners, 0.0).unwrap();
        let roomy = plan(&mut part, &plate(), corners, 15.0).unwrap();
        assert_eq!((tight.regions.len(), roomy.regions.len()), (2, 3));
    }

    #[test]
    fn a_cut_of_the_call_goes_through_what_it_meets_and_no_more() {
        let mut part = boxes(&[[[0.0, 0.0, 0.0], [400.0, 400.0, 6.0]]]);
        let corners = round(&part.solid).unwrap();
        let plane = |id: &str, axis, at_mm, within: &[(&str, Side)]| Plane {
            id: id.into(),
            axis,
            at_mm,
            within: within.iter().map(|(c, s)| (c.to_string(), *s)).collect(),
        };
        let all = given(
            &mut part,
            corners,
            vec![
                plane("a", Axis::X, 200.0, &[]),
                plane("b", Axis::Y, 200.0, &[]),
            ],
        )
        .unwrap();
        assert_eq!((all.regions.len(), meetings(&all).len()), (4, 4));
        let one = given(
            &mut part,
            corners,
            vec![
                plane("a", Axis::X, 200.0, &[]),
                plane("b", Axis::Y, 200.0, &[("a", Side::After)]),
            ],
        )
        .unwrap();
        assert_eq!((one.regions.len(), meetings(&one).len()), (3, 3));
        let beside = given(&mut part, corners, vec![plane("a", Axis::Z, 90.0, &[])]);
        assert_eq!(beside, Err(BadCut::Misses(0)));
    }

    #[test]
    fn a_cut_farther_in_bounds_a_region_in_place_of_the_one_farther_out() {
        let mut part = boxes(&[[[0.0, 0.0, 0.0], [600.0, 100.0, 6.0]]]);
        let corners = round(&part.solid).unwrap();
        let plane = |id: &str, at_mm| Plane {
            id: id.into(),
            axis: Axis::X,
            at_mm,
            within: BTreeMap::new(),
        };
        let plan = given(
            &mut part,
            corners,
            vec![plane("a", 400.0), plane("b", 200.0)],
        )
        .unwrap();
        let sides: Vec<Vec<&str>> = plan
            .regions
            .iter()
            .map(|r| r.sides.keys().map(String::as_str).collect())
            .collect();
        assert_eq!(sides, [vec!["b"], vec!["a", "b"], vec!["a"]]);
        assert_eq!(meetings(&plan).len(), 2);
    }
}
