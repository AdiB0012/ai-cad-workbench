//! Whether a joint's features print without support as the two pieces lie
//! on the plate (F-504), worked out before the joint is built.
//!
//! The print checks measure a part that is there. A picker that lists twelve
//! kinds cannot build each one on each side to ask them, so this reads the
//! planned features instead: the profiles the rules engine draws, where they
//! stand, and which way is up. It goes by the same limits, and by what the
//! worker's `roofs.py` calls held: a face that hangs over prints when it is
//! a ledge no wider than a line or two, a bridge short enough between two
//! sides, or the top of a round hole narrow enough. The test in
//! `crates/acw-app/tests/joint_halves.rs` holds it to the checks' own
//! results.
//!
//! What a plug has in common with its piece, such as the ends of a finger
//! through a plate, is the piece's own surface and hangs as much as that did
//! before, so it is left out. Where the cut leans over the plate, such a side
//! leaves that surface, and counts.

use std::f64::consts::FRAC_1_SQRT_2;

use acw_checks::Limits;
use acw_rules::Error;
use acw_rules::fit::{FitClass, FitTable};
use acw_rules::hole::{self, HoleKind};
use acw_rules::joint::{self, DovetailEnd, PinEnd, PinKind};
use acw_rules::split::{self, End, Layout, PAST_MM, Shape};
use acw_rules::standard::{self, StandardParts};

use super::plan::{Joint, Made, Piece, Place, What};
use super::section::{Cut, P, along, dot, left, len, sub};

/// Places this close, in mm, are the same: a cut's outline is a chain of
/// short lines, up to this far off a round wall.
const SAME_MM: f64 = 0.05;
/// How much steeper than the limit a face may be by rounding, in degrees.
const SLACK_DEG: f64 = 1e-3;
/// Into how many lines an arc of a profile is cut.
const CHORDS: usize = 48;

/// How a piece lies on the plate as it prints, in the frame of its own face
/// at the cut.
#[derive(Debug, Clone, PartialEq)]
pub struct Lay {
    /// The way up, along the face's first axis, its second and its normal.
    pub up: [f64; 3],
    /// How high the plate lies over the frame's origin; below zero it lies
    /// under it.
    pub plate_mm: f64,
    /// What prints without support on the piece's target.
    pub limits: Limits,
    /// The fit table of the piece's part, and the joint's fit class.
    pub table: FitTable,
    pub fit: FitClass,
}

/// A place just past the end of a dovetail's slot, near its floor. Where the
/// piece is solid there, the slot stops inside it. That is not only where it
/// was planned to: a slot that runs across a cut which is not square to the
/// plate leaves the plate at its mouth and stops short of that at its floor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlotEnd {
    pub piece: Piece,
    /// The place in the cut's frame, and how far from the cut it lies, into
    /// the second piece.
    pub at: P,
    pub out: f64,
}

/// Both ends of each of the joint's slots, in the order of its features. A
/// part of an end no higher than a narrow ledge prints by itself, so the
/// place lies that far over the floor.
pub fn slot_ends(joint: &Joint, lays: [&Lay; 2]) -> Result<Vec<SlotEnd>, Error> {
    let mut ends = Vec::new();
    for made in &joint.features {
        let What::Dovetail {
            end: end @ DovetailEnd::Slot,
            from,
            to,
            depth,
            width,
        } = &made.what
        else {
            continue;
        };
        let second = made.piece == Piece::Second;
        let lay = lays[usize::from(second)];
        let size = joint::dovetail(*end, *depth, *width, lay.fit, Some(&lay.table))?;
        let deep = (size.depth_mm - lay.limits.max_ledge_mm - SAME_MM).max(0.0);
        let run = sub(*to, *from);
        let past = (size.extend_mm + SAME_MM) / len(run);
        ends.extend([(*from, -past), (*to, past)].map(|(at, by)| SlotEnd {
            piece: made.piece,
            at: along(at, run, by),
            out: if second { deep } else { -deep },
        }));
    }
    Ok(ends)
}

