//! How a part lies on the plate, and the ways it could (F-506).
//!
//! The worker describes a part that lies otherwise than modeled in its
//! rebuild result: which way is up and the box of the turned part, or why
//! the part cannot lie on the face it was laid on. [`Lying`] is what every
//! check of the fit and every placement on the plate reads: its box, and for a
//! long part how far it reaches each way round.
//!
//! For the ways to lay a part down, the worker measures and
//! [`acw_rules::orientation`] scores (AD-04). [`scored`] puts them in
//! order: first those that print at all, that is, those that fit the
//! target's usable volume, and among them those that hold on the plate by
//! themselves; then the higher score. Between equals the part stays as modeled,
//! then the lower one comes first, then the first by name, so the same part
//! gives the same order (NF-09).

use std::cmp::Ordering;
use std::fmt;

use acw_print::{Outline, Target, Usable, VolumeFit, VolumeVerdict};
use acw_rules::orientation::{Axis, Laid, Up, Whole, points};
use acw_rules::printability::Printability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Error, LENGTH_SLACK_MM, Limits, part_box, part_corners, point};

/// Two directions closer than this, in each part, are the same way up.
const SAME_WAY: f64 = 1e-6;

/// How many points of the score one way needs over another to be called
/// better. A smaller difference is no reason to turn a part over.
pub const BETTER_BY: f64 = 1.0;

/// Why a part cannot lie on the face it was laid on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lost {
    /// The face's name.
    pub face: String,
    /// The worker's reason, in English, such as `it is not flat`.
    pub why: String,
}

impl fmt::Display for Lost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the part cannot lie on {}: {}", self.face, self.why)
    }
}

/// Why the part of the rebuild result `rebuilt` cannot lie as it was laid,
/// or `None` when it can.
pub fn lost(rebuilt: &Value) -> Option<Lost> {
    let lost = rebuilt.get("orientation")?.get("lost")?;
    let text = |key: &str| lost.get(key).and_then(Value::as_str);
    Some(Lost {
        face: text("reference").unwrap_or("its face").to_string(),
        why: text("message").unwrap_or("it is gone").to_string(),
    })
}

/// The size along X, Y and Z of the box around the part of the rebuild
/// result `rebuilt` as it prints: X and Y on the plate, Z up.
pub fn print_size(rebuilt: &Value) -> Result<[f64; 3], Error> {
    if let Some(lost) = lost(rebuilt) {
        return Err(Error::Lost(lost));
    }
    let modeled = part_box(rebuilt)?.ok_or(Error::NoBody)?;
    let Some(orientation) = rebuilt.get("orientation") else {
        return Ok(modeled);
    };
    orientation
        .get("bbox_mm")
        .and_then(|b| b.get("size"))
        .and_then(point)
        .filter(|size| size.iter().all(|side| *side >= 0.0))
        .ok_or_else(|| Error::Rebuilt("gives the part as it lies no bbox_mm size".into()))
}

/// The axis of the model the part of the rebuild result `rebuilt` is longest
/// along, which is how a part nobody named the main load of is taken to be
/// loaded. The first one of two that are as long.
pub fn longest(rebuilt: &Value) -> Result<Axis, Error> {
    let size = part_box(rebuilt)?.ok_or(Error::NoBody)?;
    let mut long = Axis::X;
    let mut most = size[0];
    for (axis, mm) in [(Axis::Y, size[1]), (Axis::Z, size[2])] {
        if mm > most + LENGTH_SLACK_MM {
            (long, most) = (axis, mm);
        }
    }
    Ok(long)
}

/// A part as it prints: which way it is turned, and the box around it then.
#[derive(Debug, Clone, PartialEq)]
pub struct Lying {
    /// The direction of the model that points up, a unit vector.
    pub up: [f64; 3],
    /// The corners of the box around the turned part, before it is moved
    /// onto a plate.
    pub min_mm: [f64; 3],
    pub max_mm: [f64; 3],
    /// How far the turned part reaches from the origin in each whole degree
    /// along the plate ([`Outline::reaching`]). Empty where the worker could
    /// not measure it.
    pub reach_mm: Vec<f64>,
}

