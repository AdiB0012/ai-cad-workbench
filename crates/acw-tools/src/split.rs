//! `split_part@1`: a part that is too big for its printer, printed in pieces
//! (F-803, F-507; architecture, "Split parts"; Appendix B, section 2). Hand
//! edits, the agent and MCP clients run the same code (F-902).
//!
//! The core works out what each piece is made of ([`acw_core::pieces`]). This
//! module decides where the part is cut ([`plan`]), lays each piece on the
//! plate the best way it can lie, joins the pieces that meet
//! ([`crate::joints`]) and engraves a number on each ([`number`]). All of it
//! is one change, and the numbers come from the rules engine and the worker
//! (AD-04).
//!
//! **An edit of the whole part changes its pieces in the same step.** Their
//! joints were laid out on the cut as it was, so where the edit changes what
//! a cut leaves, the joints there are laid out again ([`renewed`]), and a
//! number whose face went gets another one.

use std::collections::{BTreeMap, BTreeSet};

use acw_checks::orientation::Lying;
use acw_core::pieces::{self, Joined, MOST_CUTS, NUMBER, PIECE, PieceOf, SPLIT, Split};
use acw_core::{ChangeSet, Dimension, ProjectState, Why, display, names};
use acw_print::VolumeVerdict;
use acw_rules::orientation::Axis;
use serde::Serialize;
use serde_json::{Value, json};

use crate::add::feature_record;
use crate::assembly::record;
use crate::core_executor::from_core;
use crate::edit::{input_quantity, to_graph};
use crate::envelope::{Outcome, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::geometry::{Gate, lasting, part_size};
use crate::joints::{self, Outline};
use crate::orientation;
use crate::policy::Context;
use crate::references::is_made;
use crate::tools::Call;
use crate::tools::add_joint::{AddJointInput, Bought, JointMeasure, Printed};
use crate::tools::split_part::{
    CutAt, CutMade, JointMade, PrintedPiece, SplitMeasure, SplitPartInput, Within,
};
use crate::tools::suggest_joints::{JointKind, SuggestJointsInput, Suggested};
use crate::types::{BaseAxis, Id};

mod keep;
mod number;
mod plan;

use plan::{BadCut, Corners, Measure, NoPlan, Plan, Plane, Region, Station};

/// A face no longer than this along the axis of a cut is a detail that the
/// cut goes round, such as a hole, a boss or a rib.
const SMALL_MM: f64 = 40.0;
/// What stays between a cut and a detail: room for the ring of a joint's
/// hole.
const CLEAR_MM: f64 = 3.0;
/// Two pieces that share a seam shorter or thinner than this only touch.
const SEAM_MM: f64 = 1.0;
/// Two borders of a cut are one within this.
const SAME_MM: f64 = 1e-3;
/// How often a plan makes its pieces shorter when their joints do not fit.
const TRIES: usize = 3;

fn invalid(field: impl Into<String>, message: impl Into<String>) -> ToolError {
    ToolError::invalid(field, message)
}

fn because(mut err: ToolError, why: Why) -> ToolError {
    err.why = Some(why);
    err
}

/// The refusal of a change to what `part`, a piece of `whole`, takes from it.
pub(crate) fn change_the_whole(field: &str, part: &str, whole: &str) -> ToolError {
    let err = invalid(
        field,
        format!(
            "{part} is a piece of {whole} and takes its shape from there: make the change in \
             {whole}, and its pieces get it in the same step"
        ),
    )
    .in_part(part)
    .at_reference(whole);
    because(
        err,
        Why::PieceOf {
            whole: whole.to_string(),
        },
    )
}

/// The refusal to delete `part`, a piece of `whole`.
pub(crate) fn goes_with_the_split(part: &str, whole: &str) -> ToolError {
    because(
        invalid(
            "part",
            format!(
                "{part} is a piece of {whole}: take the split back with split_part and no cuts, \
                 or delete {whole}"
            ),
        )
        .in_part(part)
        .at_reference(whole),
        Why::PieceOf {
            whole: whole.to_string(),
        },
    )
}

/// The tools that are about one part on the plate.
const ON_THE_PLATE: [&str; 8] = [
    "check_printability",
    "export_slicer_3mf",
    "open_in_slicer",
    "optimize_part",
    "record_print",
    "score_orientations",
    "set_orientation",
    "start_print",
];

/// Refuses a call that takes a part that is printed in pieces to the plate:
/// its pieces go there.
pub(crate) fn lies_on_the_plate(call: &Call, model: &ProjectState) -> Result<(), ToolError> {
    if !(ON_THE_PLATE.contains(&call.spec().name) && any(model)) {
        return Ok(());
    }
    let input = call.input();
    let part = input["part"].as_str().unwrap_or_default();
    if !pieces::is_split(model, part) {
        return Ok(());
    }
    Err(in_pieces(model, part))
}

/// The refusal of what takes one part on the plate for `part`, which is
/// printed in pieces.
pub(crate) fn in_pieces(model: &ProjectState, part: &str) -> ToolError {
    let pieces: Vec<String> = pieces::of(model, part)
        .into_iter()
        .map(Into::into)
        .collect();
    because(
        invalid(
            "part",
            format!(
                "{part} is printed in pieces: name one of {}",
                pieces.join(", ")
            ),
        )
        .in_part(part),
        Why::InPieces { pieces },
    )
}

/// Refuses a call that treats a piece, or a loose pin or key between two, as
/// a part to stand in the assembly or to mirror: the whole part does that for
/// it. A joint that is laid out again may do without its pin.
pub(crate) fn stands_for_itself(call: &Call, model: &ProjectState) -> Result<(), ToolError> {
    let (field, part) = match call {
        Call::PlacePart(input) => ("part", input.part.as_str()),
        Call::MirrorPart(input) => match &input.of {
            Some(of) => ("of", of.as_str()),
            None => return Ok(()),
        },
        _ => return Ok(()),
    };
    match pieces::stands_for(model, part) {
        None => Ok(()),
        Some(whole) => Err(because(
            invalid(
                field,
                format!(
                    "{part} is only there to print {whole} in pieces, and {whole} stands for \
                     it: name {whole}"
                ),
            )
            .in_part(part)
            .at_reference(whole),
            Why::PieceOf {
                whole: whole.to_string(),
            },
        )),
    }
}

/// `split_part@1`.
pub(crate) fn split(
    gate: &mut Gate,
    model: &ProjectState,
    ctx: &Context,
    input: &SplitPartInput,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    to_split(model, part)?;
    if input.cuts.as_ref().is_some_and(|cuts| cuts.0.is_empty()) {
        return take_back(model, ctx, input);
    }
    let rebuilt = gate.rebuilt(model, part)?.unwrap_or_default();
    let corners = corners(&rebuilt)
        .ok_or_else(|| invalid("part", format!("{part} has no body to cut yet")).in_part(part))?;
    let mut making = Making {
        gate,
        model,
        ctx,
        input,
    };
    let made = match &input.cuts {
        Some(cuts) => {
            let (planes, at) = making.planes(&cuts.0)?;
            let plan = plan::given(&mut making, corners, planes)
                .map_err(|bad| making.bad(bad, &cuts.0))?;
            making.make(&plan, &at)?
        }
        None => making.planned(corners)?,
    };
    Ok(made.outcome(model, part))
}

/// Refuses what cannot be split: another part's piece or pin, and what
/// nobody prints.
fn to_split(model: &ProjectState, part: &str) -> Result<(), ToolError> {
    if model.part(part).is_none() {
        return Err(invalid("part", format!("there is no part {part:?}")));
    }
    if let Some(whole) = pieces::stands_for(model, part) {
        return Err(change_the_whole("part", part, whole));
    }
    if !is_made(model, part) {
        return Err(invalid(
            "part",
            format!("{part} is bought or only a model to design around, and nobody prints it"),
        )
        .in_part(part));
    }
    Ok(())
}

/// The box round the bodies of a rebuilt part.
fn corners(rebuilt: &Value) -> Option<Corners> {
    let (_, bbox) = part_size(rebuilt)?;
    let corner = |key: &str| crate::geometry::point(&bbox[key]);
    Some([corner("min")?, corner("max")?])
}

/// The pieces a call makes, and what it takes to.
struct Making<'a> {
    gate: &'a mut Gate,
    model: &'a ProjectState,
    ctx: &'a Context,
    input: &'a SplitPartInput,
}

