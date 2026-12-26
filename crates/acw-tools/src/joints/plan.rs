//! Where a kind of joint goes on a cut, and the features that build it.
//!
//! Each kind is planned in two steps. [`drafts`] reads the cut's outlines
//! and lists the places the joint could take, each with [`Probe`]s: points
//! that must be material, or free of it, above and below the cut. The
//! geometry worker answers the probes. [`Draft::settle`] then keeps the
//! places that hold, spreads the joint over them and lays out its features.
//!
//! The sizes come from the rules engine (`acw_rules::split::kind`, AD-04).
//! The features are laid out in the cut's frame, with every point rounded
//! to the micrometre, so the same cut always gives the same joint (NF-09).

use acw_core::graph::{DovetailEnd, RunEnd, SplitEnd, SplitShape};
use acw_rules::slope::Sloped;
use acw_rules::split::kind::{self, Kind, LugSize, PinSize};

use super::hang;
use super::section::{Cut, P, Strip, Wall, along, dot, left, len, sub};

/// What stays under a socket's floor at least: three lines of a 0.4 mm
/// nozzle.
const FLOOR_MM: f64 = 1.2;
/// How far apart two joints of a row stay.
const BETWEEN_MM: f64 = 4.0;
/// How deep the root of a lug or a tab reaches into its wall at most.
const ROOT_MM: f64 = 1.5;
/// How far a glue tab's wall on the other piece may fall away from it.
const FALL_MM: f64 = 0.6;
/// How far above a screw's lug the way for its head and the screwdriver
/// starts. The screw's hole goes on through whatever lies there, so the whole
/// way out has to be free.
const DRIVER_MM: f64 = 0.1;
/// How much a thickness may miss a kind's limit: an outline is a chain of
/// short lines, up to 0.02 mm off a round wall on each side.
const CHAIN_MM: f64 = 0.04;
/// A seam shorter than this takes one lug or tab.
const SHORT_MM: f64 = 50.0;
/// Fingers a seam has at most; longer seams get wider ones.
const FINGERS: usize = 12;

/// One of the two pieces. The first carries the plug, the second takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    First,
    Second,
}

/// Why a kind of joint cannot be built on a cut.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WhyNot {
    /// The cut is thinner than the kind needs.
    TooThin { needs_mm: f64 },
    /// It is thicker than the kind is made for.
    TooThick { most_mm: f64 },
    /// The cut is no straight strip of even thickness.
    NotAStrip,
    /// The seam has no place long, wide or free enough for it.
    NoRoom,
    /// The pieces are not deep enough behind the cut.
    NoDepth,
    /// A screwdriver does not reach the screws.
    NoAccess,
}

/// What a probe that fails says about its place, the first to matter first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Need {
    Room,
    Depth,
    Access,
}

/// A point that must be material, or free of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probe {
    pub piece: Piece,
    pub at: P,
    /// How far from the cut, into the second piece; below zero it lies on
    /// the first one's side.
    pub out: f64,
    /// Not the point alone, but the whole line from it straight away from
    /// the cut.
    pub onward: bool,
    solid: bool,
    need: Need,
}

/// A place a joint could take.
#[derive(Debug, Clone, PartialEq)]
struct Spot {
    at: P,
    /// The way the joint points there.
    toward: P,
    probes: Vec<Probe>,
    /// The end of the run that leans into the wall, on the first piece and on
    /// the second, each as its own piece sees it (F-504).
    sloped: [Option<RunEnd>; 2],
    /// How much further the joint reaches with it along the wall's surface.
    grows: f64,
    /// Whether the joint prints there on both pieces without support, as far
    /// as the place decides that.
    prints: bool,
}

impl Spot {
    /// A place where the joint is built as it is drawn.
    fn plain(at: P, toward: P, probes: Vec<Probe>) -> Self {
        Self {
            at,
            toward,
            probes,
            sloped: [None; 2],
            grows: 0.0,
            prints: true,
        }
    }
}

/// How the places are picked.
#[derive(Debug, Clone, PartialEq)]
enum Pick {
    /// Every place that holds.
    All,
    /// In a row along the strip: the held place nearest to each of `own`,
    /// in the order they lie along `way`.
    Row { own: Vec<P>, way: P },
    /// As far from each other as they go.
    Spread,
}

/// One way to lay out a joint, before the worker answers its probes.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    kind: Kind,
    spots: Vec<Spot>,
    pick: Pick,
    want: usize,
    least: usize,
    /// How far apart two places stay.
    apart: f64,
    lay: Lay,
}

/// What a kind builds at its places.
#[derive(Debug, Clone, PartialEq)]
enum Lay {
    /// Both ends of one shape.
    Split {
        shape: SplitShape,
        length: f64,
        width: f64,
        depth: Option<f64>,
        tip: Option<f64>,
        /// How far the plug stands out of the first piece.
        reach: f64,
    },
    Tabs {
        wall: f64,
        thickness: f64,
    },
    Pins {
        diameter: f64,
    },
    /// A dovetail across the strip, from one place to another, measured
    /// from the spot along the way it points.
    Dovetail {
        from: f64,
        to: f64,
        depth: f64,
        /// The catch of a run that ends at a stop.
        catch: Option<Catch>,
    },
    BowTie {
        reach: f64,
        thickness: f64,
    },
    Flange {
        heads: Piece,
        wall: f64,
        size: LugSize,
    },
}

/// The catch of a sliding joint.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Catch {
    /// Its place: along the strip and across it, from the spot.
    at: P,
    tip: Option<f64>,
}

/// A point of a feature, with its id.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub id: String,
    pub at: P,
    /// The way it points, for a feature that has one.
    pub toward: P,
    /// The end of a lug's or a tab's run that leans into its wall, as the
    /// piece's own frame sees it.
    pub sloped: Option<RunEnd>,
}

/// A feature of a joint, laid out in the cut's frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    pub piece: Piece,
    /// Its id is the joint's, then this.
    pub suffix: String,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Split {
        shape: SplitShape,
        end: SplitEnd,
        places: Vec<Place>,
        /// None for a cone, which runs nowhere.
        length: Option<f64>,
        width: Option<f64>,
        depth: Option<f64>,
        wall: Option<f64>,
        /// None for the rules engine's own, which is made for a 0.4 mm
        /// nozzle.
        tip: Option<f64>,
    },
    /// Holes for loose pins. `held` ones take them at a press fit, so they
    /// stay in their piece while the other one goes on at the joint's own
    /// fit, as a dowel is set.
    PinHoles {
        held: bool,
        places: Vec<Place>,
        diameter: f64,
        length: f64,
    },
    Dovetail {
        end: DovetailEnd,
        from: P,
        to: P,
        depth: f64,
        width: Option<f64>,
        /// The end that leans at 45 degrees, `start` at `from`.
        sloped: Option<RunEnd>,
    },
    /// Holes for screws of a thread: clearance holes, or heat inserts.
    Holes {
        inserts: bool,
        places: Vec<Place>,
        thread: String,
    },
}