impl Lying {
    /// How the part of the rebuild result `rebuilt` lies as it prints.
    pub fn of(rebuilt: &Value) -> Result<Self, Error> {
        let up = up(rebuilt)?;
        part_box(rebuilt)?.ok_or(Error::NoBody)?;
        let (min_mm, max_mm) = match rebuilt.get("orientation") {
            None => part_corners(rebuilt)?.ok_or(Error::NoBody)?,
            Some(orientation) => {
                let corner = |key: &str| {
                    let corner = orientation.get("bbox_mm").and_then(|b| b.get(key));
                    corner.and_then(point).ok_or_else(|| {
                        Error::Rebuilt(format!("gives the part as it lies no bbox_mm {key}"))
                    })
                };
                (corner("min")?, corner("max")?)
            }
        };
        let reach = rebuilt.get("reach_mm").and_then(Value::as_array);
        let reach_mm: Option<Vec<f64>> = reach.map_or_else(
            || Some(Vec::new()),
            |reach| reach.iter().map(Value::as_f64).collect(),
        );
        Ok(Self {
            up,
            min_mm,
            max_mm,
            // Without it, the box says what there is to say.
            reach_mm: reach_mm.unwrap_or_default(),
        })
    }

    /// The part from above, for its place on a plate (F-802).
    pub fn outline(&self) -> Outline {
        let flat = |[x, y, _]: [f64; 3]| [x, y];
        Outline::of_box(flat(self.min_mm), flat(self.max_mm)).reaching(&self.reach_mm)
    }

    /// How the part sits in the volume `usable` of its printer, turned about Z
    /// where it fits no other way (F-802).
    pub fn fit(&self, usable: &Usable) -> VolumeFit {
        usable.fit_turned(&self.outline(), self.size_mm()[2])
    }

    /// The box's size along X, Y and Z.
    pub fn size_mm(&self) -> [f64; 3] {
        std::array::from_fn(|i| self.max_mm[i] - self.min_mm[i])
    }
}

/// The direction of the model that points up as the part prints.
fn up(rebuilt: &Value) -> Result<[f64; 3], Error> {
    if let Some(lost) = lost(rebuilt) {
        return Err(Error::Lost(lost));
    }
    match rebuilt.get("orientation") {
        None => Ok([0.0, 0.0, 1.0]),
        Some(orientation) => orientation
            .get("up")
            .and_then(point)
            .ok_or_else(|| Error::Rebuilt("gives the part as it lies no up".into())),
    }
}

/// One way to lay a part on the plate, with how it scores.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Way {
    /// The flat face that lies on the plate. Lay the part down this way
    /// with it; without it, with `up`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<String>,
    /// The direction of the model that points up, when it is along an
    /// axis: +X, -X, +Y, -Y, +Z or -Z. +Z is the part as modeled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<String>,
    /// 0 to 100, the weighted sum of the four points below. Less for a way
    /// that does not hold, the taller it stands.
    pub score: f64,
    /// 0 to 100: how little support it needs.
    pub support_score: f64,
    /// 0 to 100: how well the layers run along the main load.
    pub strength_score: f64,
    /// 0 to 100: how much of the surface comes out smooth.
    pub surface_score: f64,
    /// 0 to 100: how well it holds on to the plate.
    pub bed_score: f64,
    /// The steepest overhang, in degrees from the vertical.
    pub overhang_deg: f64,
    pub support_mm3: f64,
    /// What lies flat on the plate.
    pub contact_mm2: f64,
    /// Whether it stays on the plate by itself: false with nothing flat on
    /// it, and when it stands too tall on too small a foot.
    pub holds: bool,
    /// The part's box as it prints: X and Y on the plate, Z up.
    pub size_mm: [f64; 3],
    /// Whether it fits the target's usable volume.
    pub fits: bool,
    /// Whether the part lies this way now.
    pub chosen: bool,
}

impl Way {
    /// Whether this is the part as modeled.
    pub fn as_modeled(&self) -> bool {
        self.up.as_deref() == Some(Up::PlusZ.name())
    }

    /// Whether the part prints this way: it fits the printer and holds on
    /// the plate.
    pub fn prints(&self) -> bool {
        self.trouble() == 0
    }

    /// 0 for a way that prints, more for one that does not: one that does
    /// not hold on the plate, and one that does not fit the printer.
    fn trouble(&self) -> u8 {
        match (self.fits, self.holds) {
            (true, true) => 0,
            (true, false) => 1,
            (false, _) => 2,
        }
    }