impl Measure for Making<'_> {
    fn stations(
        &mut self,
        region: &Region,
        axis: Axis,
        places: &[f64],
    ) -> Result<Vec<Station>, ToolError> {
        let what = json!({
            "what": "cuts",
            "across": axis,
            "at_mm": places,
            "between_mm": region.ends,
            "small_mm": SMALL_MM,
            "clear_mm": CLEAR_MM,
        });
        let answer = self
            .gate
            .query(self.model, self.input.part.as_str(), what)?;
        let (_, stations) = plan::read(&answer).ok_or_else(|| {
            ToolError::new(
                ErrorCode::WorkerCrashed,
                "the geometry worker's answer about the cuts is unreadable",
            )
        })?;
        Ok(stations)
    }
}

/// What a joint at a cut should be, where somebody said so.
#[derive(Debug, Clone, Default, PartialEq)]
struct Wish {
    kind: Option<JointKind>,
    screw: Option<String>,
    count: Option<u32>,
    flip: bool,
    /// The place of the cut in the call, for its error.
    cut: Option<usize>,
}

/// How each cut is written in the part's file.
type Written = BTreeMap<String, (String, Wish)>;

impl Making<'_> {
    fn part(&self) -> &str {
        self.input.part.as_str()
    }

    /// The cuts of the call, each where it lies now.
    fn planes(&self, cuts: &[CutAt]) -> Result<(Vec<Plane>, Written), ToolError> {
        let values = self.model.params().evaluate();
        let mut planes = Vec::new();
        let mut written = Written::new();
        for (n, cut) in cuts.iter().enumerate() {
            let field = format!("cuts[{n}].at_mm");
            let given = serde_json::to_value(&cut.at_mm).unwrap_or_default();
            let text = to_graph("at_mm", &given);
            let text = text.as_str().unwrap_or_default();
            let at_mm = values.resolve(text, Dimension::LENGTH).map_err(|err| {
                let refused = invalid(&field, err.to_string());
                match Why::of(&err) {
                    Some(why) => because(refused, why),
                    None => refused,
                }
            })?;
            planes.push(Plane {
                id: cut.id.to_string(),
                axis: axis(cut.across),
                at_mm,
                within: (cut.within.iter().flat_map(|w| w.iter()))
                    .map(|w| (w.cut.to_string(), w.side.into()))
                    .collect(),
            });
            let wish = Wish {
                kind: cut.joint,
                screw: cut.screw.as_ref().map(|size| size.as_str().to_string()),
                count: cut.count,
                flip: cut.flip.unwrap_or(false),
                cut: Some(n),
            };
            written.insert(cut.id.to_string(), (text.to_string(), wish));
        }
        Ok((planes, written))
    }

    /// What is wrong with a cut of the call.
    fn bad(&self, bad: BadCut, cuts: &[CutAt]) -> ToolError {
        let name = |n: usize| cuts.get(n).map_or("", |cut| cut.id.as_str()).to_string();
        let err = match bad {
            BadCut::Misses(n) => because(
                invalid(
                    format!("cuts[{n}].at_mm"),
                    format!("the cut {} meets nothing of the part there", name(n)),
                ),
                Why::CutMisses,
            ),
            BadCut::Loose(n, lumps) => because(
                invalid(
                    format!("cuts[{n}].at_mm"),
                    format!(
                        "the cut {} would leave a piece in {lumps} lumps that nothing holds \
                         together; move it, or cut the part across another axis",
                        name(n)
                    ),
                ),
                Why::CutLoose,
            ),
            BadCut::TooMany => invalid(
                "cuts",
                format!("a part falls into {} pieces at the most", plan::MOST_PIECES),
            ),
            BadCut::Failed(err) => return err,
        };
        err.in_part(self.part())
    }

    /// The part cut where the app thinks best. The ends of the joints make a
    /// piece longer, so when one does not fit with them, the pieces are
    /// planned shorter.
    fn planned(&mut self, corners: Corners) -> Result<Made, ToolError> {
        let part = self.part().to_string();
        let (_, target) = Gate::target_of(self.model, &part)?;
        let usable = target.printer.usable;
        let mut room_mm = 0.0;
        for left in (0..TRIES).rev() {
            let plan = plan::plan(self, &usable, corners, room_mm).map_err(|none| match none {
                NoPlan::Failed(err) => err,
                NoPlan::TooMany => invalid(
                    "part",
                    format!(
                        "{part} takes more than {MOST_CUTS} cuts; make it smaller, or in several \
                         parts"
                    ),
                )
                .in_part(&part),
                NoPlan::NoCut => because(
                    invalid(
                        "part",
                        format!(
                            "no cut leaves {part} in pieces that fit and hold together; name \
                             the cuts yourself"
                        ),
                    )
                    .in_part(&part),
                    Why::NoCut,
                ),
            })?;
            if plan.planes.is_empty() {
                return Err(because(
                    invalid(
                        "part",
                        format!(
                            "{part} has a way to lie on the plate in one piece: \
                             score_orientations finds it. Name cuts to split it all the same"
                        ),
                    )
                    .in_part(&part),
                    Why::FitsWhole,
                ));
            }
            let written = plan
                .planes
                .iter()
                .map(|p| (p.id.clone(), (format!("{} mm", p.at_mm), Wish::default())))
                .collect();
            let made = self.make(&plan, &written)?;
            if left == 0 || made.adds_mm <= room_mm || made.pieces.iter().all(|p| p.fits) {
                return Ok(made);
            }
            room_mm = made.adds_mm;
        }
        Err(ToolError::denied("the pieces were never planned"))
    }

    /// The pieces of `plan`, each laid down, joined and numbered.
    fn make(&mut self, plan: &Plan, written: &Written) -> Result<Made, ToolError> {
        let part = self.part().to_string();
        let said = self.input.intent.as_ref();
        let said = said.map_or("Printed in pieces that fit the plate", |i| i.as_str());
        let old = keep::before(self.model, &part);
        let corners = corners(&self.gate.rebuilt(self.model, &part)?.unwrap_or_default());
        let new = keep::matched(&old, &plan.regions, &corners.unwrap_or_default());
        let ids = ids(self.model, self.input, &old, &new)?;
        let mut after = self.model.clone();
        let change = self.cut(plan, written, (&old, &new, &ids), said)?;
        after.apply(&change).map_err(from_core)?;

        let states = (self.model, &mut after);
        let own = (&new[..], &plan.regions[..], &ids[..]);
        let mut made = Made {
            warnings: keep::features(self.gate, states, &part, &old, own)?,
            ..Made::default()
        };
        // A piece that was there before may lie as somebody chose.
        let laid_here: BTreeSet<&String> = (ids.iter())
            .filter(|id| !orientation::is_chosen(&after, id))
            .collect();
        for id in &ids {
            lay(self.gate, &mut after, id, false)?;
        }
        let mut joints: Vec<Joined> = Vec::new();
        let mut refusals = Vec::new();
        for (i, j, cut) in plan::meetings(plan) {
            let wish = written.get(&cut).map(|(_, wish)| wish.clone());
            let ask = Ask {
                whole: &part,
                id: joint_id(&part, [new[i].number, new[j].number]),
                cut,
                between: [&ids[i], &ids[j]],
                wish: wish.unwrap_or_default(),
                named: true,
            };
            let Joint {
                joined,
                result,
                refused,
            } = ask.join(self.gate, &mut after, self.ctx, said)?;
            made.warnings.extend(result.warnings);
            refusals.extend(refused.map(|err| (ask.cut.clone(), err)));
            if let Some((joined, measure)) = joined {
                made.adds_mm = made
                    .adds_mm
                    .max(measure.adds_mm)
                    .max(measure.adds_b_mm.unwrap_or(0.0));
                made.joints.push(JointMade {
                    cut: joined.cut.clone(),
                    between: joined.between.clone(),
                    kind: measure.kind,
                    count: measure.count,
                });
                made.print.extend(measure.print);
                made.fit_sources.extend(measure.fit_sources);
                for bought in measure.buy {
                    match (made.buy.iter_mut())
                        .find(|b| b.what == bought.what && b.size == bought.size)
                    {
                        Some(known) => known.count += bought.count,
                        None => made.buy.push(bought),
                    }
                }
                joints.push(joined);
            }
        }
        // A joint that was asked for goes between two of the pieces at least.
        let nowhere = |cut: &str| !joints.iter().any(|joint| joint.cut == cut);
        if let Some((_, err)) = refusals.into_iter().find(|(cut, _)| nowhere(cut)) {
            return Err(err);
        }
        write_joints(&mut after, &part, &joints)?;
        // A lug of a joint may stand out of the face a piece was to lie on, or
        // ask for support there.
        for id in &ids {
            lay(self.gate, &mut after, id, laid_here.contains(id))?;
        }
        for (number, id) in new.iter().map(|new| new.number).zip(&ids) {
            let numbered = number::engrave(self.gate, &mut after, self.ctx, (id, number), said)?;
            if numbered.is_none() {
                made.warnings.push(no_number(id));
            }
            let printed = self.printed(&after, id, number, numbered)?;
            if !printed.fits {
                made.warnings.push(
                    Warning::new("PIECE_TOO_BIG")
                        .in_part(id)
                        .at_reference(part.clone())
                        .saying(format!("{id} is still too big for its printer")),
                );
            }
            made.pieces.push(printed);
        }
        made.pieces.sort_by_key(|piece| piece.number);
        made.cuts = plan
            .planes
            .iter()
            .map(|p| CutMade {
                id: p.id.clone(),
                across: base_axis(p.axis),
                at_mm: p.at_mm,
                within: within(&p.within),
            })
            .collect();
        made.after = after;
        Ok(made)
    }

    /// The change that cuts the part: where it is cut, and its pieces without
    /// a feature of their own.
    fn cut(
        &self,
        plan: &Plan,
        written: &Written,
        (old, new, ids): (&[keep::Old], &[keep::New], &[String]),
        said: &str,
    ) -> Result<ChangeSet, ToolError> {
        let (model, part) = (self.model, self.part());
        let mut change = ChangeSet::default();
        let left: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
        let gone = of_the_split(model, part)
            .into_iter()
            .filter(|id| !left.contains(id.as_str()));
        let gone: Vec<String> = gone.collect();
        change = without(change, model, &gone);
        let split = Split {
            cuts: plan
                .planes
                .iter()
                .map(|plane| pieces::Cut {
                    id: plane.id.clone(),
                    across: plane.axis,
                    at: (written.get(&plane.id)).map_or(String::new(), |(at, _)| at.clone()),
                    within: plane.within.clone(),
                    named: (written.get(&plane.id)).is_some_and(|(_, wish)| wish.cut.is_some()),
                })
                .collect(),
            joints: Vec::new(),
        };
        let whole = model
            .part(part)
            .ok_or_else(|| invalid("part", format!("there is no part {part:?}")))?;
        let mut whole = whole.clone();
        whole[SPLIT] = json!(split);
        change = change.set_part(part, whole);

        let why = feature_record(model, part, SPLIT);
        let mut intent = record(Some(part), said, self.ctx);
        intent.feature = Some(SPLIT.to_string());
        change = change.add_intent(&why, intent);
        for ((new, id), region) in new.iter().zip(ids).zip(&plan.regions) {
            let link = PieceOf {
                of: part.to_string(),
                number: new.number,
                sides: region.sides.clone(),
                intent: why.clone(),
            };
            let mut graph = pieces::graph(id, "", &link);
            if let Some(was) = new.was
                && let Some(fields) = old[was].graph.as_object()
            {
                for (key, value) in fields {
                    if graph.get(key).is_none() || key == "name" {
                        graph[key] = value.clone();
                    }
                }
            }
            change = change.set_part(id, graph);
        }
        Ok(change)
    }

    /// What a finished piece is like on the plate.
    fn printed(
        &mut self,
        after: &ProjectState,
        id: &str,
        number: u32,
        numbered: Option<String>,
    ) -> Result<PrintedPiece, ToolError> {
        let (_, target) = Gate::target_of(after, id)?;
        let rebuilt = self.gate.rebuilt(after, id)?.unwrap_or_default();
        let size_mm = Lying::of(&rebuilt)
            .map_err(|err| invalid("part", err.to_string()).in_part(id))?
            .size_mm();
        let verdict = target.printer.usable.fit(size_mm).verdict;
        Ok(PrintedPiece {
            part: id.to_string(),
            number,
            numbered,
            size_mm: size_mm.map(|mm| (mm * 1e3).round() / 1e3),
            fits: verdict != VolumeVerdict::TooBig,
        })
    }
}