/// A bow-tie key: how far each half reaches, which is its waist too, and
/// its thickness.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    pub reach_mm: f64,
    pub thickness_mm: f64,
}

/// What a joint takes that is printed as a part of its own, one at each of
/// its places.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Loose {
    Key(Key),
    Pin(PinSize),
}

/// A joint laid out on a cut.
#[derive(Debug, Clone, PartialEq)]
pub struct Joint {
    pub features: Vec<Made>,
    /// How many tongues, pins, lugs, tabs or keys it has.
    pub count: usize,
    /// How far the first piece stands out past the cut with it.
    pub adds_mm: f64,
    /// How far the second one does.
    pub adds_b_mm: f64,
    /// The screw size of a flange.
    pub lug: Option<LugSize>,
    pub loose: Option<Loose>,
}

/// What a joint is planned from.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    pub cut: &'a Cut,
    pub strip: Option<&'a Strip>,
    /// The clearance of the fit, the larger of the two pieces' own.
    pub gap_mm: f64,
    /// The thinnest wall that prints on both pieces' targets; 0 where they
    /// do not say.
    pub wall_mm: f64,
    pub lug: &'a LugSize,
    /// How many, when the call says so.
    pub count: Option<usize>,
    /// The other side of the wall, or of the plate, first.
    pub flip: bool,
    /// How the two pieces lie on the plate as they print.
    pub lays: [&'a hang::Lay; 2],
}

impl Ask<'_> {
    /// What must stay under a socket's floor, and beside a pin.
    fn floor_mm(&self) -> f64 {
        FLOOR_MM.max(self.wall_mm)
    }

    /// The way up in the cut's frame as the first piece prints, so lugs on a
    /// plate stand on its top.
    fn up(&self) -> P {
        let [x, y, _] = self.lays[0].up;
        [x, y]
    }

    /// The thinnest and the thickest cut `kind` takes with these nozzles and
    /// this fit.
    fn thickness_mm(&self, kind: Kind) -> (f64, f64) {
        kind.thickness_mm(self.wall_mm, self.gap_mm)
    }
}

/// `tip`, where the rules engine's own for `shape` is too thin.
fn wider(tip: f64, shape: SplitShape) -> Option<f64> {
    shape
        .tip_mm()
        .is_some_and(|own| tip > own + 1e-9)
        .then_some(tip)
}

/// Whether `kind` has another side to stand on or to open to, which a flip
/// takes first.
pub fn flips(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::ScrewFlange
            | Kind::GlueTabs
            | Kind::Lap
            | Kind::Scarf
            | Kind::BowTie
            | Kind::SlideCatch
    )
}

/// The ways to build `kind` on the cut, the best first.
pub fn drafts(kind: Kind, ask: &Ask<'_>) -> Result<Vec<Draft>, WhyNot> {
    let thickness = ask.cut.thickness(ask.strip);
    let (least, most) = ask.thickness_mm(kind);
    if thickness < least - CHAIN_MM {
        return Err(WhyNot::TooThin { needs_mm: least });
    }
    if thickness > most + CHAIN_MM {
        return Err(WhyNot::TooThick { most_mm: most });
    }
    let thickness = thickness.clamp(least, most);
    match kind {
        Kind::Lap | Kind::Scarf | Kind::VGuide | Kind::TongueGroove => {
            seam(kind, thickness, ask).map(|d| vec![d])
        }
        Kind::Finger => fingers(thickness, ask).map(|d| vec![d]),
        Kind::Puzzle => puzzle(thickness, ask).map(|d| vec![d]),
        Kind::Dovetail | Kind::SlideCatch => dovetails(kind, thickness, ask).map(|d| vec![d]),
        Kind::BowTie => bow_ties(thickness, ask).map(|d| vec![d]),
        Kind::Pins => pins(thickness, ask).map(|d| vec![d]),
        Kind::GlueTabs => {
            let wall = root(thickness);
            Ok(beside(ask, |walls| tabs(walls, wall, ask)))
        }
        Kind::ScrewFlange => {
            let wall = root(thickness);
            let lugs = |heads| beside(ask, move |walls| lugs(walls, wall, heads, ask));
            Ok([lugs(Piece::First), lugs(Piece::Second)].concat())
        }
    }
}

fn root(thickness: f64) -> f64 {
    step(ROOT_MM.min(thickness / 2.0))
}

/// The strip, when it is even.
fn even<'a>(ask: &Ask<'a>) -> Result<&'a Strip, WhyNot> {
    ask.strip.filter(|s| s.even).ok_or(WhyNot::NotAStrip)
}

/// A joint along the whole seam: one profile in the middle of the strip.
fn seam(kind: Kind, thickness: f64, ask: &Ask<'_>) -> Result<Draft, WhyNot> {
    let strip = even(ask)?;
    let sides = strip
        .sides(strip.length / 2.0, strip.length / 2.0)
        .ok_or(WhyNot::NotAStrip)?;
    let middle = (sides.common.0 + sides.common.1) / 2.0;
    let across = if ask.flip {
        left(left(strip.across()))
    } else {
        strip.across()
    };
    let thin = |_| WhyNot::TooThin {
        needs_mm: ask.thickness_mm(kind).0,
    };
    let mut tip = None;
    let (shape, width, depth, reach, short) = match kind {
        Kind::Lap => {
            let overlap = kind::lap_overlap_mm(thickness);
            (
                SplitShape::Lap,
                step(thickness),
                Some(overlap),
                overlap,
                0.0,
            )
        }
        Kind::Scarf => {
            let tips = kind::scarf_tip_mm(ask.wall_mm, ask.gap_mm);
            tip = wider(tips, SplitShape::Scarf);
            let reach = kind::scarf_reach_mm(thickness, tips).map_err(thin)?;
            (SplitShape::Scarf, step(thickness), None, reach, 0.0)
        }
        Kind::VGuide => {
            let width = kind::v_width_mm(thickness);
            let flat = kind::tip_mm(ask.wall_mm);
            tip = wider(flat, SplitShape::V);
            let reach = kind::v_reach_mm(width, flat).map_err(thin)?;
            (SplitShape::V, width, None, reach, 0.0)
        }
        // The groove ends inside the piece, so the seam hides it.
        _ => {
            let size = kind::tongue_mm(thickness);
            (SplitShape::Tongue, size, Some(size), size, size)
        }
    };
    let length = strip.length - 2.0 * short;
    if length < 2.0 * width {
        return Err(WhyNot::NoRoom);
    }
    let mut probes = Vec::new();
    for x in [0.02, 0.25, 0.5, 0.75, 0.98] {
        for y in [-0.45, 0.0, 0.45] {
            let at = strip.at(x * strip.length, middle + y * width);
            probes.extend(stands(at, reach, ask));
        }
    }
    Ok(Draft {
        kind,
        spots: vec![Spot::plain(
            strip.at(strip.length / 2.0, middle),
            across,
            probes,
        )],
        pick: Pick::All,
        want: 1,
        least: 1,
        apart: 0.0,
        lay: Lay::Split {
            shape,
            length,
            width,
            depth,
            tip,
            reach,
        },
    })
}