    /// Whether this is the same way as `other`, of the same part.
    pub fn same(&self, other: &Self) -> bool {
        (&self.face, &self.up) == (&other.face, &other.up)
    }

    /// Whether a part is worth turning from `other` to this way: this one
    /// prints and `other` does not, or it scores [`BETTER_BY`] higher.
    pub fn beats(&self, other: &Self) -> bool {
        match self.trouble().cmp(&other.trouble()) {
            Ordering::Less => true,
            Ordering::Equal => self.score - other.score >= BETTER_BY,
            Ordering::Greater => false,
        }
    }

    /// Which of two ways comes first.
    fn order(&self, other: &Self) -> Ordering {
        self.trouble()
            .cmp(&other.trouble())
            .then(other.score.total_cmp(&self.score))
            .then(other.as_modeled().cmp(&self.as_modeled()))
            .then(self.size_mm[2].total_cmp(&other.size_mm[2]))
            .then_with(|| (&self.up, &self.face).cmp(&(&other.up, &other.face)))
    }
}

/// Whether the part, of which `ways` are the ways to lay it down, prints as
/// well turned over, with its top on the plate: it holds there, fits the
/// printer and hangs over no more than as it lies now. Only a part that lies
/// along an axis can say so.
pub fn turns_over(ways: &[Way]) -> bool {
    let now = ways.iter().find(|way| way.chosen && way.up.is_some());
    let over = now.and_then(|now| {
        let up = now.up.as_deref()?;
        let over = match up.strip_prefix('+') {
            Some(axis) => format!("-{axis}"),
            None => format!("+{}", up.strip_prefix('-')?),
        };
        ways.iter()
            .find(|way| way.up.as_deref() == Some(over.as_str()))
    });
    match (now, over) {
        (Some(now), Some(over)) => {
            over.prints() && over.support_mm3 <= now.support_mm3 + MORE_SUPPORT_MM3
        }
        _ => false,
    }
}

/// How much more support than now a part turned over may need and still print
/// as well, in mm^3: what the measures of two ways may differ by.
const MORE_SUPPORT_MM3: f64 = 1.0;

/// What the worker measured of one way.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct MeasuredWay {
    up: [f64; 3],
    #[serde(default)]
    axis: Option<String>,
    #[serde(default)]
    face: Option<String>,
    size_mm: [f64; 3],
    /// As [`Lying::reach_mm`], of a way that is long enough for it to count.
    #[serde(default)]
    reach_mm: Vec<f64>,
    contact_mm2: f64,
    foot_mm: f64,
    overhang_deg: f64,
    support_mm3: f64,
    rough_share: f64,
}

impl MeasuredWay {
    /// The part from above as it would lie this way. The worker gives the size
    /// of its box alone, and how far it reaches either way says where that is.
    fn outline(&self) -> Outline {
        let reach = |deg: usize| self.reach_mm.get(deg).copied().unwrap_or(0.0);
        let middle = [0, 90].map(|deg| (reach(deg) - reach(deg + 180)) / 2.0);
        let side = |sign: f64| [0, 1].map(|i| middle[i] + sign * self.size_mm[i] / 2.0);
        Outline::of_box(side(-1.0), side(1.0)).reaching(&self.reach_mm)
    }
}

/// The worker's answer: every way it measured, and the part itself. It
/// holds for the part however it lies now, and for every target with the
/// same limits, so the gate keeps it by the part's version and [`request`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Ways {
    orientations: Vec<MeasuredWay>,
    volume_mm3: f64,
    size_mm: [f64; 3],
}

impl Ways {
    /// Whether the way the part of `rebuilt` lies in now is among these. One
    /// that cannot lie as it was laid lies in none.
    pub fn hold(&self, rebuilt: &Value) -> bool {
        up(rebuilt).is_ok_and(|now| self.orientations.iter().any(|way| same_way(now, way.up)))
    }

    /// These ways and those of `more`, of the same part.
    #[must_use]
    pub fn with(mut self, more: Self) -> Self {
        self.orientations.extend(more.orientations);
        self
    }
}

fn same_way(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < SAME_WAY)
}

