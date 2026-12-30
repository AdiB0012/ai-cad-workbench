//! Joints between two printed pieces (F-507): which kinds fit the cut they
//! meet on (`suggest_joints@1`), and one of them built on both sides
//! (`add_joint@1`).
//!
//! The geometry worker gives the outlines of the two faces and says which
//! points lie in the material. The rules engine sizes each kind for the cut
//! (`acw_rules::split::kind`, AD-04). The planner here only finds the
//! places ([`plan`]) on the cut ([`section`]), so the worker still gets
//! finished numbers and no language model picks one.
//!
//! A joint is no thing of its own in the model: it is the features it puts
//! into the two parts, so every rule for features holds for it, such as
//! `set_feature` and the fit correction of a single hole (F-904).

use std::collections::BTreeMap;

use acw_checks::Limits;
use acw_checks::orientation::{Lying, turns_over};
use acw_core::fits::Fits;
use acw_core::graph::{FitClass, PinEnd};
use acw_core::{ChangeSet, ProjectState, display};
use acw_rules::fit::FitTable;
use acw_rules::split::kind::{self, Kind, LugSize, PinSize};
use acw_rules::standard;
use serde_json::{Map, Value, json};

use crate::add::{self, Added};
use crate::envelope::Outcome;
use crate::error::{ErrorCode, ToolError};
use crate::geometry::Gate;
use crate::policy::Context;
use crate::tools::Size;
use crate::tools::add_joint::{
    AddJointInput, Bought, Hardware, JointFeatures, JointMeasure, Printed,
};
use crate::tools::add_pin;
use crate::tools::suggest_joints::{
    JointOption, NeedsSupport, Piece, Side, SuggestJointsInput, Suggested, SupportWhy,
    WhyNot as Reason,
};

mod hang;
mod plan;
mod section;

use hang::{Hang, Lay};
use plan::{Ask, Draft, Joint, Key, Loose, Made, What, WhyNot, step};
use section::{Cut, Strip, degrees};
pub(crate) use section::{Outline, P, along};

/// The screw a flange takes when the call names none: the reference car's
/// own size.
const SCREW: &str = "M3";
/// The body a feature without one works on (Appendix B, 4.1).
const MAIN: &str = "main";
/// How far beside the two pieces a key or a pin of its own is drawn.
const ASIDE_MM: f64 = 10.0;

/// The two pieces as a call names them, measured.
struct Meeting {
    a: Outline,
    b: Outline,
    cut: Cut,
    strip: Option<Strip>,
    gap_mm: f64,
    /// The thinnest wall that prints on both pieces' targets.
    wall_mm: f64,
    lug: LugSize,
    /// How each piece lies on the plate as it prints.
    lays: [Lay; 2],
}

impl Meeting {
    /// Measure the two faces, and look up what the joints between them take
    /// from the rules engine.
    fn of(
        gate: &mut Gate,
        model: &ProjectState,
        (a, b): (&Piece, &Piece),
        fit: Option<add_pin::FitClass>,
        screw: Option<&Size>,
    ) -> Result<Self, ToolError> {
        let fit = fit_class(fit);
        let tables = [fit_table(model, "a", a)?, fit_table(model, "b", b)?];
        let gap_mm = tables[0].clearance_mm(fit).max(tables[1].clearance_mm(fit));
        let parts = standard::builtin().map_err(|e| ToolError::denied(e.to_string()))?;
        let limits = [
            Gate::limits_now(model, a.part.as_str())?,
            Gate::limits_now(model, b.part.as_str())?,
        ];
        let wall_mm = limits.iter().map(thinnest_wall).fold(0.0, f64::max);
        let lug = kind::lug(screw.map_or(SCREW, Size::as_str), parts, wall_mm)
            .map_err(|e| ToolError::invalid("screw", e.to_string()))?;
        let outline_a = outline(gate, model, "a", a)?;
        let outline_b = outline(gate, model, "b", b)?;
        if a.part == b.part && outline_a.body == outline_b.body {
            return Err(ToolError::invalid(
                "b.face",
                format!(
                    "a joint connects two pieces, and both faces lie on body {:?} of part {:?}: \
                     name a face of another part, or of another body",
                    outline_a.body,
                    b.part.as_str()
                ),
            )
            .in_part(b.part.as_str()));
        }
        let cut = Cut::new(&outline_a, &outline_b);
        let strip = cut.strip();
        let ([table_a, table_b], [limits_a, limits_b]) = (tables, limits);
        let lays = [
            lay(gate, model, a, &outline_a, limits_a, (table_a, fit))?,
            lay(gate, model, b, &outline_b, limits_b, (table_b, fit))?,
        ];
        Ok(Self {
            a: outline_a,
            b: outline_b,
            cut,
            strip,
            gap_mm,
            wall_mm,
            lug,
            lays,
        })
    }