fn axis(axis: BaseAxis) -> Axis {
    match axis {
        BaseAxis::X => Axis::X,
        BaseAxis::Y => Axis::Y,
        BaseAxis::Z => Axis::Z,
    }
}

fn base_axis(axis: Axis) -> BaseAxis {
    match axis {
        Axis::X => BaseAxis::X,
        Axis::Y => BaseAxis::Y,
        Axis::Z => BaseAxis::Z,
    }
}

/// The sides of earlier cuts that a cut is kept to, as the tool takes them.
fn within(sides: &BTreeMap<String, pieces::Side>) -> Vec<Within> {
    (sides.iter())
        .filter_map(|(cut, side)| {
            Some(Within {
                cut: serde_json::from_value(json!(cut)).ok()?,
                side: (*side).into(),
            })
        })
        .collect()
}

/// The cuts of `part` as `split_part` takes them, so that this call would
/// leave it as it is: each where its file says, with the joint that somebody
/// named for it. Empty for a part that is not split.
pub fn cuts_of(model: &ProjectState, part: &str) -> Vec<CutAt> {
    let split = model.part(part).and_then(Split::read).unwrap_or_default();
    let cut = |cut: &pieces::Cut| {
        let mut asked = json!({
            "id": cut.id,
            "across": base_axis(cut.across),
            "at_mm": input_quantity(&json!(cut.at), "mm"),
        });
        let sides = within(&cut.within);
        if !sides.is_empty() {
            asked["within"] = json!(sides);
        }
        // What the user asked at a cut goes for each two pieces that meet there.
        let mut there = split.joints.iter().filter(|joint| joint.cut == cut.id);
        if let Some(joint) = there.find(|joint| joint.named) {
            asked["joint"] = json!(JointKind::from(joint.kind));
            if let Some(count) = joint.count {
                asked["count"] = json!(count);
            }
            if let Some(screw) = &joint.screw {
                asked["screw"] = json!(screw);
            }
            if joint.flip {
                asked["flip"] = json!(true);
            }
        }
        serde_json::from_value(asked).ok()
    };
    split.cuts.iter().filter_map(cut).collect()
}