/// Whether the joint's features on `piece` need support as it lies. `closed`
/// says of each of [`slot_ends`] whether the slot stops inside its piece.
pub fn needs_support(
    joint: &Joint,
    piece: Piece,
    cut: &Cut,
    lay: &Lay,
    closed: &[bool],
) -> Result<bool, Error> {
    let mut slots = closed.chunks_exact(2);
    let mut hangs = false;
    for made in &joint.features {
        let slot = matches!(
            made.what,
            What::Dovetail {
                end: DovetailEnd::Slot,
                ..
            }
        );
        // A tail ends in the open at both of its ends.
        let ends = match slot.then(|| slots.next()).flatten() {
            Some(ends) => [ends[0], ends[1]],
            None => [true; 2],
        };
        hangs |= made.piece == piece && hanging(made, cut, lay, ends)?;
    }
    Ok(hangs)
}

/// The largest of the threads a flange takes whose holes in the lugs of both
/// pieces, for the screws and the cones, print without support, when a larger
/// one's do not. A round hole on its side is limited in width, and a heat
/// insert's cannot get a teardrop top.
pub fn widest_screw(joint: &Joint, lays: [&Lay; 2]) -> Result<Option<String>, Error> {
    let parts = standard::builtin()?;
    let mut widest = None;
    for (thread, _) in parts.threads() {
        // Its walls do not matter here.
        let Ok(lug) = split::kind::lug(thread, parts, 0.0) else {
            continue;
        };
        for made in &joint.features {
            let lay = lays[usize::from(made.piece == Piece::Second)];
            let too_wide = match made.what {
                What::Holes { inserts, .. } => {
                    let bore = lay.screw_hole(inserts, &lug.thread, parts)?;
                    lay.too_wide(bore, bore)
                }
                What::Split {
                    shape: Shape::Cone,
                    end: End::Socket,
                    ..
                } => {
                    let layout = Layout {
                        width_mm: Some(lug.cone_width_mm),
                        ..Layout::default()
                    };
                    let table = Some(&lay.table);
                    let hole = split::split(Shape::Cone, End::Socket, layout, lay.fit, table)?;
                    lay.too_wide(0.0, hole.width_mm)
                }
                _ => false,
            };
            if too_wide {
                return Ok(widest);
            }
        }
        widest = Some(lug.thread);
    }
    Ok(None)
}

/// Whether one feature needs support. `closed` says at which of its two ends
/// a dovetail or its slot has a face.
fn hanging(made: &Made, cut: &Cut, lay: &Lay, closed: [bool; 2]) -> Result<bool, Error> {
    let first = made.piece == Piece::First;
    let place = |p: P| if first { p } else { cut.to_b.place(p) };
    let way = |w: P| if first { w } else { cut.to_b.way(w) };
    Ok(match &made.what {
        What::Split {
            shape,
            end,
            places,
            length,
            width,
            depth,
            wall,
        } => {
            let layout = Layout {
                width_mm: *width,
                depth_mm: *depth,
                wall_mm: *wall,
            };
            let size = split::split(*shape, *end, layout, lay.fit, Some(&lay.table))?;
            let stands = |p: &Place| lay.stand(place(p.at), way(p.toward), *end == End::Plug);
            match length {
                None if *end == End::Socket => lay.too_wide(0.0, size.width_mm),
                None => lay.cone_hangs(),
                Some(length) => {
                    let half = length / 2.0 + size.extend_mm;
                    // A plug at the piece's surface is cut to the outline of
                    // its face. It goes on in that surface, unless the face
                    // leans.
                    let leaves = *end == End::Plug && (size.depth_mm * lay.up[2]).abs() > SAME_MM;
                    let profile = Profile::of(&size, *wall, leaves);
                    let trimmed = length / 2.0;
                    let ends: &[f64] = match (shape.runs_through(), leaves) {
                        (false, _) => &[-half, half],
                        (true, true) => &[-trimmed, trimmed],
                        (true, false) => &[],
                    };
                    places
                        .iter()
                        .map(stands)
                        .any(|s| s.hangs(&profile, 2.0 * half, ends, lay))
                }
            }
        }
        What::Dovetail {
            end,
            from,
            to,
            depth,
            width,
        } => {
            let size = joint::dovetail(*end, *depth, *width, lay.fit, Some(&lay.table))?;
            let plug = *end == DovetailEnd::Tail;
            let run = sub(*to, *from);
            let long = len(run);
            let ahead = [run[0] / long, run[1] / long];
            let half = long / 2.0 + size.extend_mm;
            // Turning a place over to the second piece turns left into right.
            let over = if first { 1.0 } else { -1.0 };
            let ends: Vec<f64> = [-1.0, 1.0]
                .into_iter()
                .zip(closed)
                .filter(|(_, closed)| *closed)
                .map(|(by, _)| by * over * half)
                .collect();
            // The profile lies across the run, which goes to the left of the
            // way it points.
            let across = [ahead[1], -ahead[0]];
            let stand = lay.stand(place(along(*from, ahead, long / 2.0)), way(across), plug);
            stand.hangs(&Profile::dovetail(&size), 2.0 * half, &ends, lay)
        }
        What::PinHoles {
            held,
            diameter,
            length,
            ..
        } => {
            let fit = if *held { FitClass::Press } else { lay.fit };
            let kind = PinKind::Alignment;
            let table = Some(&lay.table);
            let size = joint::pin(kind, PinEnd::Hole, *diameter, *length, fit, table)?;
            let mouth = size.diameter_mm + 2.0 * size.chamfer_mm.unwrap_or_default();
            lay.too_wide(size.diameter_mm, mouth)
        }
        What::Holes {
            inserts, thread, ..
        } => {
            let bore = lay.screw_hole(*inserts, thread, standard::builtin()?)?;
            lay.too_wide(bore, bore)
        }
    })
}