    /// The pieces that each of `joints` gives something that needs support as
    /// they lie on the plate, and why (F-504). The worker says which slots end
    /// inside their piece, for all of them at once.
    fn needs_support(
        &self,
        gate: &mut Gate,
        model: &ProjectState,
        (a, b): (&Piece, &Piece),
        joints: &[&Joint],
    ) -> Result<Vec<Vec<NeedsSupport>>, ToolError> {
        let [first, second] = &self.lays;
        let mut points: [Points; 2] = Default::default();
        let mut ends = Vec::new();
        for joint in joints {
            let own = hang::slot_ends(joint, [first, second]).map_err(unsized_joint)?;
            for end in &own {
                points[usize::from(end.piece == plan::Piece::Second)]
                    .at
                    .push(self.seen(end.piece, end.at, end.out));
            }
            ends.push(own);
        }
        let mut first = points[0].ask(gate, model, "a", a)?;
        let mut second = points[1].ask(gate, model, "b", b)?;
        let sides = [
            (Side::A, plan::Piece::First, a),
            (Side::B, plan::Piece::Second, b),
        ];
        // Whether each piece prints as well with its top on the plate, asked
        // only once a joint would gain by it.
        let mut turns: [Option<bool>; 2] = [None; 2];
        let mut all = Vec::new();
        for (joint, ends) in joints.iter().zip(ends) {
            let closed: Vec<bool> = ends
                .iter()
                .map(|end| match end.piece {
                    plan::Piece::First => first.next(false),
                    plan::Piece::Second => second.next(false),
                })
                .map(Option::unwrap_or_default)
                .collect();
            let mut needs = Vec::new();
            for ((side, piece, named), (lay, turns)) in
                sides.into_iter().zip(self.lays.iter().zip(&mut turns))
            {
                let why = |lay: &Lay| {
                    hang::needs_support(joint, piece, &self.cut, lay, &closed)
                        .map_err(unsized_joint)
                };
                let Some(hang) = why(lay)? else {
                    continue;
                };
                let turn_over = why(&lay.turned_over())?.is_none()
                    && *turns.get_or_insert_with(|| {
                        let ways = gate.part_orientations(model, named.part.as_str(), true);
                        ways.is_ok_and(|found| found.ways.is_some_and(|ways| turns_over(&ways)))
                    });
                needs.push(NeedsSupport {
                    piece: side,
                    why: match hang {
                        Hang::Below => SupportWhy::Below,
                        Hang::Over => SupportWhy::Over,
                        Hang::WideHole => SupportWhy::WideHole,
                        Hang::NoSlope => SupportWhy::NoSlope,
                    },
                    turn_over,
                });
            }
            all.push(needs);
        }
        Ok(all)
    }

    /// A place `out` of the cut, into the second piece, in the frame of the
    /// face of `piece`.
    fn seen(&self, piece: plan::Piece, at: P, out: f64) -> [f64; 3] {
        let ([u, v], out) = match piece {
            plan::Piece::First => (at, out),
            // The second face looks the other way.
            plan::Piece::Second => (self.cut.to_b.place(at), -out),
        };
        [u, v, out]
    }

    fn ask(&self, count: Option<usize>, flip: bool) -> Ask<'_> {
        Ask {
            cut: &self.cut,
            strip: self.strip.as_ref(),
            gap_mm: self.gap_mm,
            wall_mm: self.wall_mm,
            lug: &self.lug,
            count,
            flip,
            lays: [&self.lays[0], &self.lays[1]],
        }
    }

    /// Settle each kind's drafts with the worker's answers, all asked at
    /// once.
    fn settle(
        &self,
        gate: &mut Gate,
        model: &ProjectState,
        (a, b): (&Piece, &Piece),
        drafts: Vec<Result<Vec<Draft>, WhyNot>>,
    ) -> Result<Vec<Result<Joint, WhyNot>>, ToolError> {
        let mut points: [Points; 2] = Default::default();
        let all = drafts.iter().flatten().flatten();
        for probe in all.flat_map(Draft::probes) {
            let asked = &mut points[usize::from(probe.piece == plan::Piece::Second)];
            let list = if probe.onward {
                &mut asked.onward
            } else {
                &mut asked.at
            };
            list.push(self.seen(probe.piece, probe.at, probe.out));
        }
        let mut first = points[0].ask(gate, model, "a", a)?;
        let mut second = points[1].ask(gate, model, "b", b)?;
        Ok(drafts
            .into_iter()
            .map(|drafts| {
                let mut settled = Err(WhyNot::NoRoom);
                for draft in drafts? {
                    let answers: Vec<bool> = draft
                        .probes()
                        .map(|probe| match probe.piece {
                            plan::Piece::First => first.next(probe.onward),
                            plan::Piece::Second => second.next(probe.onward),
                        })
                        .map(Option::unwrap_or_default)
                        .collect();
                    let next = draft.settle(&answers);
                    // The first draft that holds is the best one; without
                    // one, the reason that came furthest.
                    if settled.is_err() && (next.is_ok() || rank(&next) > rank(&settled)) {
                        settled = next;
                    }
                }
                settled
            })
            .collect())
    }
}