/// What a hole `reach` deep in both pieces at `at` needs: material under
/// both floors.
fn holds_both(at: P, reach: f64, ask: &Ask<'_>) -> [Probe; 2] {
    let [behind, floor] = stands(at, reach, ask);
    [
        Probe {
            out: -floor.out,
            ..behind
        },
        floor,
    ]
}

/// What a plug that reaches `reach` out at `at` needs: material behind it in
/// the first piece, and under its socket's floor in the second.
fn stands(at: P, reach: f64, ask: &Ask<'_>) -> [Probe; 2] {
    let probe = |piece, out| Probe {
        piece,
        at,
        out,
        onward: false,
        solid: true,
        need: Need::Depth,
    };
    [
        probe(Piece::First, -ask.floor_mm()),
        probe(Piece::Second, reach + ask.gap_mm + ask.floor_mm()),
    ]
}

/// Fingers and gaps in turn, as many as fit: the strip starts and ends with
/// a gap, so the first piece's fingers have the second's on both sides.
fn fingers(thickness: f64, ask: &Ask<'_>) -> Result<Draft, WhyNot> {
    let strip = ask.strip.ok_or(WhyNot::NotAStrip)?;
    let least = kind::finger_width_mm(thickness);
    let fit = (((strip.length / least).floor() as usize).max(1) - 1) / 2;
    if fit == 0 {
        return Err(WhyNot::NoRoom);
    }
    let want = ask.count.unwrap_or(fit).min(fit).min(FINGERS);
    if ask.count.is_some_and(|n| n > want) {
        return Err(WhyNot::NoRoom);
    }
    let width = strip.length / (2 * want + 1) as f64;
    let at = (0..want).map(|i| width * (2 * i) as f64 + 1.5 * width);
    let spots = through(strip, at, width / 2.0, least, ask);
    Ok(Draft {
        kind: Kind::Finger,
        spots,
        pick: Pick::All,
        want,
        least: if ask.count.is_some() { want } else { 1 },
        apart: 0.0,
        lay: Lay::Split {
            shape: SplitShape::Finger,
            length: step(whole(strip)),
            width: step(width),
            depth: Some(least),
            tip: None,
            reach: least,
        },
    })
}

/// Puzzle heads in an even row.
fn puzzle(thickness: f64, ask: &Ask<'_>) -> Result<Draft, WhyNot> {
    let strip = ask.strip.ok_or(WhyNot::NotAStrip)?;
    let neck = kind::puzzle_neck_mm(thickness);
    let (room, reach) = kind::puzzle_room_mm(neck);
    let row = Row::new(strip, room + 2.0 * ask.gap_mm, 3.0 * room, ask)?;
    Ok(Draft {
        kind: Kind::Puzzle,
        spots: through(strip, row.places(), room / 2.0, reach, ask),
        pick: row.pick(strip, |x| middle(strip, x)),
        want: row.want,
        least: row.least,
        apart: row.apart,
        lay: Lay::Split {
            shape: SplitShape::Puzzle,
            length: step(whole(strip)),
            width: neck,
            depth: None,
            tip: None,
            reach: step(reach),
        },
    })
}

/// The middle of the strip `x` along it.
fn middle(strip: &Strip, x: f64) -> P {
    let y = strip
        .sides(x, 0.0)
        .map_or(0.0, |s| (s.common.0 + s.common.1) / 2.0);
    strip.at(x, y)
}

/// A run that covers the strip's whole thickness from any middle on it.
fn whole(strip: &Strip) -> f64 {
    let half = strip.length / 2.0;
    strip.sides(half, half).map_or(strip.thickness, |s| {
        let reach = s.all.1 - s.all.0;
        if strip.even { reach } else { 2.0 * reach }
    })
}

/// Places `at` along the strip for a profile that runs through it, `half`
/// to each side: where the strip is thick enough, and the socket's run cuts
/// nothing else of the second piece.
fn through(
    strip: &Strip,
    at: impl Iterator<Item = f64>,
    half: f64,
    reach: f64,
    ask: &Ask<'_>,
) -> Vec<Spot> {
    let run = whole(strip) / 2.0 + acw_rules::split::PAST_MM;
    let thinnest = ask.thickness_mm(Kind::Finger).0;
    at.filter_map(|x| {
        let sides = strip.sides(x, half)?;
        if sides.common.1 - sides.common.0 < thinnest - 1e-3 {
            return None;
        }
        let middle = (sides.common.0 + sides.common.1) / 2.0;
        let mut probes = Vec::new();
        for x in [x - half, x, x + half] {
            probes.extend(stands(strip.at(x, middle), reach, ask));
            for y in [
                sides.all.0 - 0.5,
                sides.all.1 + 0.5,
                middle - run,
                middle + run,
            ] {
                if y > sides.all.0 && y < sides.all.1 {
                    continue;
                }
                for out in [0.2 * reach, reach + ask.gap_mm] {
                    probes.push(Probe {
                        piece: Piece::Second,
                        at: strip.at(x, y),
                        out,
                        onward: false,
                        solid: false,
                        need: Need::Room,
                    });
                }
            }
        }
        Some(Spot::plain(strip.at(x, middle), strip.way, probes))
    })
    .collect()
}

/// An even row of joints along a strip.
struct Row {
    length: f64,
    want: usize,
    least: usize,
    apart: f64,
}

impl Row {
    /// `room` is what one joint takes along the strip.
    fn new(strip: &Strip, room: f64, pitch: f64, ask: &Ask<'_>) -> Result<Self, WhyNot> {
        let apart = room + BETWEEN_MM;
        let fit = (strip.length / apart + 1e-9).floor() as usize;
        let want = ask
            .count
            .unwrap_or_else(|| kind::count(strip.length, pitch.max(kind::PITCH_MM), 1, 6).min(fit));
        if fit == 0 || want > fit {
            return Err(WhyNot::NoRoom);
        }
        Ok(Self {
            length: strip.length,
            want,
            least: if ask.count.is_some() { want } else { 1 },
            apart,
        })
    }