/// The kinds of joint for one cut of a split part.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct AtCut {
    /// The two pieces that meet there, each by its face, and where the cut
    /// parts more than two, the ones with the longest seam.
    between: [Value; 2],
    /// A kind fits when it fits every two pieces that a joint can hold there.
    #[serde(flatten)]
    joints: Suggested,
}

/// Every kind of joint for `cut` of the split part `whole`, as
/// `suggest_joints` finds them for two pieces that have none yet. The window
/// offers them for a cut that the user is still moving, so `model` may be one
/// that nobody committed.
pub(crate) fn joints_at(
    gate: &mut Gate,
    model: &ProjectState,
    whole: &str,
    cut: &str,
    comes_apart: Option<bool>,
) -> Result<AtCut, ToolError> {
    let split = model.part(whole).and_then(Split::read).unwrap_or_default();
    let there: Vec<Joined> = (split.joints.into_iter())
        .filter(|joint| joint.cut == cut)
        .collect();
    if there.is_empty() {
        let message = format!("no two pieces of {whole} are joined at the cut {cut}");
        return Err(invalid("cut", message).in_part(whole));
    }
    let mut open = model.clone();
    let mut change = ChangeSet::default();
    for piece in there.iter().flat_map(|joint| &joint.between) {
        if let Some(graph) = open.part(piece) {
            change = change.set_part(piece, bare(graph, &there));
        }
    }
    open.apply(&change).map_err(from_core)?;
    let mut found = Vec::new();
    for joint in &there {
        let [a, b] = (joint.between.each_ref())
            .map(|part| json!({ "part": part, "face": pieces::face(&open, part, cut) }));
        let mut ask = json!({ "a": a, "b": b });
        if let Some(comes_apart) = comes_apart {
            ask["comes_apart"] = json!(comes_apart);
        }
        found.push(([a, b], joints::suggested(gate, &open, &read(ask)?)?));
    }
    found.sort_by(|(_, a), (_, b)| b.length_mm.total_cmp(&a.length_mm));
    let mut found = found.into_iter();
    let (between, mut joints) = found
        .next()
        .ok_or_else(|| ToolError::denied("the cut has no joint"))?;
    for (_, other) in found {
        for there in other.joints.into_iter().filter(|option| !option.fits) {
            if let Some(option) = joints.joints.iter_mut().find(|o| o.kind == there.kind)
                && option.fits
            {
                *option = there;
            }
        }
    }
    if !joints.joints.iter().any(|option| option.recommended)
        && let Some(first) = joints.joints.iter_mut().find(|option| option.fits)
    {
        first.recommended = true;
    }
    Ok(AtCut { between, joints })
}

fn no_number(part: &str) -> Warning {
    Warning::new("NUMBER_LEFT_OUT")
        .in_part(part)
        .saying(format!("no flat face of {part} has room for its number"))
}

fn no_joint([a, b]: [&str; 2]) -> Warning {
    Warning::new("JOINT_LEFT_OUT")
        .in_part(a)
        .at_reference(b)
        .saying(format!(
            "no joint fits the cut between {a} and {b}; glue the faces together, or move the cut"
        ))
}

/// What a call made.
#[derive(Default)]
struct Made {
    after: ProjectState,
    pieces: Vec<PrintedPiece>,
    cuts: Vec<CutMade>,
    joints: Vec<JointMade>,
    buy: Vec<Bought>,
    print: Vec<Printed>,
    fit_sources: BTreeSet<String>,
    warnings: Vec<Warning>,
    /// How much longer a joint made one of the pieces.
    adds_mm: f64,
}