/// How far a draft came before it failed.
fn rank(settled: &Result<Joint, WhyNot>) -> u8 {
    match settled {
        Err(WhyNot::NoAccess) => 2,
        Err(WhyNot::NoDepth) => 1,
        _ => 0,
    }
}

/// The thinnest wall that prints on a piece's target. An imported printer does
/// not say how wide its lines are, so it gets two as wide as its nozzle, the
/// least a wall may be (Hydra Research, "3D Printing Design Rules",
/// <https://www.hydraresearch3d.com/design-rules>, read 2026-12-26).
fn thinnest_wall(limits: &Limits) -> f64 {
    match limits.min_wall_mm {
        Ok(wall_mm) => wall_mm,
        Err(_) => 2.0 * limits.smallest_feature_mm,
    }
}

fn fit_class(fit: Option<add_pin::FitClass>) -> FitClass {
    match fit {
        Some(add_pin::FitClass::Press) => FitClass::Press,
        Some(add_pin::FitClass::Loose) => FitClass::Loose,
        Some(add_pin::FitClass::Sliding) | None => FitClass::Sliding,
    }
}

/// The fit table of the part `piece` names, which every joint's clearance
/// comes from.
fn fit_table(model: &ProjectState, field: &str, piece: &Piece) -> Result<FitTable, ToolError> {
    let part = piece.part.as_str();
    if model.part(part).is_none() {
        return Err(ToolError::invalid(
            format!("{field}.part"),
            format!("there is no part {part:?}"),
        ));
    }
    match Fits::of_part(model, part) {
        Fits::Table { table, .. } => Ok(table),
        Fits::Missing(why) => Err(ToolError::invalid(
            format!("{field}.part"),
            format!("a joint takes its clearance from the part's fit table: {why}"),
        )
        .in_part(part)),
    }
}

/// A query on the piece's face. A name that stands for several faces means
/// all of them, since a cut through a hollow part leaves more than one.
fn query(
    gate: &mut Gate,
    model: &ProjectState,
    field: &str,
    piece: &Piece,
    mut what: Value,
) -> Result<Value, ToolError> {
    let part = piece.part.as_str();
    what["refs"] = json!([{ "face": piece.face, "expect": "all" }]);
    gate.query(model, part, what).map_err(|err| {
        let mut err = match err.code {
            ErrorCode::KernelFailed | ErrorCode::CheckFailed => ToolError::invalid(
                format!("{field}.face"),
                format!("the face could not be measured: {}", err.message),
            ),
            _ => err,
        };
        if err.code == ErrorCode::InvalidInput && err.feature.is_none() {
            err.field = Some(format!("{field}.face"));
        }
        err.in_part(part)
    })
}

fn outline(
    gate: &mut Gate,
    model: &ProjectState,
    field: &str,
    piece: &Piece,
) -> Result<Outline, ToolError> {
    let answer = query(gate, model, field, piece, json!({ "what": "outline" }))?;
    Outline::read(&answer).ok_or_else(|| unreadable("outline"))
}

/// How `piece` lies on the plate as it prints, as its face at the cut sees
/// it. A part that cannot lie on the face it was laid on stands as modeled.
fn lay(
    gate: &mut Gate,
    model: &ProjectState,
    piece: &Piece,
    outline: &Outline,
    limits: Limits,
    (table, fit): (FitTable, FitClass),
) -> Result<Lay, ToolError> {
    let part = piece.part.as_str();
    let rebuilt = gate.rebuilt(model, part)?.unwrap_or_default();
    let (up, plate, top) = Lying::of(&rebuilt).map_or_else(
        |_| ([0.0, 0.0, 1.0], outline.bbox[0][2], outline.bbox[1][2]),
        |lying| (lying.up, lying.min_mm[2], lying.max_mm[2]),
    );
    let rises = |way: [f64; 3]| way[0] * up[0] + way[1] * up[1] + way[2] * up[2];
    Ok(Lay {
        up: [rises(outline.x), rises(outline.y), rises(outline.normal)],
        plate_mm: plate - rises(outline.origin),
        top_mm: top - rises(outline.origin),
        limits,
        table,
        fit,
    })
}