    /// Where the joints of an even row lie along the strip.
    fn own(&self) -> impl Iterator<Item = f64> {
        let own = self.length / self.want as f64;
        (0..self.want).map(move |i| own * (i as f64 + 0.5))
    }

    /// The row's own places, then others for where one does not hold.
    fn places(&self) -> impl Iterator<Item = f64> {
        let (length, half) = (self.length, self.apart / 2.0);
        let steps = ((length - self.apart) / 3.0).floor().clamp(0.0, 60.0) as usize;
        let apart = (length - self.apart) / steps.max(1) as f64;
        self.own()
            .chain((0..=steps).map(move |i| half + apart * i as f64))
    }

    /// The pick of this row, whose spots lie `at` their place along it.
    fn pick(&self, strip: &Strip, at: impl Fn(f64) -> P) -> Pick {
        Pick::Row {
            own: self.own().map(at).collect(),
            way: strip.way,
        }
    }
}

/// Dovetails across the plate, open at both sides or, with a catch, at one.
fn dovetails(kind: Kind, thickness: f64, ask: &Ask<'_>) -> Result<Draft, WhyNot> {
    let strip = even(ask)?;
    let sides = strip
        .sides(strip.length / 2.0, strip.length / 2.0)
        .ok_or(WhyNot::NotAStrip)?;
    let depth = kind::dovetail_depth_mm(thickness);
    let wide = acw_rules::joint::DOVETAIL_WIDTH_PER_DEPTH * depth
        + 2.0 * depth / acw_rules::joint::DOVETAIL_FLANK_DEG.to_radians().tan();
    let catching = kind == Kind::SlideCatch;
    // The catch lies beside the tail, near the open side, so it meets the
    // other piece only on the last millimetres of the way.
    let beside = ask.gap_mm + ask.floor_mm();
    let extra = if catching {
        beside + kind::CATCH_LENGTH_MM
    } else {
        0.0
    };
    let row = Row::new(strip, wide + 2.0 * ask.gap_mm + extra, 0.0, ask)?;
    let (low, high) = sides.common;
    let stop = kind::stop_mm(ask.wall_mm, ask.gap_mm);
    let (from, to) = match (catching, ask.flip) {
        (true, false) => (low, high - stop),
        (true, true) => (high, low + stop),
        (false, _) => (low, high),
    };
    let inward = (to - from).signum();
    let tail = -extra / 2.0;
    let catch = catching.then(|| {
        [
            tail + wide / 2.0 + beside + kind::CATCH_LENGTH_MM / 2.0,
            from + kind::catch_in_mm(ask.wall_mm, ask.gap_mm) * inward,
        ]
    });
    let mut spots = Vec::new();
    for x in row.places() {
        let mut probes = Vec::new();
        for dx in [-wide / 2.0, 0.0, wide / 2.0] {
            for y in [0.05, 0.5, 0.95] {
                let at = strip.at(x + tail + dx, from + (to - from) * y);
                probes.extend(stands(at, depth, ask));
            }
        }
        if let Some([dx, y]) = catch {
            for dx in [
                dx - kind::CATCH_LENGTH_MM / 2.0,
                dx + kind::CATCH_LENGTH_MM / 2.0,
            ] {
                probes.extend(stands(strip.at(x + dx, y), ask.floor_mm(), ask));
            }
        }
        spots.push(Spot::plain(strip.at(x + tail, 0.0), strip.across(), probes));
    }
    Ok(Draft {
        kind,
        spots,
        pick: row.pick(strip, |x| strip.at(x + tail, 0.0)),
        want: row.want,
        least: row.least,
        apart: row.apart,
        lay: Lay::Dovetail {
            from,
            to,
            depth,
            catch: catch.map(|[dx, y]| Catch {
                at: [dx - tail, y],
                tip: wider(kind::tip_mm(ask.wall_mm), SplitShape::Catch),
            }),
        },
    })
}

/// Slots for bow-tie keys, in from one side of the plate.
fn bow_ties(thickness: f64, ask: &Ask<'_>) -> Result<Draft, WhyNot> {
    let strip = even(ask)?;
    let sides = strip
        .sides(strip.length / 2.0, strip.length / 2.0)
        .ok_or(WhyNot::NotAStrip)?;
    let reach = kind::bow_tie_reach_mm(thickness);
    let deep = kind::bow_tie_thickness_mm(thickness);
    let wide = key_width_mm(reach);
    let row = Row::new(strip, wide + 2.0 * ask.gap_mm, 0.0, ask)?;
    let top = dot(strip.across(), ask.up()) >= 0.0;
    let (open, inward) = if top == ask.flip {
        (sides.common.0, 1.0)
    } else {
        (sides.common.1, -1.0)
    };
    let toward = [strip.across()[0] * inward, strip.across()[1] * inward];
    let mut spots = Vec::new();
    for x in row.places() {
        let mut probes = Vec::new();
        for dx in [-wide / 2.0, 0.0, wide / 2.0] {
            for y in [0.1, 0.9] {
                let at = strip.at(x + dx, open + inward * deep * y);
                probes.extend(holds_both(at, reach, ask));
            }
        }
        spots.push(Spot::plain(strip.at(x, open), toward, probes));
    }
    Ok(Draft {
        kind: Kind::BowTie,
        spots,
        pick: row.pick(strip, |x| strip.at(x, open)),
        want: row.want,
        least: row.least,
        apart: row.apart,
        lay: Lay::BowTie {
            reach,
            thickness: deep,
        },
    })
}

/// How wide a bow-tie key with this reach is at its ends.
pub fn key_width_mm(reach_mm: f64) -> f64 {
    let flank = acw_rules::joint::DOVETAIL_FLANK_DEG.to_radians();
    step(reach_mm + 2.0 * reach_mm / flank.tan())
}