impl Lay {
    /// Whether a face that looks `up` as far, from -1 straight down, hangs
    /// over too steeply to print by itself.
    fn steep(&self, up: f64) -> bool {
        let lean = (-up).clamp(-1.0, 1.0).asin().to_degrees();
        lean > self.limits.overhang_max_deg + SLACK_DEG
    }

    /// Whether a round hole into the face lies on its side and is too wide
    /// for its top to hold: its bore, or its mouth, which widens at 45
    /// degrees. Where the face looks down, the mouth's top leans over by more
    /// than that and counts as well.
    fn too_wide(&self, bore_mm: f64, mouth_mm: f64) -> bool {
        let d_mm = if self.cone_hangs() { mouth_mm } else { bore_mm };
        self.up[2].abs() < FRAC_1_SQRT_2 && d_mm > self.limits.hole_max_d_mm
    }

    /// Whether the flank of a cone out of the face, which leans by 45 degrees
    /// all round, hangs over at its lowest line. It does as soon as the face
    /// looks down. The first few degrees are not sure, since the strip that
    /// hangs over is narrow then: the print checks may still let it pass.
    fn cone_hangs(&self) -> bool {
        let out = self.up[2];
        let level = (1.0 - out * out).max(0.0).sqrt();
        self.steep((out - level) * FRAC_1_SQRT_2)
    }

    fn screw_hole(&self, insert: bool, thread: &str, parts: &StandardParts) -> Result<f64, Error> {
        let kind = if insert {
            HoleKind::HeatInsert
        } else {
            HoleKind::Clearance
        };
        Ok(hole::hole(parts, kind, thread, &self.table)?.diameter_mm)
    }

    /// Where a profile stands at the place `at`, pointing `ahead`. A plug
    /// goes out of the face, a socket into it.
    fn stand(&self, at: P, ahead: P, plug: bool) -> Stand {
        let level = [self.up[0], self.up[1]];
        Stand {
            plug,
            height: dot(at, level) - self.plate_mm,
            ahead: dot(ahead, level),
            out: if plug { self.up[2] } else { -self.up[2] },
            run: dot(left(ahead), level),
        }
    }
}

/// A profile's axes against the way up: how much a millimetre along each
/// rises.
#[derive(Debug, Clone, Copy)]
struct Stand {
    plug: bool,
    /// How high the profile's point lies over the plate.
    height: f64,
    ahead: f64,
    out: f64,
    run: f64,
}

/// A profile's outline as lines: along the way it points, and out of the
/// face or into it.
struct Profile {
    sides: Vec<Side>,
    /// How far it reaches along the face, from side to side, and out.
    wide: f64,
    out: f64,
    /// How far a tab or a lug stands out of the wall that holds it.
    beside: Option<f64>,
    /// 1 where the lines go round their inside to the left, -1 to the right.
    turn: f64,
}

/// One line of an outline, and whether the piece itself holds the surface it
/// sweeps at either end of it. Between two lines the profile's own shape
/// decides that.
struct Side {
    from: P,
    to: P,
    held: [bool; 2],
}