/// The rules engine sized the joint once already, so it cannot refuse its
/// sizes now.
fn unsized_joint(err: acw_rules::Error) -> ToolError {
    ToolError::denied(format!("the joint could not be sized: {err}"))
}

/// What the planner asks the worker about one piece, in the frame of its
/// own face.
#[derive(Default)]
struct Points {
    /// Whether these lie in the material.
    at: Vec<[f64; 3]>,
    /// Whether the lines from these into the piece meet any.
    onward: Vec<[f64; 3]>,
}

/// The worker's answers, in the order of the questions.
struct Answers {
    at: std::vec::IntoIter<bool>,
    onward: std::vec::IntoIter<bool>,
}

impl Answers {
    fn next(&mut self, onward: bool) -> Option<bool> {
        if onward {
            self.onward.next()
        } else {
            self.at.next()
        }
    }
}

impl Points {
    fn ask(
        &self,
        gate: &mut Gate,
        model: &ProjectState,
        field: &str,
        piece: &Piece,
    ) -> Result<Answers, ToolError> {
        let answer = if self.at.is_empty() && self.onward.is_empty() {
            json!({ "inside": [], "onward": [] })
        } else {
            let what = json!({
                "what": "inside", "points_mm": self.at, "onward_mm": self.onward
            });
            query(gate, model, field, piece, what)?
        };
        let list = |key: &str, asked: usize| {
            answer
                .get(key)
                .and_then(Value::as_array)
                .and_then(|list| list.iter().map(Value::as_bool).collect::<Option<Vec<_>>>())
                .filter(|list| list.len() == asked)
                .map(Vec::into_iter)
                .ok_or_else(|| unreadable(key))
        };
        Ok(Answers {
            at: list("inside", self.at.len())?,
            onward: list("onward", self.onward.len())?,
        })
    }
}

/// An answer the core cannot read breaks the protocol, which the tool layer
/// reports as a crashed worker.
fn unreadable(what: &str) -> ToolError {
    ToolError::new(
        ErrorCode::WorkerCrashed,
        format!("the geometry worker's answer to {what:?} is unreadable"),
    )
}

/// `suggest_joints@1`.
pub fn suggest(
    gate: &mut Gate,
    model: &ProjectState,
    input: &SuggestJointsInput,
) -> Result<Outcome, ToolError> {
    let mut outcome = Outcome::measured(&suggested(gate, model, input)?);
    outcome.affected = vec![input.a.part.to_string(), input.b.part.to_string()];
    Ok(outcome)
}

/// Every kind of joint on the cut between the two pieces.
pub(crate) fn suggested(
    gate: &mut Gate,
    model: &ProjectState,
    input: &SuggestJointsInput,
) -> Result<Suggested, ToolError> {
    let pieces = (&input.a, &input.b);
    // With the fit and the screw a joint takes when its call names none.
    let meeting = Meeting::of(gate, model, pieces, None, None)?;
    let (ask, flipped) = (meeting.ask(None, false), meeting.ask(None, true));
    // Each kind, and then those with another side on that one.
    let turned: Vec<Kind> = Kind::ALL.into_iter().filter(|k| plan::flips(*k)).collect();
    let own = Kind::ALL.iter().map(|kind| plan::drafts(*kind, &ask));
    let other = turned.iter().map(|kind| plan::drafts(*kind, &flipped));
    let mut settled = meeting.settle(gate, model, pieces, own.chain(other).collect())?;
    let laid: Vec<&Joint> = settled.iter().flatten().collect();
    let mut needs = meeting
        .needs_support(gate, model, pieces, &laid)?
        .into_iter();
    let other = settled.split_off(Kind::ALL.len());
    let mut joints = Vec::new();
    for (kind, joint) in Kind::ALL.into_iter().zip(settled) {
        let mut out = option(kind, &joint);
        if let Ok(joint) = &joint {
            out.needs_support = needs.next();
            if joint.lug.is_some() {
                let [a, b] = &meeting.lays;
                out.widest_screw = hang::widest_screw(joint, [a, b]).map_err(unsized_joint)?;
            }
        }
        joints.push(out);
    }
    for (kind, joint) in turned.into_iter().zip(other) {
        if joint.is_ok()
            && let Some(out) = joints.iter_mut().find(|j| j.kind.rule() == kind)
        {
            out.needs_support_flipped = needs.next();
        }
    }
    let thickness = meeting.cut.thickness(meeting.strip.as_ref());
    let order = order(meeting.strip.as_ref(), thickness, input.comes_apart);
    let best = |prints: bool| {
        order.iter().find_map(|kind| {
            joints.iter().position(|j| {
                let hangs = j.needs_support.as_ref().is_none_or(|on| !on.is_empty());
                j.kind.rule() == *kind && j.fits && !(prints && hangs)
            })
        })
    };
    // Of the kinds that fit, one that prints on both pieces as they lie.
    if let Some(best) = best(true).or_else(|| best(false)) {
        joints[best].recommended = true;
    }
    Ok(Suggested {
        thickness_mm: step(thickness),
        length_mm: step(meeting.cut.seam(meeting.strip.as_ref())),
        in_place: meeting.cut.in_place,
        joints,
    })
}