/// Loose pins where the cut has the most material round them.
fn pins(thickness: f64, ask: &Ask<'_>) -> Result<Draft, WhyNot> {
    let too_thin = |needs_mm| WhyNot::TooThin { needs_mm };
    let diameter = kind::pin_diameter_mm(thickness, ask.wall_mm)
        .ok_or(too_thin(ask.thickness_mm(Kind::Pins).0))?;
    let length = kind::pin_length_mm(diameter);
    let round = diameter / 2.0 + ask.gap_mm;
    let edge = kind::pin_room_mm(diameter, ask.wall_mm, ask.gap_mm);
    if 2.0 * edge > thickness + 1e-6 {
        return Err(too_thin(step(2.0 * edge)));
    }
    let need = (1.5 * diameter).min(0.49 * thickness).max(edge);
    let seam = ask.cut.seam(ask.strip);
    // Two pins at least: one alone lets the pieces turn.
    let least = ask.count.unwrap_or(2);
    let want = ask
        .count
        .unwrap_or_else(|| kind::count(seam, kind::PITCH_MM, 2, 8));
    let mut places: Vec<P> = Vec::new();
    if let Some(strip) = ask.strip {
        // Along the middle of the strip, at round steps from its ends.
        let count = (strip.length / 2.0).floor().clamp(8.0, 200.0) as usize;
        for i in 0..=count {
            let x = need + (strip.length - 2.0 * need) * i as f64 / count as f64;
            if let Some(sides) = strip.sides(x, diameter) {
                let (low, high) = sides.common;
                let middle = (low + high) / 2.0;
                places.push(strip.at(x, middle));
                // A thick block has room for more than one row.
                if high - low > 4.0 * need {
                    places.push(strip.at(x, low + need));
                    places.push(strip.at(x, high - need));
                }
            }
        }
    } else {
        let step = (seam / 120.0).max(2.0);
        places.extend(
            ask.cut
                .walls(step)
                .iter()
                .map(|w| along(w.at, w.out, -(w.thick / 2.0).min(2.0 * need))),
        );
    }
    let spots = places
        .into_iter()
        .filter(|p| ask.cut.margin(*p) >= need - 1e-6)
        .map(|at| {
            let ways = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];
            let probes = ways
                .iter()
                .flat_map(|way| holds_both(along(at, *way, round), length, ask))
                .collect();
            Spot::plain(at, [1.0, 0.0], probes)
        })
        .collect();
    Ok(Draft {
        kind: Kind::Pins,
        spots,
        pick: Pick::Spread,
        want,
        least,
        apart: 4.0 * diameter,
        lay: Lay::Pins { diameter },
    })
}

/// The drafts of a joint that stands beside the wall, on one group of walls
/// each: the hidden ones first, then the plate's top, its underside, and
/// last any wall at all. A flip turns the order round.
fn beside(ask: &Ask<'_>, draft: impl Fn(&[Wall]) -> Draft) -> Vec<Draft> {
    let step = (ask.cut.seam(ask.strip) / 40.0).clamp(2.0, 12.0);
    let walls = ask.cut.walls(step);
    let hull = super::section::Section {
        loops: vec![ask.cut.a.hull()],
    };
    let hidden = |w: &Wall| hull.inside(along(w.at, w.out, 3.0));
    let group = |keep: &dyn Fn(&Wall) -> bool| -> Vec<Wall> {
        walls.iter().filter(|w| keep(w)).copied().collect()
    };
    let mut groups = vec![group(&hidden)];
    match ask.strip {
        Some(strip) => {
            let across = strip.across();
            let top = if dot(across, ask.up()) >= 0.0 {
                1.0
            } else {
                -1.0
            };
            for side in [top, -top] {
                groups.push(group(&|w: &Wall| dot(w.out, across) * side > 0.7));
            }
        }
        None => groups.push(group(&|w: &Wall| !hidden(w))),
    }
    if ask.flip {
        groups.reverse();
    }
    groups
        .into_iter()
        .filter(|walls| !walls.is_empty())
        .map(|walls| draft(&walls))
        .collect()
}

/// How many lugs or tabs a seam gets: how many it should have, and the
/// least that hold.
fn along_seam(ask: &Ask<'_>, most: usize) -> (usize, usize) {
    let seam = ask.cut.seam(ask.strip);
    match ask.count {
        Some(count) => (count, count),
        None if seam < SHORT_MM => (1, 1),
        None => (kind::count(seam, kind::PITCH_MM, 2, most), 2),
    }
}

/// Whether the wall runs straight enough past `w` for a strip `length` long
/// that reaches `reach` out: its root stays in the material, and the room
/// beside the wall is free.
fn straight(ask: &Ask<'_>, w: &Wall, wall: f64, length: f64, reach: f64) -> bool {
    let run = left(w.out);
    w.thick > wall
        && [-0.5, -0.25, 0.0, 0.25, 0.5].iter().all(|s| {
            let at = along(w.at, run, s * length);
            ask.cut.solid(along(at, w.out, -wall))
                && [0.5, reach / 2.0, reach + 0.3]
                    .iter()
                    .all(|a| ask.cut.clear(along(at, w.out, *a)))
        })
}

/// Probes for a block beside the wall on one piece, from the cut to `deep`
/// along it: its root in the material, the rest of it free.
fn block(
    piece: Piece,
    w: &Wall,
    wall: f64,
    length: f64,
    reach: f64,
    deep: f64,
    probes: &mut Vec<Probe>,
) {
    let run = left(w.out);
    let side = if piece == Piece::First { -1.0 } else { 1.0 };
    for s in [-0.5, 0.0, 0.5] {
        let at = along(w.at, run, s * length);
        for h in [0.5, deep] {
            probes.push(Probe {
                piece,
                at: along(at, w.out, -wall),
                out: side * h,
                onward: false,
                solid: true,
                need: Need::Room,
            });
            for a in [0.5, reach / 2.0, reach] {
                probes.push(Probe {
                    piece,
                    at: along(at, w.out, a),
                    out: side * h,
                    onward: false,
                    solid: false,
                    need: Need::Room,
                });
            }
        }
    }
}

/// Glue tabs on the first piece that lie on the wall of the second.
fn tabs(walls: &[Wall], wall: f64, ask: &Ask<'_>) -> Draft {
    let (length, overlap) = (kind::TAB_LENGTH_MM, kind::TAB_OVERLAP_MM);
    let thickness = kind::tab_thickness_mm(ask.wall_mm);
    let reach = ask.gap_mm + thickness;
    let slope = Sloped::tab(wall + reach, overlap);
    let grows = slope.past_mm([wall, -overlap]);
    let spots = walls
        .iter()
        .filter(|w| straight(ask, w, wall, length, reach))
        .flat_map(|w| {
            let mut probes = Vec::new();
            block(Piece::First, w, wall, length, reach, overlap, &mut probes);
            // The second piece's wall runs on behind the tab, and leaves it
            // the glue's gap.
            for s in [-0.5, 0.0, 0.5] {
                let at = along(w.at, left(w.out), s * length);
                for h in [0.5, overlap / 2.0, overlap] {
                    for (a, solid) in [
                        (-FALL_MM.min(wall), true),
                        (0.75 * ask.gap_mm, false),
                        (reach, false),
                    ] {
                        probes.push(Probe {
                            piece: Piece::Second,
                            at: along(at, w.out, a),
                            out: h,
                            onward: false,
                            solid,
                            need: Need::Room,
                        });
                    }
                }
            }
            let tab = |at: P, toward: P| tabs_at(vec![place(at, toward)], wall, thickness);
            let stands = [Some(standing(Piece::First, w, wall, &tab, ask)), None];
            let spot = Spot::plain(along(w.at, w.out, -wall), w.out, probes);
            let leaning = |sloped: RunEnd, probes: &mut Vec<Probe>| {
                roots(
                    Piece::First,
                    w,
                    wall,
                    sloped,
                    (length, overlap),
                    &slope,
                    probes,
                );
                // Over the second piece the strip is longer the nearer it is
                // to the cut, and all of it keeps the glue's gap.
                let run = left(w.out);
                for h in [0.5, overlap / 2.0, overlap] {
                    let grown = slope.past_mm([wall + reach, h]).max(0.0);
                    let at = along(w.at, run, sloped.sign() * (length / 2.0 + grown));
                    for (a, solid) in [
                        (-FALL_MM.min(wall), true),
                        (0.75 * ask.gap_mm, false),
                        (reach, false),
                    ] {
                        probes.push(Probe {
                            piece: Piece::Second,
                            at: along(at, w.out, a),
                            out: h,
                            onward: false,
                            solid,
                            need: Need::Room,
                        });
                    }
                }
            };
            spots(spot, stands, grows, |piece, sloped, probes| {
                if piece == Piece::First {
                    leaning(sloped, probes);
                }
            })
        })
        .collect();
    let (want, least) = along_seam(ask, 8);
    Draft {
        kind: Kind::GlueTabs,
        spots,
        pick: Pick::Spread,
        want,
        least,
        apart: length + BETWEEN_MM,
        lay: Lay::Tabs { wall, thickness },
    }
}