impl Profile {
    /// The lines of `size`, with a tab's or a lug's `wall`. `leaves` says that
    /// a side along the piece's surface is a surface of its own.
    fn of(size: &split::SplitSize, wall: Option<f64>, leaves: bool) -> Self {
        let plug = size.end == End::Plug;
        // These two are drawn past the piece's surface on one side.
        let open = matches!(size.shape, Shape::Lap | Shape::Scarf);
        let most = size.outline.iter().map(|c| c.at_mm[0]).fold(0.0, f64::max);
        let edge = if open { most - PAST_MM } else { most };
        // A tab and a lug stand on the wall that starts at their point.
        let foot = wall.unwrap_or(f64::NEG_INFINITY);
        let keep = |p: P| [p[0].clamp(foot, edge), p[1]];
        let held = |p: P| {
            if wall.is_some() {
                // A tab goes on along its own wall behind the cut.
                p[0] <= foot + 1e-6 || (size.shape == Shape::Tab && p[1].abs() < 1e-6)
            } else {
                // A plug grows out of its piece; a socket's mouth is open.
                plug && p[1] < 1e-6
            }
        };
        let mut sides = Vec::new();
        // Twice the area the corners go round.
        let mut twice = 0.0;
        let next = size.outline.iter().cycle().skip(1);
        for (corner, next) in size.outline.iter().zip(next) {
            twice += dot(left(corner.at_mm), next.at_mm);
            // The mouth, and what lies in a wall or in the piece's surface.
            let beside = open && corner.at_mm[0] > edge && next.at_mm[0] > edge;
            if corner.role.is_none() && !(leaves && beside) {
                continue;
            }
            let ends = match corner.via_mm {
                None => vec![corner.at_mm, next.at_mm],
                Some(via) => arc(corner.at_mm, via, next.at_mm),
            };
            for pair in ends.windows(2) {
                let (from, to) = (keep(pair[0]), keep(pair[1]));
                if len(sub(to, from)) > 1e-6 {
                    sides.push(Side {
                        from,
                        to,
                        held: [held(from), held(to)],
                    });
                }
            }
        }
        Self {
            sides,
            wide: size.width_mm,
            out: size.depth_mm,
            beside: wall.map(|wall| most - wall),
            turn: if twice > 0.0 { 1.0 } else { -1.0 },
        }
    }

    fn dovetail(size: &joint::DovetailSize) -> Self {
        let (neck, wide, out) = (size.neck_mm / 2.0, size.wide_mm / 2.0, size.depth_mm);
        let corners = [[neck, 0.0], [wide, out], [-wide, out], [-neck, 0.0]];
        let held = |p: P| size.end == DovetailEnd::Tail && p[1] == 0.0;
        let sides = corners.windows(2).map(|pair| Side {
            from: pair[0],
            to: pair[1],
            held: [held(pair[0]), held(pair[1])],
        });
        Self {
            sides: sides.collect(),
            wide: size.wide_mm,
            out,
            beside: None,
            turn: 1.0,
        }
    }
}

impl Stand {
    /// How high the place `at` of the profile lies over the plate, `run`
    /// along it.
    fn over(&self, at: P, run: f64) -> f64 {
        self.height + at[0] * self.ahead + at[1] * self.out + run * self.run
    }

    /// Whether a plug reaches under the plate, in its middle or at one of its
    /// `ends`, so that the whole piece would be lifted off it.
    fn below(&self, profile: &Profile, ends: &[f64]) -> bool {
        let lowest = |p: P| {
            let mut places = std::iter::once(&0.0).chain(ends);
            places.any(|run| self.over(p, *run) < -SAME_MM)
        };
        self.plug && profile.sides.iter().any(|s| lowest(s.from) || lowest(s.to))
    }

    /// Whether the profile, swept `long` mm, needs support. `ends` are the
    /// places of the faces that close it.
    fn hangs(&self, profile: &Profile, long: f64, ends: &[f64], lay: &Lay) -> bool {
        self.below(profile, ends)
            || self.sides_hang(profile, long, ends.len() == 2, lay)
            || ends.iter().any(|run| self.end_hangs(profile, *run, lay))
    }