fn option(kind: Kind, joint: &Result<Joint, WhyNot>) -> JointOption {
    let facts = kind.facts();
    let mut out = JointOption {
        kind: kind.into(),
        fits: joint.is_ok(),
        recommended: false,
        why_not: None,
        least_mm: None,
        most_mm: None,
        strength: facts.strength,
        comes_apart: facts.comes_apart,
        glue: facts.glue.into(),
        screws: facts.screws,
        avoid: facts.avoid,
        count: None,
        adds_mm: None,
        adds_b_mm: None,
        needs_support: None,
        needs_support_flipped: None,
        widest_screw: None,
    };
    match *joint {
        Ok(ref joint) => {
            out.count = u32::try_from(joint.count).ok();
            out.adds_mm = Some(joint.adds_mm);
            out.adds_b_mm = (joint.adds_b_mm > 0.0).then_some(joint.adds_b_mm);
        }
        Err(why) => {
            out.why_not = Some(match why {
                WhyNot::TooThin { needs_mm } => {
                    out.least_mm = Some(needs_mm);
                    Reason::TooThin
                }
                WhyNot::TooThick { most_mm } => {
                    out.most_mm = Some(most_mm);
                    Reason::TooThick
                }
                WhyNot::NotAStrip => Reason::NotAStrip,
                WhyNot::NoRoom => Reason::NoRoom,
                WhyNot::NoDepth => Reason::NoDepth,
                WhyNot::NoAccess => Reason::NoAccess,
            });
        }
    }
    out
}

/// The kinds in the order they are recommended, for a cut of this form.
///
/// These are agent choices (ACW-112). The first one that fits and prints on
/// both pieces without support is recommended, and where none does, the first
/// that fits (ACW-219). A joint that has to come apart is
/// screwed first, since every printed lock is weaker than its screws. A
/// glued one is chosen by the cut: thin shells take tabs behind the seam,
/// plates a slant or a lap, thick blocks pins, and a wing's section pins or
/// fingers, which keep to its outline.
fn order(strip: Option<&Strip>, thickness: f64, comes_apart: Option<bool>) -> Vec<Kind> {
    /// Thinner than this, a wall is a shell.
    const SHELL_MM: f64 = 3.0;
    /// Thicker than this, a plate is a block.
    const BLOCK_MM: f64 = 15.0;
    let screwed = [
        Kind::ScrewFlange,
        Kind::SlideCatch,
        Kind::Dovetail,
        Kind::BowTie,
        Kind::Puzzle,
    ];
    let wing = strip.is_some_and(|s| !s.even);
    let glued: &[Kind] = match strip {
        Some(_) if wing => &[Kind::Pins, Kind::Finger, Kind::GlueTabs],
        Some(_) if (SHELL_MM..=BLOCK_MM).contains(&thickness) => &[
            Kind::Scarf,
            Kind::Lap,
            Kind::Pins,
            Kind::Finger,
            Kind::GlueTabs,
        ],
        Some(_) if thickness < SHELL_MM => &[Kind::GlueTabs, Kind::Finger, Kind::Lap],
        _ if thickness > BLOCK_MM => &[Kind::Pins, Kind::GlueTabs, Kind::Finger],
        _ => &[Kind::GlueTabs, Kind::Pins],
    };
    match comes_apart {
        Some(true) => screwed.to_vec(),
        Some(false) => glued.to_vec(),
        // Lugs on a wing stand in the air it is made for.
        None if wing => [glued, &screwed].concat(),
        None => [&screwed[..1], glued, &screwed[1..]].concat(),
    }
}