/// Lugs on both pieces: the screws go in from the side of `heads`.
fn lugs(walls: &[Wall], wall: f64, heads: Piece, ask: &Ask<'_>) -> Draft {
    let size = ask.lug;
    let (first, second) = if heads == Piece::First {
        (size.clearance_lug_mm, size.insert_lug_mm)
    } else {
        (size.insert_lug_mm, size.clearance_lug_mm)
    };
    let (length, reach) = (size.length_mm, size.reach_mm);
    let slope = Sloped::lug(wall, reach);
    let grows = slope.past_mm([wall, 0.0]);
    let spots = walls
        .iter()
        .filter(|w| straight(ask, w, wall, length, reach))
        .flat_map(|w| {
            let mut probes = Vec::new();
            block(Piece::First, w, wall, length, reach, first, &mut probes);
            block(Piece::Second, w, wall, length, reach, second, &mut probes);
            let screw = beside_wall(w.at, w.out, size.screw_at_mm);
            let side = if heads == Piece::First { -1.0 } else { 1.0 };
            // A head is about twice as wide as its screw; the middle of the
            // lug's reach is two of its diameters.
            let head = size.screw_at_mm[0] / 2.0;
            let rim = (0..8).map(|i| {
                let (sin, cos) = (f64::from(i) * 45.0).to_radians().sin_cos();
                along(
                    screw,
                    [cos, sin],
                    if i % 2 == 0 { head } else { head / 2.0 },
                )
            });
            probes.extend(std::iter::once(screw).chain(rim).map(|at| Probe {
                piece: heads,
                at,
                out: side * (size.clearance_lug_mm + DRIVER_MM),
                onward: true,
                solid: false,
                need: Need::Access,
            }));
            let stands = [(Piece::First, first), (Piece::Second, second)].map(|(piece, deep)| {
                let lug = |at: P, toward: P| lugs_at(vec![place(at, toward)], wall, size, deep);
                Some(standing(piece, w, wall, &lug, ask))
            });
            let spot = Spot::plain(along(w.at, w.out, -wall), w.out, probes);
            spots(spot, stands, grows, |piece, sloped, probes| {
                let deep = if piece == Piece::First { first } else { second };
                roots(piece, w, wall, sloped, (length, deep), &slope, probes);
            })
        })
        .collect();
    let (want, least) = along_seam(ask, 6);
    Draft {
        kind: Kind::ScrewFlange,
        spots,
        pick: Pick::Spread,
        want,
        least,
        apart: length + BETWEEN_MM,
        lay: Lay::Flange {
            heads,
            wall,
            size: size.clone(),
        },
    }
}

/// Glue tabs `thickness` thick at `places`, on the first piece.
fn tabs_at(places: Vec<Place>, wall: f64, thickness: f64) -> What {
    What::Split {
        shape: SplitShape::Tab,
        end: SplitEnd::Plug,
        places,
        length: Some(kind::TAB_LENGTH_MM),
        width: Some(thickness),
        depth: Some(kind::TAB_OVERLAP_MM),
        wall: Some(wall),
        tip: None,
    }
}

/// The lugs of a screw flange `deep` thick at `places`.
fn lugs_at(places: Vec<Place>, wall: f64, size: &LugSize, deep: f64) -> What {
    What::Split {
        shape: SplitShape::Lug,
        end: SplitEnd::Plug,
        places,
        length: Some(size.length_mm),
        width: Some(size.reach_mm),
        depth: Some(deep),
        wall: Some(wall),
        tip: None,
    }
}

/// A place on its own, to ask how a lug or a tab stands there.
fn place(at: P, toward: P) -> Place {
    Place {
        id: "p1".into(),
        at,
        toward,
        sloped: None,
    }
}

/// How what `build` puts beside the wall at `w` stands on `piece` as that
/// prints.
fn standing(
    piece: Piece,
    w: &Wall,
    wall: f64,
    build: &dyn Fn(P, P) -> What,
    ask: &Ask<'_>,
) -> hang::Standing {
    let made = Made {
        piece,
        suffix: String::new(),
        what: build(along(w.at, w.out, -wall), w.out),
    };
    // The rules engine refuses its own sizes only where it refuses the joint
    // as well, which says so then.
    hang::standing(
        &made,
        ask.cut,
        ask.lays[usize::from(piece == Piece::Second)],
    )
    .unwrap_or(hang::Standing {
        sloped: None,
        prints: true,
    })
}

/// The ways to build at the place of `spot`, the best first: with the ends
/// leaning that hang over otherwise, `grows` mm further along the wall, and
/// as it is drawn where there is no room for that. `stands` says how it
/// stands on each piece that gets something there, and `room` adds the probes
/// of an end that leans.
fn spots(
    spot: Spot,
    stands: [Option<hang::Standing>; 2],
    grows: f64,
    room: impl Fn(Piece, RunEnd, &mut Vec<Probe>),
) -> Vec<Spot> {
    let sloped = stands.map(|s| s.and_then(|s| s.sloped));
    let prints = stands.iter().flatten().all(|s| s.prints);
    if sloped == [None; 2] {
        return vec![Spot { prints, ..spot }];
    }
    let mut leaning = Spot {
        sloped,
        grows,
        prints,
        ..spot.clone()
    };
    for (piece, end) in [Piece::First, Piece::Second].into_iter().zip(sloped) {
        // The run goes the other way as the second piece sees it.
        let turned = if piece == Piece::First {
            end
        } else {
            end.map(other_end)
        };
        if let Some(end) = turned {
            room(piece, end, &mut leaning.probes);
        }
    }
    vec![
        leaning,
        Spot {
            prints: false,
            ..spot
        },
    ]
}