impl Made {
    fn outcome(self, model: &ProjectState, part: &str) -> Outcome {
        let change = model.diff(&self.after);
        let mut outcome = Outcome::measured(&SplitMeasure {
            part: part.to_string(),
            pieces: self.pieces,
            cuts: self.cuts,
            joints: self.joints,
            buy: self.buy,
            print: self.print,
            fit_sources: self.fit_sources.into_iter().collect(),
        });
        outcome.warnings = self.warnings;
        outcome.affected = std::iter::once(part.to_string())
            .chain(change.parts.keys().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        outcome.change = serde_json::to_value(change).ok();
        outcome
    }
}

/// The ids of the `new` pieces of a part: the ones the call gives them, in
/// its order. Else a piece that was there before has its own, and so has one
/// that lies where a piece with a name for an id did. Any other has the
/// part's with its number after it, unless another part is called so.
fn ids(
    model: &ProjectState,
    input: &SplitPartInput,
    old: &[keep::Old],
    new: &[keep::New],
) -> Result<Vec<String>, ToolError> {
    let part = input.part.as_str();
    if let Some(given) = &input.pieces {
        let given: Vec<&str> = given.iter().map(Id::as_str).collect();
        return given_ids(model, part, &given, old, new);
    }
    let free = |id: &str| pieces::whole(model, id) == Some(part) || model.part(id).is_none();
    let kept = |new: &keep::New| {
        let id = &old[new.was?].id;
        (new.same || !pieces::is_numbered(part, id)).then(|| id.clone())
    };
    let kept: Vec<Option<String>> = new.iter().map(kept).collect();
    let numbered = |n: u32| {
        let plain = format!("{part}_{n}");
        let other = (1..).map(|k| match k {
            1 => format!("{part}_piece_{n}"),
            k => format!("{part}_piece_{n}_{k}"),
        });
        std::iter::once(plain)
            .chain(other)
            .find(|id| free(id) && !kept.iter().flatten().any(|kept| kept == id))
            .unwrap_or_default()
    };
    let ids = new.iter().zip(&kept);
    Ok(ids
        .map(|(new, kept)| kept.clone().unwrap_or_else(|| numbered(new.number)))
        .collect())
}

/// The ids `given` for the `new` pieces of `part`, one for each. No other part
/// has one of them or is called so, and a piece with a print or a place on a
/// build plate keeps the id it has: both go by it.
fn given_ids(
    model: &ProjectState,
    part: &str,
    given: &[&str],
    old: &[keep::Old],
    new: &[keep::New],
) -> Result<Vec<String>, ToolError> {
    if given.len() != new.len() {
        let message = format!(
            "the cuts make {} pieces and {} ids are given: give one for each, in order along the \
             part, or none",
            new.len(),
            given.len()
        );
        return Err(invalid("pieces", message).in_part(part));
    }
    // What the split made before goes, and its ids and names with it.
    let mut others = model.clone();
    let gone = without(ChangeSet::default(), model, &of_the_split(model, part));
    others.apply(&gone).map_err(from_core)?;
    let used = |id: &str| {
        let mut on_plates = model.plates().0.iter().flat_map(|plate| &plate.pieces);
        model.prints_of(id).next().is_some() || on_plates.any(|piece| piece.part == id)
    };
    for (n, (id, new)) in given.iter().zip(new).enumerate() {
        let refused = |message: String| {
            Err(invalid(format!("pieces[{n}]"), message)
                .in_part(part)
                .at_reference(*id))
        };
        if let Some(reason) = names::part_id_problem(id) {
            return refused(format!("{id:?}: {reason}"));
        }
        if others.part(id).is_some() {
            return refused(format!("there is a part {id:?} already"));
        }
        let name = display::from_id(id);
        if let Some(other) = display::taken(&others, id, &name) {
            return refused(format!("part {other:?} is called {name} already"));
        }
        let was = new.was.map(|was| old[was].id.as_str());
        if let Some(own) = was.filter(|own| new.same && own != id && used(own)) {
            return refused(format!(
                "this piece is {own}, which has a print or a place on a build plate and keeps \
                 its id: give it {own:?}, or leave `pieces` out"
            ));
        }
        if was != Some(*id) && old.iter().any(|old| old.id == *id) && used(id) {
            return refused(format!(
                "{id:?} is another piece now, which has a print or a place on a build plate"
            ));
        }
    }
    Ok(given.iter().map(|id| id.to_string()).collect())
}

/// The id of the joint between the pieces of `part` with these numbers.
fn joint_id(part: &str, [a, b]: [u32; 2]) -> String {
    format!("{part}_joint_{a}_{b}")
}

/// The parts a split of `part` made: its pieces, and the pins and keys of
/// their joints.
pub(crate) fn of_the_split(model: &ProjectState, part: &str) -> Vec<String> {
    let split = model.part(part).and_then(Split::read).unwrap_or_default();
    let loose = split.joints.into_iter().filter_map(|joint| joint.loose);
    let loose = loose.filter(|id| model.part(id).is_some());
    let pieces = pieces::of(model, part).into_iter().map(str::to_string);
    pieces.chain(loose).collect()
}

/// `change` without the parts `gone`, on build plates or in the files.
fn without(change: ChangeSet, model: &ProjectState, gone: &[String]) -> ChangeSet {
    let mut change = change;
    for id in gone {
        change = change.remove_part(id);
    }
    let plates = model.plates();
    let left = plates.without(|piece| gone.contains(&piece.part));
    if left == *plates {
        return change;
    }
    change.set_plates(left)
}

/// Whether the user or the assistant said where a cut of `part` goes or what
/// joins its pieces, which new cuts of the app's own would not keep.
pub fn picked(model: &ProjectState, part: &str) -> bool {
    let split = model.part(part).and_then(Split::read).unwrap_or_default();
    split.cuts.iter().any(|cut| cut.named) || split.joints.iter().any(|joint| joint.named)
}

/// Whether somebody added a feature to one piece of `part` alone, which new
/// cuts could leave without a place.
pub fn has_own(model: &ProjectState, part: &str) -> bool {
    let split = model.part(part).and_then(Split::read).unwrap_or_default();
    let mut pieces = pieces::of(model, part).into_iter();
    pieces.any(|id| {
        let graph = model.part(id).map(|graph| bare(graph, &split.joints));
        graph.is_some_and(|graph| !pieces::own_in(&graph).is_empty())
    })
}

/// `graph` of a piece without what the split gave it: the ends of its joints
/// and its number.
fn bare(graph: &Value, joints: &[Joined]) -> Value {
    let mut graph = pieces::as_written(graph).into_owned();
    if let Some(features) = graph["features"].as_array_mut() {
        features.retain(|feature| {
            let id = feature["id"].as_str().unwrap_or_default();
            id != NUMBER && !joints.iter().any(|joint| of_joint(id, &joint.id))
        });
    }
    graph
}

/// Whether the feature `id` belongs to the joint: its id starts with the
/// joint's.
fn of_joint(id: &str, joint: &str) -> bool {
    id.strip_prefix(joint)
        .is_some_and(|rest| rest.starts_with('_'))
}

/// `split_part@1` with no cuts: the part is printed whole again.
fn take_back(
    model: &ProjectState,
    ctx: &Context,
    input: &SplitPartInput,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let mut graph = model.part(part).cloned().unwrap_or_default();
    let gone = of_the_split(model, part);
    let was = graph
        .as_object_mut()
        .and_then(|fields| fields.remove(SPLIT));
    if was.is_none() {
        return Err(invalid(
            "cuts",
            format!("{part} is not split; leave cuts out to split it"),
        )
        .in_part(part));
    }
    let mut change = without(ChangeSet::default().set_part(part, graph), model, &gone);
    if let Some(intent) = &input.intent {
        let mut why = record(Some(part), intent.as_str(), ctx);
        why.feature = Some(SPLIT.to_string());
        change = change.add_intent(&feature_record(model, part, SPLIT), why);
    }
    let mut after = model.clone();
    after.apply(&change).map_err(from_core)?;
    change = crate::target::without_unused(change, model, &after);
    after = model.clone();
    after.apply(&change).map_err(from_core)?;
    let made = Made {
        after,
        ..Made::default()
    };
    Ok(made.outcome(model, part))
}

/// Lays `part` of `after` on the plate the best way there is, unless it lies
/// some way already that its printer has room for. With `turns`, that one too
/// gives way to a better one, as the window would offer it ([`Way::beats`]).
///
/// [`Way::beats`]: acw_checks::orientation::Way::beats
fn lay(
    gate: &mut Gate,
    after: &mut ProjectState,
    part: &str,
    turns: bool,
) -> Result<(), ToolError> {
    let load = pieces::whole(after, part)
        .and_then(|whole| orientation::of(after, whole))
        .and_then(|lies| lies.load);
    if orientation::is_chosen(after, part) {
        let (_, target) = Gate::target_of(after, part)?;
        let rebuilt = gate.rebuilt(after, part)?.unwrap_or_default();
        let fits = Lying::of(&rebuilt)
            .is_ok_and(|l| target.printer.usable.fit(l.size_mm()).verdict != VolumeVerdict::TooBig);
        if fits && !turns {
            return Ok(());
        }
        if fits {
            let ways = gate.part_orientations(after, part, true)?.ways()?;
            let now = ways.iter().find(|way| way.chosen);
            if ways
                .first()
                .zip(now)
                .is_none_or(|(best, now)| !best.beats(now))
            {
                return Ok(());
            }
        }
    }
    let mut graph = after.part(part).cloned().unwrap_or_default();
    if let Some(load) = load {
        graph["orientation"] = json!({ "load": load });
        after
            .apply(&ChangeSet::default().set_part(part, graph.clone()))
            .map_err(from_core)?;
    }
    let ways = gate.part_orientations(after, part, true)?.ways()?;
    let Some(best) = ways.first() else {
        return Ok(());
    };
    let mut lies = match (&best.face, &best.up) {
        (Some(face), _) => json!({ "face": face }),
        (None, Some(up)) => json!({ "up": up }),
        (None, None) => return Ok(()),
    };
    if let Some(load) = load {
        lies["load"] = json!(load);
    }
    graph["orientation"] = lies;
    after
        .apply(&ChangeSet::default().set_part(part, graph))
        .map_err(from_core)?;
    Ok(())
}

/// Writes the joints that `part` was given into its file.
fn write_joints(after: &mut ProjectState, part: &str, joints: &[Joined]) -> Result<(), ToolError> {
    let mut graph = after.part(part).cloned().unwrap_or_default();
    let Some(mut split) = Split::read(&graph) else {
        return Ok(());
    };
    split.joints = joints.to_vec();
    graph[SPLIT] = json!(split);
    after
        .apply(&ChangeSet::default().set_part(part, graph))
        .map_err(from_core)?;
    Ok(())
}

/// One joint to build.
struct Ask<'a> {
    whole: &'a str,
    id: String,
    cut: String,
    between: [&'a str; 2],
    wish: Wish,
    /// Whether a kind that does not fit refuses the call. Else the app takes
    /// another one.
    named: bool,
}

/// The joint, when there is one.
struct Joint {
    joined: Option<(Joined, JointMeasure)>,
    result: Said,
    /// Why there is none of the kind that was asked for, where no other kind
    /// fits either.
    refused: Option<ToolError>,
}

#[derive(Default)]
struct Said {
    warnings: Vec<Warning>,
}

impl Ask<'_> {
    /// Builds the joint in `after`: the kind that was asked for, or else
    /// loose pins, which line the pieces up (F-803), or else the glued joint
    /// that suits the cut. Pieces that only touch get none.
    fn join(
        &self,
        gate: &mut Gate,
        after: &mut ProjectState,
        ctx: &Context,
        said: &str,
    ) -> Result<Joint, ToolError> {
        let none = |warnings| Joint {
            joined: None,
            result: Said { warnings },
            refused: None,
        };
        let first = self.wish.kind.unwrap_or(JointKind::Pins);
        let refused = match self.build(gate, after, ctx, said, first)? {
            Ok(joint) => return Ok(joint),
            Err(err) => err,
        };
        let [a, b] = self.pieces(after);
        let input: SuggestJointsInput = read(json!({ "a": a, "b": b, "comes_apart": false }))?;
        let options = match joints::suggested(gate, after, &input) {
            Ok(found) if found.length_mm < SEAM_MM || found.thickness_mm < SEAM_MM => {
                return Ok(none(Vec::new()));
            }
            Ok(found) => found.joints,
            // Nothing is left of the cut's face that could be joined.
            Err(err) if err.code == ErrorCode::InvalidInput => Vec::new(),
            Err(err) => return Err(err),
        };
        if self.wish.kind.is_some() && self.named {
            let field = self
                .wish
                .cut
                .map_or("cuts".into(), |n| format!("cuts[{n}].joint"));
            let mut refused = refused;
            refused.field = Some(field);
            if options.iter().any(|option| option.fits) {
                return Err(refused);
            }
            return Ok(Joint {
                refused: Some(refused),
                ..none(vec![no_joint(self.between)])
            });
        }
        let mut fits: Vec<(bool, JointKind)> = (options.iter())
            .filter(|option| option.fits && option.kind != first)
            .map(|option| (!option.recommended, option.kind))
            .collect();
        fits.sort_by_key(|(second, _)| *second);
        for (_, kind) in fits {
            if let Ok(joint) = self.build(gate, after, ctx, said, kind)? {
                return Ok(joint);
            }
        }
        Ok(none(vec![no_joint(self.between)]))
    }