/// `add_joint@1`.
pub fn add(
    gate: &mut Gate,
    model: &ProjectState,
    ctx: &Context,
    input: &AddJointInput,
) -> Result<Outcome, ToolError> {
    let pieces = (&input.a, &input.b);
    let kind = input.kind.rule();
    let meeting = Meeting::of(gate, model, pieces, input.fit, input.screw.as_ref())?;
    let count = input.count.map(|n| n as usize);
    let ask = meeting.ask(count, input.flip.unwrap_or(false));
    let drafts = vec![plan::drafts(kind, &ask)];
    let joint = meeting
        .settle(gate, model, pieces, drafts)?
        .pop()
        .unwrap_or(Err(WhyNot::NoRoom))
        .map_err(|why| ToolError::invalid("kind", refusal(kind, why, count)))?;
    let needs = meeting
        .needs_support(gate, model, pieces, &[&joint])?
        .pop()
        .unwrap_or_default();

    let mut building = Building {
        input,
        ctx,
        after: model.clone(),
        change: ChangeSet::default(),
        ids: BTreeMap::new(),
    };
    for made in &joint.features {
        building.feature(&meeting, made)?;
    }
    let mut print = Vec::new();
    if let Some(loose) = joint.loose {
        print.push(Printed {
            part: building.loose(&meeting, loose)?,
            count: counted(joint.count),
        });
    }
    building.outcome(model, &meeting, &joint, (needs, print))
}

/// Why `kind` cannot be built, for the call that asked for it.
fn refusal(kind: Kind, why: WhyNot, count: Option<usize>) -> String {
    let name = kind.name();
    let ask = "suggest_joints lists the kinds that fit this cut";
    match why {
        WhyNot::TooThin { needs_mm } => {
            format!("a {name} needs a cut at least {needs_mm} mm thick; {ask}")
        }
        WhyNot::TooThick { most_mm } => {
            format!("a {name} is made for a cut at most {most_mm} mm thick; {ask}")
        }
        WhyNot::NotAStrip => format!(
            "a {name} needs a cut that is one straight strip of even thickness, and this one is \
             not; {ask}"
        ),
        WhyNot::NoRoom => match count {
            Some(count) => format!(
                "this cut has no room for a {name} with {count} places; ask for fewer, or leave \
                 count out"
            ),
            None => format!("no place along this cut has room for a {name}; {ask}"),
        },
        WhyNot::NoDepth => {
            format!("the pieces are not deep enough behind this cut for a {name}; {ask}")
        }
        WhyNot::NoAccess => format!(
            "a screwdriver does not reach the screws of a {name} here: each piece has material \
             behind the lugs; {ask}"
        ),
    }
}

fn counted(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// The change an `add_joint` call builds, feature by feature.
struct Building<'a> {
    input: &'a AddJointInput,
    ctx: &'a Context,
    /// The model with every feature so far.
    after: ProjectState,
    change: ChangeSet,
    /// The features added, by part.
    ids: BTreeMap<String, Vec<String>>,
}