fn other_end(end: RunEnd) -> RunEnd {
    match end {
        RunEnd::Start => RunEnd::End,
        RunEnd::End => RunEnd::Start,
    }
}

/// Probes for the end of a block `length` long and `deep` thick beside the
/// wall that leans into it at `end`, in the cut's frame: the wall goes on
/// behind it, as far as the block's root does, so that a wall that curves away
/// leaves no more of the block in the open than its slope. What else stands
/// there may run into the block, since it is the piece's own.
fn roots(
    piece: Piece,
    w: &Wall,
    wall: f64,
    end: RunEnd,
    (length, deep): (f64, f64),
    slope: &Sloped,
    probes: &mut Vec<Probe>,
) {
    let side = if piece == Piece::First { -1.0 } else { 1.0 };
    for h in [0.5, deep] {
        // A plug's profile lies under the face in its own piece.
        let past = slope.past_mm([0.0, -h]);
        for part in [0.5, 1.0] {
            let run = end.sign() * (length / 2.0 + part * past);
            let at = along(along(w.at, left(w.out), run), w.out, -wall);
            probes.push(Probe {
                piece,
                at,
                out: side * h,
                onward: false,
                solid: true,
                need: Need::Room,
            });
        }
    }
}

/// The place `[out of the wall, along it]` from `at` on its surface.
fn beside_wall(at: P, out: P, [away, run]: [f64; 2]) -> P {
    along(along(at, out, away), left(out), run)
}

/// Where the spots lie, each place once: one with an end that leans has a
/// second spot right after it, as it is drawn.
fn places(spots: &[&Spot]) -> Vec<P> {
    let mut places: Vec<P> = spots.iter().map(|spot| spot.at).collect();
    places.dedup();
    places
}

impl Draft {
    /// The probes the worker answers, in the order [`Draft::settle`] reads
    /// them back.
    pub fn probes(&self) -> impl Iterator<Item = &Probe> {
        self.spots.iter().flat_map(|spot| &spot.probes)
    }

    /// The joint on the places that hold. `inside` says for each probe
    /// whether its point lies in the material of its piece.
    pub fn settle(&self, inside: &[bool]) -> Result<Joint, WhyNot> {
        let mut answers = inside.iter();
        let mut held = Vec::new();
        // The place that came furthest says what is missing.
        let mut missing: Option<Need> = None;
        for spot in &self.spots {
            let failed = spot
                .probes
                .iter()
                .filter(|probe| answers.next() != Some(&probe.solid))
                .map(|probe| probe.need)
                .min();
            match failed {
                None => held.push(spot),
                Some(need) => missing = missing.max(Some(need)),
            }
        }
        let mut picked = self.picked(&held);
        // Where as many places print without support, those.
        let prints: Vec<&Spot> = held.iter().copied().filter(|spot| spot.prints).collect();
        if (1..held.len()).contains(&prints.len()) {
            let clean = self.picked(&prints);
            if clean.len() >= picked.len() {
                picked = clean;
            }
        }
        if picked.len() < self.least {
            return Err(match missing.filter(|_| places(&held).len() < self.least) {
                Some(Need::Access) => WhyNot::NoAccess,
                Some(Need::Depth) => WhyNot::NoDepth,
                Some(Need::Room) | None => WhyNot::NoRoom,
            });
        }
        Ok(self.lay(&picked))
    }