    /// Whether the swept faces hang over with too little to hold them. Lines
    /// next to each other that hang over are one roof, as those of an arc.
    fn sides_hang(&self, profile: &Profile, long: f64, closed: bool, lay: &Lay) -> bool {
        let limits = &lay.limits;
        let mut at = 0;
        while at < profile.sides.len() {
            let roof: Vec<&Side> = profile.sides[at..]
                .iter()
                .take_while(|side| self.side_hangs(side, profile.turn, lay))
                .collect();
            let (Some(first), Some(last)) = (roof.first(), roof.last()) else {
                at += 1;
                continue;
            };
            let before = at.checked_sub(1).map(|i| &profile.sides[i]);
            at += roof.len();
            let after = profile.sides.get(at);
            let start = first.held[0]
                || before.is_some_and(|side| self.stands_on(first.from, side.to, side.from));
            let end = last.held[1]
                || after.is_some_and(|side| self.stands_on(last.to, side.from, side.to));
            let reach: f64 = roof
                .iter()
                .map(|side| {
                    let [a, h] = sub(side.to, side.from);
                    level(len([a, h]), a * self.ahead + h * self.out)
                })
                .sum();
            // Lines from one end of the run to the other hold as well.
            let across = !self.plug && closed;
            let across = across && level(long, long * self.run) <= limits.bridge_max_span_mm;
            let prints = match (start, end) {
                (true, true) => reach <= limits.bridge_max_span_mm && !self.plug,
                (false, false) => reach <= limits.max_rim_mm,
                _ => reach <= limits.max_ledge_mm,
            };
            if !prints && !across {
                return true;
            }
        }
        false
    }

    /// Whether a roof that ends at `edge` stands there on the line that starts
    /// at `near` and goes on to `far`: it does where that line goes down.
    fn stands_on(&self, edge: P, near: P, far: P) -> bool {
        len(sub(edge, near)) < 1e-6 && self.over(far, 0.0) < self.over(near, 0.0) - 1e-6
    }

    fn side_hangs(&self, side: &Side, turn: f64, lay: &Lay) -> bool {
        let [a, h] = sub(side.to, side.from);
        let long = len([a, h]);
        // Where the lines go round to the left, the way out is to the right.
        let out = turn * (h * self.ahead - a * self.out) / long;
        let up = if self.plug { out } else { -out };
        let on_plate = [side.from, side.to]
            .iter()
            .all(|p| self.over(*p, 0.0).abs() < SAME_MM);
        lay.steep(up) && !on_plate
    }

    /// Whether the face that closes the run at `run` hangs over: a plug's
    /// looks away from it, a socket's into it.
    fn end_hangs(&self, profile: &Profile, run: f64, lay: &Lay) -> bool {
        let limits = &lay.limits;
        let away = run.signum() * self.run;
        let up = if self.plug { away } else { -away };
        let corners = || profile.sides.iter().flat_map(|s| [s.from, s.to]);
        if !lay.steep(up) || corners().all(|p| self.over(p, run).abs() < SAME_MM) {
            return false;
        }
        let out = match profile.beside {
            Some(reach) => level(reach, reach * self.ahead),
            None => level(profile.out, profile.out * self.out),
        };
        let held = !self.plug
            && level(profile.wide, profile.wide * self.ahead) <= limits.bridge_max_span_mm;
        out > limits.max_ledge_mm && !held
    }
}

/// How far a line `long` mm long that rises by `rise` reaches level.
fn level(long: f64, rise: f64) -> f64 {
    (long * long - rise * rise).max(0.0).sqrt()
}

/// Places along the arc from `a` through `via` to `b`, its ends included.
fn arc(a: P, via: P, b: P) -> Vec<P> {
    let (p, q) = (sub(via, a), sub(b, a));
    let twice = 2.0 * (p[0] * q[1] - p[1] * q[0]);
    if twice.abs() < 1e-9 {
        return vec![a, b];
    }
    let (pp, qq) = (dot(p, p), dot(q, q));
    let centre = [
        a[0] + (q[1] * pp - p[1] * qq) / twice,
        a[1] + (p[0] * qq - q[0] * pp) / twice,
    ];
    let angle = |p: P| {
        let from = sub(p, centre);
        from[1].atan2(from[0])
    };
    let r = len(sub(a, centre));
    let start = angle(a);
    // The turn from `a` to `b` that passes `via`.
    let whole = std::f64::consts::TAU;
    let to = (angle(b) - start).rem_euclid(whole);
    let turn = if (angle(via) - start).rem_euclid(whole) < to {
        to
    } else {
        to - whole
    };
    (0..=CHORDS)
        .map(|i| {
            let (sin, cos) = (start + turn * i as f64 / CHORDS as f64).sin_cos();
            [centre[0] + r * cos, centre[1] + r * sin]
        })
        .collect()
}