    /// The two pieces by their faces at the cut, as the joint tools take
    /// them.
    fn pieces(&self, after: &ProjectState) -> [Value; 2] {
        self.between
            .map(|part| json!({ "part": part, "face": pieces::face(after, part, &self.cut) }))
    }

    /// Builds a joint of `kind`, or says why it does not fit.
    fn build(
        &self,
        gate: &mut Gate,
        after: &mut ProjectState,
        ctx: &Context,
        said: &str,
        kind: JointKind,
    ) -> Result<Result<Joint, ToolError>, ToolError> {
        // What the user asked of one kind means nothing for another one.
        let own = self.wish.kind == Some(kind);
        let [a, b] = self.pieces(after);
        let mut call = json!({
            "id": self.id, "intent": said, "a": a, "b": b, "kind": kind,
        });
        if own {
            if let Some(screw) = &self.wish.screw {
                call["screw"] = json!(screw);
            }
            if let Some(count) = self.wish.count {
                call["count"] = json!(count);
            }
            if self.wish.flip {
                call["flip"] = json!(true);
            }
        }
        let input: AddJointInput = read(call)?;
        // The pin or key of a joint that was there keeps what it had.
        let kept = [format!("{}_pin", self.id), format!("{}_key", self.id)]
            .into_iter()
            .find_map(|id| Some((id.clone(), after.part(&id)?.clone())));
        let mut trial = after.clone();
        if let Some((id, _)) = &kept {
            trial
                .apply(&ChangeSet::default().remove_part(id))
                .map_err(from_core)?;
        }
        let outcome = match joints::add(gate, &trial, ctx, &input) {
            Ok(outcome) => outcome,
            Err(err) if err.code == ErrorCode::InvalidInput => return Ok(Err(err)),
            Err(err) => return Err(err),
        };
        let measure: JointMeasure = read(Value::Object(outcome.measure))?;
        let change: ChangeSet = read(outcome.change.unwrap_or_default())?;
        trial.apply(&change).map_err(from_core)?;
        // A joint that the kernel cannot build on this piece is none.
        for part in self.between {
            match gate.rebuilt(&trial, part) {
                Ok(_) => {}
                Err(err) if lasting(&err) => return Ok(Err(err)),
                Err(err) => return Err(err),
            }
        }
        let loose = measure.print.first().map(|printed| printed.part.clone());
        if let Some(id) = &loose {
            let mut graph = trial.part(id).cloned().unwrap_or_default();
            match kept {
                Some((was, old)) if was == *id => {
                    let features = graph["features"].take();
                    graph = old;
                    graph["features"] = features;
                }
                _ => {
                    if let Some(target) = after.own_target(self.whole) {
                        graph["target"] = json!(target);
                    }
                }
            }
            trial
                .apply(&ChangeSet::default().set_part(id, graph))
                .map_err(from_core)?;
        }
        *after = trial;
        let joined = Joined {
            id: self.id.clone(),
            cut: self.cut.clone(),
            between: self.between.map(str::to_string),
            kind: kind.rule(),
            named: own,
            count: self.wish.count.filter(|_| own),
            screw: self.wish.screw.clone().filter(|_| own),
            flip: self.wish.flip && own,
            loose,
        };
        Ok(Ok(Joint {
            joined: Some((joined, measure)),
            result: Said {
                warnings: outcome.warnings,
            },
            refused: None,
        }))
    }
}