    fn picked<'s>(&self, held: &[&'s Spot]) -> Vec<&'s Spot> {
        match &self.pick {
            Pick::All => held.to_vec(),
            Pick::Row { own, way } => self.row(held, own, *way),
            Pick::Spread => self.spread(held),
        }
    }

    /// How much further apart than they have to be two places lie; below zero
    /// they are too near to each other. An end that leans may reach towards
    /// the other place.
    fn spare(&self, p: &Spot, q: &Spot) -> f64 {
        len(sub(p.at, q.at)) - self.apart - p.grows.max(q.grows) + 1e-6
    }

    /// The held place nearest to each of the row's `own`, which is the own
    /// one where that holds, and never too near to one already picked.
    fn row<'s>(&self, held: &[&'s Spot], own: &[P], way: P) -> Vec<&'s Spot> {
        let mut picked: Vec<&Spot> = Vec::new();
        for own in own {
            let free = held
                .iter()
                .copied()
                .filter(|s| picked.iter().all(|p| self.spare(p, s) >= 0.0));
            picked
                .extend(free.min_by(|p, q| len(sub(p.at, *own)).total_cmp(&len(sub(q.at, *own)))));
        }
        picked.sort_by(|p, q| dot(p.at, way).total_cmp(&dot(q.at, way)));
        picked
    }

    /// Up to `want` places as far from each other as they go: the two
    /// furthest apart, then each time the one furthest from all picked.
    fn spread<'s>(&self, held: &[&'s Spot]) -> Vec<&'s Spot> {
        let mut picked: Vec<&Spot> = Vec::new();
        if self.want >= 2 {
            let mut best = (0.0, None);
            for (i, p) in held.iter().enumerate() {
                for q in &held[i + 1..] {
                    let away = len(sub(p.at, q.at));
                    if self.spare(p, q) >= 0.0 && away > best.0 + 1e-6 {
                        best = (away, Some((*p, *q)));
                    }
                }
            }
            if let Some((p, q)) = best.1 {
                picked.extend([p, q]);
            }
        }
        if picked.is_empty() {
            // One place, or room for one only: nearest to the middle of all.
            let places = places(held);
            let count = places.len() as f64;
            let sum = places.iter().fold([0.0, 0.0], |s, at| along(s, *at, 1.0));
            let middle = [sum[0] / count, sum[1] / count];
            picked.extend(
                held.iter()
                    .copied()
                    .min_by(|p, q| len(sub(p.at, middle)).total_cmp(&len(sub(q.at, middle)))),
            );
        }
        while picked.len() < self.want {
            let away = |s: &Spot| {
                picked
                    .iter()
                    .map(|p| len(sub(p.at, s.at)))
                    .fold(f64::INFINITY, f64::min)
            };
            let mut best = (0.0, None);
            for spot in held {
                let far = away(spot);
                let free = picked.iter().all(|p| self.spare(p, spot) >= 0.0);
                if free && far > best.0 + 1e-6 {
                    best = (far, Some(*spot));
                }
            }
            match best.1 {
                Some(spot) => picked.push(spot),
                None => break,
            }
        }
        picked
    }

    /// The features at the `picked` places.
    fn lay(&self, picked: &[&Spot]) -> Joint {
        let places = |at: &dyn Fn(&Spot) -> P| -> Vec<Place> {
            picked
                .iter()
                .enumerate()
                .map(|(i, spot)| Place {
                    id: format!("p{}", i + 1),
                    ..place(at(spot), spot.toward)
                })
                .collect()
        };
        let own = places(&|s| s.at);
        // Beside the wall, each piece's own end leans.
        let leaning = |piece| -> Vec<Place> {
            let own = own.iter().cloned().zip(picked);
            own.map(|(place, spot)| Place {
                sloped: spot.sloped[usize::from(piece == Piece::Second)],
                ..place
            })
            .collect()
        };
        let mut joint = Joint {
            features: Vec::new(),
            count: picked.len(),
            adds_mm: 0.0,
            adds_b_mm: 0.0,
            lug: None,
            loose: None,
        };
        let mut put = |piece, suffix: &str, what| {
            joint.features.push(Made {
                piece,
                suffix: suffix.to_string(),
                what,
            });
        };
        match &self.lay {
            Lay::Split {
                shape,
                length,
                width,
                depth,
                tip,
                reach,
            } => {
                for (piece, suffix, end) in [
                    (Piece::First, "plug", SplitEnd::Plug),
                    (Piece::Second, "socket", SplitEnd::Socket),
                ] {
                    put(
                        piece,
                        suffix,
                        What::Split {
                            shape: *shape,
                            end,
                            places: own.clone(),
                            length: Some(step(*length)),
                            width: Some(*width),
                            depth: *depth,
                            wall: None,
                            tip: *tip,
                        },
                    );
                }
                joint.adds_mm = *reach;
            }
            Lay::Tabs { wall, thickness } => {
                let tabs = tabs_at(leaning(Piece::First), *wall, *thickness);
                put(Piece::First, "tabs", tabs);
                joint.adds_mm = kind::TAB_OVERLAP_MM;
            }
            Lay::Pins { diameter } => {
                for (piece, suffix) in [(Piece::First, "holes_a"), (Piece::Second, "holes_b")] {
                    put(
                        piece,
                        suffix,
                        What::PinHoles {
                            held: piece == Piece::First,
                            places: own.clone(),
                            diameter: *diameter,
                            length: kind::pin_length_mm(*diameter),
                        },
                    );
                }
                joint.loose = Some(Loose::Pin(kind::loose_pin(*diameter)));
            }
            Lay::Dovetail {
                from,
                to,
                depth,
                catch,
            } => {
                for (piece, name, end) in [
                    (Piece::First, "tail", DovetailEnd::Tail),
                    (Piece::Second, "slot", DovetailEnd::Slot),
                ] {
                    for (i, spot) in picked.iter().enumerate() {
                        put(
                            piece,
                            &format!("{name}_{}", i + 1),
                            What::Dovetail {
                                end,
                                from: along(spot.at, spot.toward, *from),
                                to: along(spot.at, spot.toward, *to),
                                depth: *depth,
                                width: None,
                                // Its stop leans, so neither the end of the
                                // slot nor the tail's is a flat roof.
                                sloped: catch.map(|_| RunEnd::End),
                            },
                        );
                    }
                }
                if let Some(Catch { at: [x, y], tip }) = catch {
                    // The strip runs to the right of the way across it.
                    let at = |s: &Spot| along(along(s.at, left(s.toward), -x), s.toward, *y);
                    for (piece, suffix, end) in [
                        (Piece::First, "ridges", SplitEnd::Plug),
                        (Piece::Second, "grooves", SplitEnd::Socket),
                    ] {
                        put(
                            piece,
                            suffix,
                            What::Split {
                                shape: SplitShape::Catch,
                                end,
                                places: places(&at),
                                length: Some(kind::CATCH_LENGTH_MM),
                                width: None,
                                depth: None,
                                wall: None,
                                tip: *tip,
                            },
                        );
                    }
                }
                joint.adds_mm = *depth;
            }
            Lay::BowTie { reach, thickness } => {
                for (piece, name) in [(Piece::First, "slot_a"), (Piece::Second, "slot_b")] {
                    for (i, spot) in picked.iter().enumerate() {
                        put(
                            piece,
                            &format!("{name}{}", i + 1),
                            What::Dovetail {
                                end: DovetailEnd::Slot,
                                from: spot.at,
                                to: along(spot.at, spot.toward, *thickness),
                                depth: *reach,
                                width: Some(*reach),
                                sloped: None,
                            },
                        );
                    }
                }
                joint.loose = Some(Loose::Key(Key {
                    reach_mm: *reach,
                    thickness_mm: *thickness,
                }));
            }
            Lay::Flange { heads, wall, size } => {
                let beside = |s: &Spot, at| beside_wall(along(s.at, s.toward, *wall), s.toward, at);
                let screws = places(&|s| beside(s, size.screw_at_mm));
                let cones = places(&|s| beside(s, size.cone_at_mm));
                let other = match heads {
                    Piece::First => Piece::Second,
                    Piece::Second => Piece::First,
                };
                for (piece, suffix, depth) in [
                    (*heads, "head_lugs", size.clearance_lug_mm),
                    (other, "insert_lugs", size.insert_lug_mm),
                ] {
                    let lugs = lugs_at(leaning(piece), *wall, size, depth);
                    put(piece, suffix, lugs);
                }
                for (piece, suffix, inserts) in
                    [(*heads, "screw_holes", false), (other, "inserts", true)]
                {
                    put(
                        piece,
                        suffix,
                        What::Holes {
                            inserts,
                            places: screws.clone(),
                            thread: size.thread.clone(),
                        },
                    );
                }
                for (piece, suffix, end) in [
                    (*heads, "cones", SplitEnd::Plug),
                    (other, "cone_holes", SplitEnd::Socket),
                ] {
                    put(
                        piece,
                        suffix,
                        What::Split {
                            shape: SplitShape::Cone,
                            end,
                            places: cones.clone(),
                            length: None,
                            width: Some(size.cone_width_mm),
                            depth: None,
                            wall: None,
                            tip: None,
                        },
                    );
                }
                // The cones stand on the lugs the screws go in through: the
                // other lugs are thick enough for a cone's hole.
                match heads {
                    Piece::First => joint.adds_mm = size.cone_height_mm,
                    Piece::Second => joint.adds_b_mm = size.cone_height_mm,
                }
                joint.lug = Some(size.clone());
            }
        }
        joint
    }
}

/// `mm` kept to the micrometre, as the rules engine's sizes are.
pub fn step(mm: f64) -> f64 {
    (mm * 1e3).round() / 1e3
}

#[cfg(test)]
mod tests;