impl Building<'_> {
    /// Adds a feature of type `kind` with an add tool's fields.
    fn put(
        &mut self,
        part: &str,
        id: &str,
        kind: &str,
        mut fields: Map<String, Value>,
    ) -> Result<(), ToolError> {
        fields.insert("part".into(), json!(part));
        fields.insert("id".into(), json!(id));
        fields.insert("intent".into(), json!(self.input.intent));
        let Added { change, .. } = add::added(kind, &fields, self.ctx, &self.after)?;
        self.after
            .apply(&change)
            .map_err(crate::core_executor::from_core)?;
        self.change = std::mem::take(&mut self.change).then(&change);
        self.ids
            .entry(part.to_string())
            .or_default()
            .push(id.to_string());
        Ok(())
    }

    /// Adds a planned feature to its piece, in the frame of that piece's
    /// own face.
    fn feature(&mut self, meeting: &Meeting, made: &Made) -> Result<(), ToolError> {
        let cut = &meeting.cut;
        let first = made.piece == plan::Piece::First;
        let (piece, body) = if first {
            (&self.input.a, &meeting.a.body)
        } else {
            (&self.input.b, &meeting.b.body)
        };
        let place = |p: P| -> Value {
            let p = if first { p } else { cut.to_b.place(p) };
            json!(p.map(tidy))
        };
        let turn = |way: P| -> Value {
            let deg = degrees(way);
            let deg = if first { deg } else { cut.to_b.turn(deg) };
            // Six decimals keep the end of a long run to the micrometre.
            json!((deg * 1e6).round() / 1e6 % 360.0)
        };
        let points = |places: &[plan::Place]| -> Value {
            places
                .iter()
                .map(|p| json!({ "id": p.id, "at_mm": place(p.at) }))
                .collect()
        };
        let fit = json!(fit_class(self.input.fit));
        let mut fields = json!({
            // An earlier feature of the joint may have cut the face in two.
            "on": { "face": piece.face, "expect": "all" },
        });
        if body != MAIN {
            fields["body"] = json!(body);
        }
        let kind = match &made.what {
            What::Split {
                shape,
                end,
                places,
                length,
                width,
                depth,
                wall,
                tip,
            } => {
                fields["shape"] = json!(shape);
                fields["end"] = json!(end);
                fields["at"] = places
                    .iter()
                    .map(|p| {
                        let mut point = json!({
                            "id": p.id, "at_mm": place(p.at), "toward_deg": turn(p.toward)
                        });
                        if let Some(end) = p.sloped {
                            point["sloped"] = json!(end);
                        }
                        point
                    })
                    .collect();
                for (key, value) in [
                    ("length_mm", length),
                    ("width_mm", width),
                    ("depth_mm", depth),
                    ("wall_mm", wall),
                    ("tip_mm", tip),
                ] {
                    if let Some(value) = value {
                        fields[key] = json!(step(*value));
                    }
                }
                if *shape != acw_core::graph::SplitShape::Lug {
                    fields["fit"] = fit;
                }
                "split_joint"
            }
            What::PinHoles {
                held,
                places,
                diameter,
                length,
            } => {
                fields["at"] = points(places);
                fields["end"] = json!(PinEnd::Hole);
                fields["diameter_mm"] = json!(diameter);
                fields["length_mm"] = json!(length);
                fields["fit"] = if *held { json!(FitClass::Press) } else { fit };
                "alignment_pin"
            }
            What::Dovetail {
                end,
                from,
                to,
                depth,
                width,
                sloped,
            } => {
                fields["from_mm"] = place(*from);
                fields["to_mm"] = place(*to);
                fields["end"] = json!(end);
                fields["depth_mm"] = json!(depth);
                if let Some(width) = width {
                    fields["width_mm"] = json!(width);
                }
                if let Some(end) = sloped {
                    fields["sloped"] = json!(end);
                }
                fields["fit"] = fit;
                "dovetail"
            }
            What::Holes {
                inserts,
                places,
                thread,
            } => {
                fields["at"] = points(places);
                fields["kind"] = json!(if *inserts { "heat_insert" } else { "clearance" });
                fields["size"] = json!(thread);
                "hole"
            }
        };
        let id = format!("{}_{}", self.input.id, made.suffix);
        let part = piece.part.to_string();
        match fields {
            Value::Object(fields) => self.put(&part, &id, kind, fields),
            _ => Err(ToolError::denied("the joint could not be written")),
        }
    }

    /// Adds the bow-tie key, or the loose pin, as a part of its own, drawn
    /// beside the two pieces as it prints and made for the same target as
    /// the first, and gives its id.
    fn loose(&mut self, meeting: &Meeting, loose: Loose) -> Result<String, ToolError> {
        let word = match loose {
            Loose::Key(_) => "key",
            Loose::Pin(_) => "pin",
        };
        let part = format!("{}_{word}", self.input.id);
        if self.after.part(&part).is_some() {
            return Err(ToolError::invalid(
                "id",
                format!(
                    "the joint's {word} would be part {part:?}, and there is one already; pick \
                     another id"
                ),
            ));
        }
        // Two parts never share a name, and this one is called after its id.
        let name = display::from_id(&part);
        if let Some(other) = display::taken(&self.after, &part, &name) {
            return Err(ToolError::invalid(
                "id",
                format!(
                    "the joint's {word} would be called {name:?}, as part {other:?} is; pick \
                     another id"
                ),
            ));
        }
        let mut graph = json!({
            "schema_version": acw_core::graph::SCHEMA_VERSION,
            "part": part,
            "bodies": [],
            "features": [],
        });
        if let Some(target) = self.after.own_target(self.input.a.part.as_str()) {
            graph["target"] = json!(target);
        }
        let empty = ChangeSet::default().set_part(&part, graph);
        self.after
            .apply(&empty)
            .map_err(crate::core_executor::from_core)?;
        self.change = std::mem::take(&mut self.change).then(&empty);

        let (a, b) = (meeting.a.bbox, meeting.b.bbox);
        let beside = a[1][0].max(b[1][0]) + ASIDE_MM;
        let y = tidy(((a[0][1] + a[1][1]) / 2.0).round());
        let (plane, entities, long) = match loose {
            Loose::Key(key) => {
                let x = tidy((beside + key.reach_mm).ceil());
                (
                    json!({ "plane": "XY" }),
                    key_outline(key, [x, y]),
                    key.thickness_mm,
                )
            }
            // Drawn on XZ, whose normal looks along -Y: the pin lies on its
            // flat, along Y, with its middle at `y`.
            Loose::Pin(pin) => {
                let x = tidy((beside + pin.diameter_mm / 2.0).ceil());
                (
                    json!({ "plane": "XZ", "offset_mm": tidy(-y - pin.length_mm / 2.0) }),
                    pin_outline(pin, x),
                    pin.length_mm,
                )
            }
        };
        let mut sketch = Map::new();
        sketch.insert("on".into(), plane);
        sketch.insert("entities".into(), entities);
        self.put(&part, "outline", "sketch", sketch)?;
        let mut extrude = Map::new();
        extrude.insert("profile".into(), json!("outline"));
        extrude.insert("distance_mm".into(), json!(long));
        extrude.insert("operation".into(), json!("new"));
        self.put(&part, word, "extrude", extrude)?;
        Ok(part)
    }

    /// The call's result: the change, what it added to which part, and what
    /// it takes. A clearance from a default fit table is flagged once for
    /// each part (F-501).
    fn outcome(
        self,
        model: &ProjectState,
        meeting: &Meeting,
        joint: &Joint,
        (needs_support, print): (Vec<NeedsSupport>, Vec<Printed>),
    ) -> Result<Outcome, ToolError> {
        let count = counted(joint.count);
        let mut buy = Vec::new();
        if let Some(lug) = &joint.lug {
            let parts = standard::builtin().map_err(|e| ToolError::denied(e.to_string()))?;
            let insert = parts
                .insert(&lug.thread)
                .map_err(|e| ToolError::invalid("screw", e.to_string()))?
                .0;
            buy = vec![
                Bought {
                    what: Hardware::Screw,
                    size: format!("{}x{}", lug.thread, lug.screw_length_mm),
                    count,
                },
                Bought {
                    what: Hardware::HeatInsert,
                    size: insert.to_string(),
                    count,
                },
            ];
        }
        let mut fit_sources = Vec::new();
        let mut warnings = Vec::new();
        let values = self.after.params().evaluate();
        for (part, ids) in &self.ids {
            // Without a request, the gate refuses the change and says why.
            let Ok(Some(build)) = acw_core::rebuild::part_build(&self.after, part, &values) else {
                continue;
            };
            for used in build.fits.iter().filter(|f| ids.contains(&f.feature)) {
                if !fit_sources.contains(&used.fit_source) {
                    fit_sources.push(used.fit_source.clone());
                }
            }
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            let first = build
                .fits
                .iter()
                .find(|f| !f.is_calibrated() && ids.contains(&f.feature.as_str()));
            if let Some(first) = first {
                warnings.extend(add::fit_warning(
                    model,
                    part,
                    &first.feature,
                    &self.change,
                    &ids,
                ));
            }
        }
        let mut outcome = Outcome::measured(&JointMeasure {
            kind: self.input.kind,
            count,
            in_place: meeting.cut.in_place,
            adds_mm: joint.adds_mm,
            adds_b_mm: (joint.adds_b_mm > 0.0).then_some(joint.adds_b_mm),
            needs_support,
            glue: self.input.kind.rule().facts().glue.into(),
            added: self
                .ids
                .iter()
                .map(|(part, features)| JointFeatures {
                    part: part.clone(),
                    features: features.clone(),
                })
                .collect(),
            buy,
            print,
            fit_sources,
        });
        outcome.warnings = warnings;
        outcome.change = serde_json::to_value(&self.change).ok();
        outcome.affected = self.ids.into_keys().collect();
        Ok(outcome)
    }
}