/// `value` as a tool's typed input or answer.
fn read<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, ToolError> {
    serde_json::from_value(value)
        .map_err(|err| ToolError::denied(format!("a joint of the split could not be read: {err}")))
}

/// What a change of a split part does to its pieces beside changing them: the
/// joints at a cut that is not as it was are laid out again, and so is a
/// number whose face has no room for it any more (F-804). None when nothing
/// has to follow.
///
/// A cut that the part ends before now leaves a piece with nothing in it.
/// That refuses the change, and says to split the part again.
pub(crate) fn renewed(
    gate: &mut Gate,
    before: &ProjectState,
    after: &ProjectState,
    ctx: &Context,
) -> Result<Option<(ProjectState, Vec<Warning>)>, ToolError> {
    let mut now = after.clone();
    let mut warnings = Vec::new();
    for whole in after.part_ids() {
        if follows_as_before(before, after, whole) {
            renew(gate, (before, &mut now), ctx, whole, &mut warnings)?;
        }
    }
    let same = after.diff(&now).is_empty();
    Ok((!same || !warnings.is_empty()).then_some((now, warnings)))
}

/// Whether some part of the project is printed in pieces.
pub(crate) fn any(model: &ProjectState) -> bool {
    model.part_ids().any(|part| pieces::is_split(model, part))
}

/// Whether `whole` is split as it was before the change, and some piece of it
/// is another one now all the same. A change of the split itself has done
/// what follows from it.
fn follows_as_before(before: &ProjectState, after: &ProjectState, whole: &str) -> bool {
    if !pieces::is_split(after, whole) || !pieces::is_split(before, whole) {
        return false;
    }
    let field = |state: &ProjectState, part: &str, key: &str| {
        state.part(part).and_then(|graph| graph.get(key)).cloned()
    };
    let parts = pieces::of(after, whole);
    field(before, whole, SPLIT) == field(after, whole, SPLIT)
        && parts == pieces::of(before, whole)
        && parts.iter().all(|part| {
            field(before, part, PIECE) == field(after, part, PIECE)
                && pieces::own(before, part) == pieces::own(after, part)
        })
        && parts.iter().any(|part| Gate::reshaped(before, after, part))
}

/// Lays out again what does not fit the pieces of `whole` any more.
fn renew(
    gate: &mut Gate,
    (before, after): (&ProjectState, &mut ProjectState),
    ctx: &Context,
    whole: &str,
    warnings: &mut Vec<Warning>,
) -> Result<(), ToolError> {
    let Some(split) = after.part(whole).and_then(Split::read) else {
        return Ok(());
    };
    // The gate says what is wrong with the part itself.
    match gate.rebuilt(after, whole) {
        Err(err) if lasting(&err) => return Ok(()),
        Err(err) => return Err(err),
        Ok(_) => {}
    }
    // The pieces with nothing of their own: what the cuts leave.
    let plain = |state: &ProjectState| -> Result<ProjectState, ToolError> {
        let mut plain = state.clone();
        let change =
            pieces::of(state, whole)
                .into_iter()
                .fold(ChangeSet::default(), |change, part| {
                    match state.part(part) {
                        Some(graph) => {
                            let mut graph = pieces::as_written(graph).into_owned();
                            graph["features"] = json!([]);
                            change.set_part(part, graph)
                        }
                        None => change,
                    }
                });
        plain.apply(&change).map_err(from_core)?;
        Ok(plain)
    };
    let (was, is) = (plain(before)?, plain(after)?);
    for part in pieces::of(after, whole) {
        match gate.rebuilt(&is, part) {
            Err(err) if lasting(&err) && !of_a_cut(&err) => return Ok(()),
            Err(err) if lasting(&err) => return Err(cut_away(&err, whole, part)),
            Err(err) => return Err(err),
            Ok(_) => {}
        }
    }
    let open = without_joint(gate, &is, whole, &split)?;
    let mut moved = |cut: &str, [a, b]: &[String; 2]| -> Result<bool, ToolError> {
        let states = (&was, &is);
        Ok(!(cut_as_it_was(gate, states, a, cut)? && cut_as_it_was(gate, states, b, cut)?))
    };
    let (mut old, mut kept, mut again) = (Vec::new(), Vec::new(), Vec::new());
    for joint in split.joints {
        if moved(&joint.cut, &joint.between)? {
            old.push(joint);
        } else {
            kept.push(joint);
        }
    }
    for (cut, between) in open {
        if moved(&cut, &between)? {
            again.push((cut, between));
        }
    }
    if !(old.is_empty() && again.is_empty()) {
        relay(gate, after, ctx, whole, (old, kept, again), warnings)?;
    }
    renumber(gate, (before, after), ctx, whole, warnings)
}

/// Two pieces that meet at a cut, and the cut.
type Pair = (String, [String; 2]);

/// The pieces of `whole` that meet and have no joint: none fitted there, or
/// they only touched. `plain` has them with nothing of their own.
fn without_joint(
    gate: &mut Gate,
    plain: &ProjectState,
    whole: &str,
    split: &Split,
) -> Result<Vec<Pair>, ToolError> {
    let parts = pieces::of(plain, whole);
    let mut plan = Plan::default();
    for part in &parts {
        let rebuilt = gate.rebuilt(plain, part)?.unwrap_or_default();
        let mut region = Region::whole(corners(&rebuilt).unwrap_or_default());
        let link = plain.part(part).and_then(PieceOf::read);
        region.sides = link.map(|link| link.sides).unwrap_or_default();
        plan.regions.push(region);
    }
    plan.planes = (split.cuts.iter())
        .map(|cut| Plane {
            id: cut.id.clone(),
            axis: cut.across,
            at_mm: 0.0,
            within: cut.within.clone(),
        })
        .collect();
    let pairs = plan::meetings(&plan)
        .into_iter()
        .map(|(i, j, cut)| (cut, [parts[i], parts[j]].map(str::to_string)));
    let has_one = |(cut, between): &Pair| {
        let mut joints = split.joints.iter();
        joints.any(|joint| joint.cut == *cut && joint.between == *between)
    };
    Ok(pairs.filter(|pair| !has_one(pair)).collect())
}