/// The worker's `query` for the ways to lay a part down: the axes and the
/// largest flat faces, or with `face` the one way that lays the part on it.
/// `limits` say what prints without support, as the checks take them, so a
/// small hole or a short bridge costs a way nothing.
pub fn request(limits: &Limits, face: Option<&str>) -> Value {
    let mut query = Value::Object(limits.unsupported());
    query["what"] = json!("orientations");
    if let Some(face) = face {
        query["face"] = json!(face);
    }
    query
}

/// The worker's answer to [`request`].
pub fn read(answer: &Value) -> Result<Ways, Error> {
    let ways = Ways::deserialize(answer)
        .map_err(|err| Error::Answer(format!("does not give the ways to lay the part: {err}")))?;
    let sound = |way: &MeasuredWay| {
        let up = way.up.iter().map(|c| c * c).sum::<f64>();
        (up - 1.0).abs() < SAME_WAY
            && [
                way.contact_mm2,
                way.foot_mm,
                way.overhang_deg,
                way.support_mm3,
                way.rough_share,
            ]
            .iter()
            .chain(&way.size_mm)
            .all(|n| n.is_finite() && *n >= 0.0)
    };
    if ways.orientations.is_empty() || !ways.orientations.iter().all(sound) {
        return Err(Error::Answer(
            "gives a way to lay the part that has no measure".into(),
        ));
    }
    Ok(ways)
}