/// `mm` to the micrometre, and no minus zero.
fn tidy(mm: f64) -> f64 {
    step(mm) + 0.0
}

/// The outline of a bow-tie key round `at`, narrow in its middle.
fn key_outline(key: Key, [x, y]: P) -> Value {
    let reach = key.reach_mm;
    let (waist, end) = (reach / 2.0, plan::key_width_mm(reach) / 2.0);
    let corners = [
        (0.0, -waist),
        (reach, -end),
        (reach, end),
        (0.0, waist),
        (-reach, end),
        (-reach, -end),
    ];
    let sides = ["flank_a", "end_a", "flank_b", "flank_c", "end_b", "flank_d"];
    sides
        .iter()
        .enumerate()
        .map(|(i, side)| {
            let at = |(dx, dy): (f64, f64)| [step(x + dx), step(y + dy)];
            json!({
                "id": side,
                "line": {
                    "from_mm": at(corners[i]),
                    "to_mm": at(corners[(i + 1) % corners.len()]),
                }
            })
        })
        .collect()
}

/// The section of a loose pin that lies on its flat, `x` along the plate.
fn pin_outline(pin: PinSize, x: f64) -> Value {
    let r = pin.diameter_mm / 2.0;
    let half = step((r * r - pin.flat_mm * pin.flat_mm).sqrt());
    let (from, to) = ([step(x - half), 0.0], [step(x + half), 0.0]);
    json!([
        { "id": "flat", "line": { "from_mm": from, "to_mm": to } },
        { "id": "round", "arc": { "from_mm": to, "to_mm": from,
                                  "through_mm": [x, step(pin.flat_mm + r)] } },
    ])
}