/// Lays out the joints `old` of `whole` again, and tries once more to join
/// the pieces in `open`, which had none. The joints in `kept` stay.
fn relay(
    gate: &mut Gate,
    after: &mut ProjectState,
    ctx: &Context,
    whole: &str,
    (old, mut kept, open): (Vec<Joined>, Vec<Joined>, Vec<Pair>),
    warnings: &mut Vec<Warning>,
) -> Result<(), ToolError> {
    // The old ends go first, with the numbers that may stand on a lug of
    // theirs, so each joint finds its pieces as they are without them.
    let mut change = ChangeSet::default();
    let parts: BTreeSet<String> = (old.iter().map(|joint| &joint.between))
        .chain(open.iter().map(|(_, between)| between))
        .flatten()
        .cloned()
        .collect();
    for part in &parts {
        let mut graph = after.part(part).cloned().unwrap_or_default();
        if let Some(features) = graph["features"].as_array_mut() {
            features.retain(|feature| {
                let id = feature["id"].as_str().unwrap_or_default();
                id != NUMBER && !old.iter().any(|joint| of_joint(id, &joint.id))
            });
        }
        change = change.set_part(part, graph);
    }
    after.apply(&change).map_err(from_core)?;
    let said = match after.part(whole).and_then(|graph| graph["name"].as_str()) {
        Some(name) => format!("Joins two pieces of {name}"),
        None => "Joins two pieces".to_string(),
    };
    for joint in old {
        let [a, b] = &joint.between;
        let ask = Ask {
            whole,
            id: joint.id.clone(),
            cut: joint.cut.clone(),
            between: [a, b],
            wish: Wish {
                kind: Some(joint.kind.into()),
                screw: joint.screw.clone(),
                count: joint.count,
                flip: joint.flip,
                cut: None,
            },
            named: false,
        };
        let built = ask.join(gate, after, ctx, &said)?;
        let Some((mut new, _)) = built.joined else {
            // Also where the pieces only touch now: they had one.
            warnings.push(no_joint([a, b]));
            if let Some(loose) = &joint.loose {
                let gone = without(ChangeSet::default(), after, std::slice::from_ref(loose));
                after.apply(&gone).map_err(from_core)?;
            }
            continue;
        };
        new.named = joint.named && new.kind == joint.kind;
        warnings.push(match new.kind == joint.kind {
            true => laid_anew("JOINT_PLACED_ANEW", [a, b], "was laid out again"),
            false => laid_anew("JOINT_CHANGED", [a, b], "is of another kind now"),
        });
        kept.push(new);
    }
    for (cut, between) in open {
        let number = |part: &String| Some(PieceOf::read(after.part(part)?)?.number);
        let numbers = between.each_ref().map(|part| number(part).unwrap_or(0));
        let [a, b] = &between;
        let ask = Ask {
            whole,
            id: joint_id(whole, numbers),
            cut,
            between: [a, b],
            wish: Wish::default(),
            named: false,
        };
        // Where still none fits, it was said before.
        if let Some((new, _)) = ask.join(gate, after, ctx, &said)?.joined {
            warnings.push(laid_anew("JOINT_PLACED_ANEW", [a, b], "is there again"));
            kept.push(new);
        }
    }
    kept.sort_by(|a, b| a.id.cmp(&b.id));
    write_joints(after, whole, &kept)?;
    for part in &parts {
        lay(gate, after, part, false)?;
    }
    Ok(())
}

fn laid_anew(code: &str, [a, b]: [&str; 2], how: &str) -> Warning {
    let text = format!("the cut between {a} and {b} has another outline, so their joint {how}");
    Warning::new(code).in_part(a).at_reference(b).saying(text)
}

/// Gives each piece of `whole` a number that has none now, or whose number
/// does not go where it was. One that nobody could number before gets no
/// second warning.
fn renumber(
    gate: &mut Gate,
    (before, after): (&ProjectState, &mut ProjectState),
    ctx: &Context,
    whole: &str,
    warnings: &mut Vec<Warning>,
) -> Result<(), ToolError> {
    let numbered = |state: &ProjectState, part: &str| {
        let own = pieces::own(state, part);
        own.iter().any(|feature| feature["id"] == NUMBER)
    };
    let parts: Vec<String> = pieces::of(after, whole)
        .into_iter()
        .map(Into::into)
        .collect();
    for part in &parts {
        let Some(link) = after.part(part).and_then(PieceOf::read) else {
            continue;
        };
        if numbered(after, part) {
            match gate.rebuilt(after, part) {
                Err(err) if lasting(&err) && err.feature.as_deref() == Some(NUMBER) => {}
                _ => continue,
            }
            let mut graph = after.part(part).cloned().unwrap_or_default();
            if let Some(features) = graph["features"].as_array_mut() {
                features.retain(|f| f["id"] != NUMBER);
            }
            after
                .apply(&ChangeSet::default().set_part(part, graph))
                .map_err(from_core)?;
        } else if !numbered(before, part) {
            continue;
        }
        let said = "The number of the piece";
        if number::engrave(gate, after, ctx, (part, link.number), said)?.is_none() {
            warnings.push(no_number(part));
        }
    }
    Ok(())
}

/// Whether `cut` leaves the same border on `part` in both states. The cut
/// itself may have moved along its axis: a joint is laid out on the face, and
/// goes along.
fn cut_as_it_was(
    gate: &mut Gate,
    (was, is): (&ProjectState, &ProjectState),
    part: &str,
    cut: &str,
) -> Result<bool, ToolError> {
    if !Gate::reshaped(was, is, part) {
        return Ok(true);
    }
    let mut border = |state: &ProjectState| -> Result<Option<Outline>, ToolError> {
        let face = pieces::face(state, part, cut);
        let what = json!({ "what": "outline", "refs": [{ "face": face, "expect": "all" }] });
        match gate.query(state, part, what) {
            Ok(answer) => Ok(Outline::read(&answer)),
            Err(err) if matches!(err.code, ErrorCode::RefNotFound | ErrorCode::InvalidInput) => {
                Ok(None)
            }
            Err(err) => Err(err),
        }
    };
    let (Some(one), Some(other)) = (border(was)?, border(is)?) else {
        return Ok(false);
    };
    let near = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= SAME_MM);
    let (ours, theirs) = (&one.section.loops, &other.section.loops);
    let in_plane = |outline: &Outline| {
        [outline.x, outline.y].map(|way| (0..3).map(|i| way[i] * outline.origin[i]).sum::<f64>())
    };
    Ok(near(&one.normal, &other.normal)
        && near(&one.x, &other.x)
        && near(&in_plane(&one), &in_plane(&other))
        && ours.len() == theirs.len()
        && ours
            .iter()
            .zip(theirs)
            .all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b))))
}

/// Whether it is a cut of a piece that failed.
fn of_a_cut(err: &ToolError) -> bool {
    err.feature
        .as_deref()
        .is_some_and(|f| f.starts_with(pieces::CUT))
}

/// The refusal of a change that leaves nothing between the cuts of a piece,
/// or leaves it in several lumps, with what to do about it.
fn cut_away(err: &ToolError, whole: &str, part: &str) -> ToolError {
    let refused = invalid(
        "part",
        format!(
            "{whole} is printed in pieces, and with this change {part} is no sound one: {}. \
             Take the split back first with split_part and no cuts, then split {whole} again",
            err.message
        ),
    )
    .in_part(whole)
    .at_reference(part);
    because(
        refused,
        Why::CutsNoMore {
            piece: part.to_string(),
        },
    )
}