/// `ways` scored for a part made for `target` and mainly loaded along
/// `load`, the best first. `rebuilt` says which of them the part lies in
/// now; none is marked when it cannot lie as it was laid.
pub fn scored(
    ways: &Ways,
    rebuilt: &Value,
    target: &Target,
    load: Option<Axis>,
    rules: &Printability,
) -> Vec<Way> {
    let now = Lying::of(rebuilt).ok();
    let usable = &target.printer.usable;
    let fits = |way: &MeasuredWay, chosen: Option<&Lying>| {
        let fit = chosen.map_or_else(
            || usable.fit_turned(&way.outline(), way.size_mm[2]),
            |now| now.fit(usable),
        );
        fit.verdict != VolumeVerdict::TooBig
    };
    let whole = Whole {
        volume_mm3: ways.volume_mm3,
        size_mm: ways.size_mm,
    };
    let mut scored: Vec<Way> = ways
        .orientations
        .iter()
        .map(|way| {
            let laid = Laid {
                up: way.up,
                height_mm: way.size_mm[2],
                room_mm2: way.size_mm[0] * way.size_mm[1],
                contact_mm2: way.contact_mm2,
                foot_mm: way.foot_mm,
                support_mm3: way.support_mm3,
                rough_share: way.rough_share,
            };
            let points = points(
                &laid,
                &whole,
                &target.material.strength,
                load,
                &rules.orientation,
            );
            let chosen = now.as_ref().filter(|now| same_way(now.up, way.up));
            Way {
                face: way.face.clone(),
                up: way.axis.clone(),
                score: points.score,
                support_score: points.support,
                strength_score: points.strength,
                surface_score: points.surface,
                bed_score: points.bed,
                overhang_deg: way.overhang_deg,
                support_mm3: way.support_mm3,
                contact_mm2: way.contact_mm2,
                holds: points.holds,
                size_mm: way.size_mm,
                fits: fits(way, chosen),
                chosen: chosen.is_some(),
            }
        })
        .collect();
    scored.sort_by(Way::order);
    scored
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Target {
        let catalog = acw_print::Catalog::builtin().unwrap();
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        catalog.resolve(&selection).unwrap()
    }

    fn rules() -> &'static Printability {
        crate::rules().unwrap()
    }

    /// A 60 × 180 × 10 mm wing section as the worker measures it: as
    /// modeled, on each end, and on its trailing edge, which is a line.
    fn wing() -> Value {
        let way = |up: [f64; 3], axis: &str, face: Option<&str>, size: [f64; 3], contact: f64| {
            let mut way = json!({
                "up": up, "axis": axis, "size_mm": size, "contact_mm2": contact,
                "foot_mm": if contact > 0.0 { 7.0 } else { 0.0 }, "overhang_deg": 0.0, "support_mm3": 0.0, "rough_share": 0.0,
            });
            if let Some(face) = face {
                way["face"] = json!(face);
            }
            way
        };
        let mut modeled = way([0.0, 0.0, 1.0], "+Z", None, [60.0, 180.0, 10.0], 0.0);
        modeled["overhang_deg"] = json!(88.0);
        modeled["support_mm3"] = json!(14_000.0);
        modeled["rough_share"] = json!(0.95);
        json!({
            "volume_mm3": 52_000.0,
            "size_mm": [60.0, 180.0, 10.0],
            "orientations": [
                way([1.0, 0.0, 0.0], "+X", None, [10.0, 180.0, 60.0], 0.0),
                way([0.0, 1.0, 0.0], "+Y", Some("wing.end"), [60.0, 10.0, 180.0], 290.0),
                way([0.0, -1.0, 0.0], "-Y", Some("wing.start"), [60.0, 10.0, 180.0], 290.0),
                modeled,
            ],
        })
    }

    fn body(size: [f64; 3]) -> Value {
        json!({ "bodies": { "main": { "bbox_mm": {
            "min": [0.0, 0.0, 0.0], "max": size, "size": size } } } })
    }

    fn laid(up: [f64; 3], size: [f64; 3]) -> Value {
        let mut rebuilt = body([60.0, 180.0, 10.0]);
        rebuilt["orientation"] = json!({ "up": up, "bbox_mm": {
            "min": [0.0, 0.0, 0.0], "max": size, "size": size } });
        rebuilt
    }

    fn score(answer: &Value, rebuilt: &Value, target: &Target) -> Vec<Way> {
        scored(&read(answer).unwrap(), rebuilt, target, None, rules())
    }

    #[test]
    fn a_wing_section_lies_best_on_an_end() {
        let ways = score(&wing(), &body([60.0, 180.0, 10.0]), &target());
        let order: Vec<_> = ways.iter().map(|w| w.up.as_deref().unwrap()).collect();
        // Both ends score the same, so the first by name leads. The edge and
        // the underside have nothing flat on the plate, so they come after
        // them, the one that stands taller last.
        assert_eq!(order, ["+Y", "-Y", "+Z", "+X"]);
        let holds: Vec<_> = ways.iter().map(|w| w.holds).collect();
        assert_eq!(holds, [true, true, false, false]);
        assert_eq!(ways[0].face.as_deref(), Some("wing.end"));
        assert_eq!(ways[0].score, ways[1].score);
        assert!(ways[0].fits && !ways[0].chosen);
        assert!(ways[2].chosen && ways[2].as_modeled());
        // The same answer gives the same order each time (NF-09).
        assert_eq!(score(&wing(), &body([60.0, 180.0, 10.0]), &target()), ways);
    }

    #[test]
    fn a_part_is_worth_turning_for_a_point_or_to_print_at_all() {
        let ways = score(&wing(), &body([60.0, 180.0, 10.0]), &target());
        assert!(ways[0].beats(&ways[2]) && !ways[2].beats(&ways[0]));
        // The other end is no better, and neither is less than a point.
        assert!(!ways[0].beats(&ways[1]) && !ways[1].beats(&ways[0]));
        let mut close = ways[0].clone();
        close.score -= 0.9;
        assert!(!ways[0].beats(&close));
        close.score -= 0.1;
        assert!(ways[0].beats(&close));
        // A way that does not fit is beaten by one that does, whatever the
        // two score.
        let mut long = ways[0].clone();
        long.fits = false;
        long.score = 100.0;
        assert!(ways[3].beats(&long) && !long.beats(&ways[3]));
        assert!(ways[0].same(&long) && !ways[0].same(&ways[1]));
    }

    #[test]
    fn a_way_past_the_printer_comes_last_and_the_target_decides_it() {
        let mut long = wing();
        for way in long["orientations"].as_array_mut().unwrap() {
            for side in way["size_mm"].as_array_mut().unwrap() {
                if side.as_f64() == Some(180.0) {
                    *side = json!(255.0);
                }
            }
        }
        // 255 mm lie on the P1S's plate, but do not stand under its 250 mm.
        let ways = score(&long, &body([60.0, 255.0, 10.0]), &target());
        let fits: Vec<bool> = ways.iter().map(|w| w.fits).collect();
        assert_eq!(fits, [true, true, false, false]);
        assert_eq!(ways[0].up.as_deref(), Some("+Z"));
    }

    #[test]
    fn a_long_way_fits_by_what_the_part_reaches() {
        // ACW-281: lies flat, 340 mm long, 40 mm across and thin at its ends,
        // with a corner of its box at the origin.
        let corners = [[0.0, 20.0], [170.0, 0.0], [340.0, 20.0], [170.0, 40.0]];
        let reach: Vec<f64> = (0..360)
            .map(|deg| {
                let (sin, cos) = f64::from(deg).to_radians().sin_cos();
                let along = corners.iter().map(|[x, y]| x * cos + y * sin);
                along.fold(f64::MIN, f64::max)
            })
            .collect();
        let fits = |reach: Value| {
            let mut answer = wing();
            answer["orientations"][0]["size_mm"] = json!([340.0, 40.0, 10.0]);
            answer["orientations"][0]["reach_mm"] = reach;
            // The part stands on an end now.
            let now = laid([0.0, 1.0, 0.0], [60.0, 10.0, 180.0]);
            let ways = score(&answer, &now, &target());
            ways.iter().find(|w| w.size_mm[0] == 340.0).unwrap().fits
        };
        assert!(fits(json!(reach)));
        assert!(!fits(json!([])));
    }

    #[test]
    fn a_way_on_a_tiny_foot_comes_after_every_one_that_holds() {
        let mut answer = wing();
        // The edge has the tips of two cones flat on the plate.
        answer["orientations"][0]["contact_mm2"] = json!(6.0);
        answer["orientations"][0]["foot_mm"] = json!(1.7);
        // The underside is flat, and needs more support than the part is big.
        let under = &mut answer["orientations"][3];
        under["contact_mm2"] = json!(400.0);
        under["foot_mm"] = json!(8.0);
        under["support_mm3"] = json!(200_000.0);
        let ways = score(&answer, &body([60.0, 180.0, 10.0]), &target());
        let [under, tips] = ["+Z", "+X"].map(|up| {
            let at = ways.iter().position(|w| w.up.as_deref() == Some(up));
            (at.unwrap(), &ways[at.unwrap()])
        });
        assert!(under.0 < tips.0, "{ways:#?}");
        assert!(under.1.prints() && under.1.beats(tips.1));
        assert!(tips.1.fits && !tips.1.holds && !tips.1.prints());
        // So it does whatever the two score.
        let mut high = tips.1.clone();
        high.score = 100.0;
        assert!(under.1.beats(&high) && !high.beats(under.1));
    }

    #[test]
    fn the_way_the_part_lies_now_is_marked() {
        let standing = laid([0.0, 1.0, 0.0], [60.0, 10.0, 180.0]);
        let ways = score(&wing(), &standing, &target());
        let chosen: Vec<_> = ways.iter().filter(|w| w.chosen).collect();
        assert_eq!(chosen.len(), 1);
        assert_eq!(chosen[0].face.as_deref(), Some("wing.end"));
        // A part that cannot lie on its face lies in none of them.
        let mut lost = body([60.0, 180.0, 10.0]);
        lost["orientation"] = json!({ "lost": {
            "code": "REF_NOT_FOUND", "reference": "wing.end", "message": "it is gone" } });
        assert!(
            score(&wing(), &lost, &target())
                .iter()
                .all(|way| !way.chosen)
        );
    }

    #[test]
    fn a_plate_that_scores_the_same_both_ways_stays_as_modeled() {
        let way = |up: [f64; 3], axis: &str| {
            json!({ "up": up, "axis": axis, "size_mm": [60.0, 40.0, 3.0], "contact_mm2": 2400.0, "foot_mm": 40.0,
                    "overhang_deg": 0.0, "support_mm3": 0.0, "rough_share": 0.0 })
        };
        let answer = json!({
            "volume_mm3": 7200.0, "size_mm": [60.0, 40.0, 3.0],
            "orientations": [way([0.0, 0.0, -1.0], "-Z"), way([0.0, 0.0, 1.0], "+Z")],
        });
        let ways = score(&answer, &body([60.0, 40.0, 3.0]), &target());
        assert!(ways[0].as_modeled());
        assert_eq!(ways[0].score, ways[1].score);
    }

    #[test]
    fn a_part_prints_turned_over_when_that_is_no_worse_than_now() {
        // Both ends of the section are flat.
        let standing = laid([0.0, 1.0, 0.0], [60.0, 10.0, 180.0]);
        assert!(turns_over(&score(&wing(), &standing, &target())));
        // The other end hangs over more than the edge of a finding.
        let mut leans = wing();
        leans["orientations"][2]["support_mm3"] = json!(0.9);
        assert!(turns_over(&score(&leans, &standing, &target())));
        leans["orientations"][2]["support_mm3"] = json!(40.0);
        assert!(!turns_over(&score(&leans, &standing, &target())));
        // Nothing would hold it there.
        let mut edge = wing();
        edge["orientations"][2]["contact_mm2"] = json!(0.0);
        edge["orientations"][2]["foot_mm"] = json!(0.0);
        assert!(!turns_over(&score(&edge, &standing, &target())));
        // The worker measured no way opposite to the one it lies in, or the
        // part lies in none.
        let modeled = body([60.0, 180.0, 10.0]);
        assert!(!turns_over(&score(&wing(), &modeled, &target())));
        assert!(!turns_over(&[]));
    }

    #[test]
    fn the_box_of_the_part_is_the_one_it_prints_in() {
        assert_eq!(
            print_size(&body([60.0, 180.0, 10.0])),
            Ok([60.0, 180.0, 10.0])
        );
        let standing = laid([0.0, 1.0, 0.0], [60.0, 10.0, 180.0]);
        assert_eq!(print_size(&standing), Ok([60.0, 10.0, 180.0]));
        assert_eq!(print_size(&json!({ "bodies": {} })), Err(Error::NoBody));
        let mut boxless = standing.clone();
        boxless["orientation"] = json!({ "up": [0.0, 1.0, 0.0] });
        assert!(matches!(print_size(&boxless), Err(Error::Rebuilt(_))));

        let mut gone = standing.clone();
        gone["orientation"] = json!({ "lost": {
            "code": "REF_NOT_FOUND", "reference": "wing.end",
            "message": "its faces were removed by feature 'cut'" } });
        let err = print_size(&gone).unwrap_err();
        assert_eq!(
            err.to_string(),
            "the part cannot lie on wing.end: its faces were removed by feature 'cut'"
        );

        // The same, with the way it is turned and where its box is.
        let modeled = Lying::of(&body([60.0, 180.0, 10.0])).unwrap();
        assert_eq!(modeled.up, [0.0, 0.0, 1.0]);
        assert_eq!(modeled.size_mm(), [60.0, 180.0, 10.0]);
        let lying = Lying::of(&standing).unwrap();
        assert_eq!(lying.up, [0.0, 1.0, 0.0]);
        assert_eq!(lying.size_mm(), [60.0, 10.0, 180.0]);
        assert_eq!(Lying::of(&json!({ "bodies": {} })), Err(Error::NoBody));
        assert!(matches!(Lying::of(&boxless), Err(Error::Rebuilt(_))));
        assert!(matches!(Lying::of(&gone), Err(Error::Lost(_))));
        assert_eq!(lost(&gone).unwrap().face, "wing.end");
    }

    #[test]
    fn an_answer_without_its_measures_is_refused() {
        for (key, bad) in [
            ("size_mm", json!([1.0, 2.0])),
            ("up", json!([0.0, 0.0, 0.0])),
            ("support_mm3", json!(-1.0)),
            ("contact_mm2", Value::Null),
        ] {
            let mut answer = wing();
            answer["orientations"][0][key] = bad;
            assert!(matches!(read(&answer), Err(Error::Answer(_))), "{key}");
        }
        let mut none = wing();
        none["orientations"] = json!([]);
        assert!(read(&none).is_err());
    }

    /// The ways take the same limits as the checks, whatever the load: it
    /// only scores them.
    #[test]
    fn the_ways_are_asked_for_with_what_prints_without_support() {
        let limits = Limits::of(&target(), Some(Axis::X), rules());
        let mut query = json!({
            "what": "orientations", "max_deg": 45.0, "max_ledge_mm": 0.8, "max_rim_mm": 0.4, "min_gap_mm": 0.08,
            "max_d_mm": 6.35, "max_span_mm": 10.0
        });
        assert_eq!(request(&limits, None), query);
        query["face"] = json!("wing.end");
        assert_eq!(request(&limits, Some("wing.end")), query);
    }
}
