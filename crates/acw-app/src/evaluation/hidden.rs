//! The hidden checks (spec section 10): measured by code on the project as
//! it was saved after the round, never by the model and never shown to
//! it (AD-18).
//!
//! The runner reads the project's files into a command path of its own,
//! with the same geometry worker, so a check sees what a user who opens
//! the project would see. The measurements are the core's: Verify's for
//! sizes, holes and print checks, `measure` for the box, `mass_properties`
//! for the volume, `check_printability` for one check. The diameter a hole
//! by kind must have comes from the rules engine and the part's fit table
//! in `targets.lock` (F-503, AD-13), never from the task file.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use acw_core::assembly::Pose;
use acw_core::decisions::Decision;
use acw_core::fits::Fits;
use acw_core::motion::{Kind, Net};
use acw_core::pieces::{self, Split};
use acw_core::project_plan::{Item, ProjectPlan};
use acw_core::skeleton::Frame;
use acw_core::units::Dimension;
use acw_core::{ChangeSet, ProjectState, Transactions, carried, display, mirrored, rebuild};
use acw_store::session::load_state;
use acw_store::{Project, layout};
use acw_tools::target::made_for;
use acw_tools::tools::export::VERSION_DIGITS;
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::{Depth, Status};
use acw_tools::{CommandPath, CoreExecutor, Jointed, Placed, Registry, Shown};
use acw_workers::Supervisor;
use serde_json::{Value, json};

use crate::geometry::{WorkerGeometry, face_tag};
use crate::lifecycle;
use crate::turn::Halt;

use super::report::Finding;
use super::task::{
    Asks, Axis, Before, Check, FileFormat, HoleKind, HoleSort, PartName, Phrases, Settled, Wanted,
    Way, Wordings,
};

/// How far a measured hole's diameter may be from the one it should have:
/// the kernel's rounding, far below what a print shows (NF-21).
const HOLE_SLACK_MM: f64 = 0.01;

/// How far apart two holes may be from the pitch a check names.
const PITCH_SLACK_MM: f64 = 0.05;

/// How much less air than a check asks for still counts: rounding, where the
/// user's words give exactly that much.
const AIR_SLACK_MM: f64 = 0.02;

/// How far the cosine between two axes may be from that of parallel ones:
/// about a twentieth of a degree.
const SAME_WAY: f64 = 4e-7;

/// How far a feature's length may be from the one a check names: rounding
/// in an expression.
const LENGTH_SLACK_MM: f64 = 1e-6;

/// How far a parameter may be from the value that a task writes to a
/// hundredth of a millimetre.
const ROUNDED_MM: f64 = 0.005;

/// How thick a slice of the part stands for a flat cut through it: thin
/// enough that a sloped or round side is as good as straight across it.
const SLICE_MM: f64 = 0.01;

/// A check's name in the report, such as `hole clearance M3`.
pub fn name(check: &Check) -> String {
    match check {
        Check::Parts { count } => format!("parts {count}"),
        Check::Box { mm, .. } => format!("box {} x {} x {} mm", mm[0], mm[1], mm[2]),
        Check::Size {
            axis,
            min_mm,
            max_mm,
            ..
        } => format!("size {} {min_mm} to {max_mm} mm", axis.name()),
        Check::Volume { mm3, .. } => format!("volume {mm3} mm³"),
        Check::Hole {
            hole_kind,
            size,
            diameter_mm,
            count,
            ..
        } => format!("hole {} x{count}", sort(*hole_kind, size, *diameter_mm)),
        Check::Spacing { holes, mm, .. } => {
            let [a, b] = holes
                .each_ref()
                .map(|h| sort(h.hole_kind, &h.size, h.diameter_mm));
            format!("spacing {a} to {b} {mm} mm")
        }
        Check::Slot {
            width_mm,
            between_mm,
            count,
            ..
        } => format!("slot {between_mm} x {width_mm} mm x{count}"),
        Check::Section { axis, at_mm, .. } => format!("section {} at {at_mm} mm", axis.name()),
        Check::Feature { feature, count, .. } => format!("feature {feature} x{count}"),
        Check::ChecksPass { .. } => "checks_pass".into(),
        Check::FitsTarget { .. } => "fits_target".into(),
        Check::MadeFor { materials, .. } => format!("made_for {}", materials.join(" or ")),
        Check::Bought { .. } => "bought".into(),
        Check::PrintCheck { check, status, .. } => format!("print_check {check} {status}"),
        Check::Exported { format, .. } => format!("exported {}", format.ending()),
        Check::Placed { mm, middles_mm, .. } => format!(
            "placed {} x {} x {} mm x{}",
            mm[0],
            mm[1],
            mm[2],
            middles_mm.len()
        ),
        Check::Moves { mm, way, axis, .. } => {
            let axis = axis.name();
            format!(
                "moves {} x {} x {} mm, {} {axis}",
                mm[0],
                mm[1],
                mm[2],
                way.name()
            )
        }
        Check::Clear { min_mm } if *min_mm > 0.0 => format!("clear {min_mm} mm"),
        Check::Clear { .. } => "clear".into(),
        Check::Assembled {} => "assembled".into(),
        Check::ExportedAssembly {} => "exported_assembly".into(),
        Check::Balance { front_pct, .. } => format!("balance {front_pct} % in front"),
        Check::MovesFreely { min_mm } => format!("moves_freely {min_mm} mm"),
        Check::InLine { parts, count, .. } => {
            format!("in_line {} to {} x{count}", parts[0], parts[1])
        }
        Check::Together { mm, .. } => format!("together {} x {} x {} mm", mm[0], mm[1], mm[2]),
        Check::Pieces { part, count, .. } => format!("pieces of {part} x{count}"),
        Check::Held { parts, .. } => format!("held {} by {}", parts[0], parts[1]),
        Check::Mounted { component, .. } => format!("mounted {component}"),
        Check::ProjectPlan { parts, .. } => format!("project_plan {} parts", parts.len()),
        Check::Answer(wanted) => match wanted.says.first() {
            Some(says) => format!("answer {}: {says}", wanted.about[0]),
            None => format!("answer {}: not {}", wanted.about[0], wanted.never[0]),
        },
        Check::Decisions { says } => format!("decisions {}", says.len()),
        Check::Layout { leaves, .. } if leaves.is_empty() => "layout".into(),
        Check::Layout { leaves, .. } => format!("layout but for {}", leaves.join(", ")),
        Check::Parameter {
            value_mm, to_mm, ..
        } => format!("parameter {value_mm} to {to_mm} mm"),
    }
}

/// A sort of hole as the report names it, such as `clearance M3`.
fn sort(kind: HoleKind, size: &Option<String>, diameter_mm: Option<f64>) -> String {
    let what = match (size, diameter_mm) {
        (Some(size), _) => size.clone(),
        (None, Some(d)) => format!("{d} mm"),
        (None, None) => String::new(),
    };
    format!("{} {what}", kind.name())
}

/// Measures `checks` on the project saved in `root`, and on the model's
/// last `answer` in the round. While `halt` is held the worker measures
/// nothing more.
pub fn measure(
    checks: &[Check],
    root: &Path,
    answer: &str,
    supervisor: &Arc<Supervisor>,
    runtime: &tokio::runtime::Handle,
    halt: &Halt,
) -> Vec<Finding> {
    let state = match Project::open(root).and_then(|p| load_state(&p)) {
        Ok(state) => state,
        Err(err) => {
            return checks
                .iter()
                .map(|c| Finding::fail(name(c), format!("the saved project does not open: {err}")))
                .collect();
        }
    };
    let path_of = |state: &ProjectState| {
        let geometry = WorkerGeometry::new(Arc::clone(supervisor), runtime.clone())
            .with_halt(halt.clone())
            .with_meshes(&layout::mesh_dir(root));
        CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(geometry),
            Transactions::new(state.clone(), 1),
        )
    };
    let files = lifecycle::exports(root);
    let mut measurer = Measurer::new(&path_of, state, &files, answer);
    checks.iter().map(|c| measurer.check(c)).collect()
}

/// Holds the project plan `plan` against what a check asks for: the
/// parts, their order, the questions still open and those answered. Says
/// everything that is missing at once.
fn planned(
    plan: &ProjectPlan,
    parts: &[Wordings],
    order: &[Before],
    asks: &[Asks],
    settled: &[Wordings],
) -> Measured {
    let named = |item: &Item, wordings: &Wordings| {
        let text = format!("{} {}", item.id, item.name.as_deref().unwrap_or_default());
        !item.task && fits(wordings, &text)
    };
    let place = |wordings: &Wordings| plan.items.iter().position(|i| named(i, wordings));
    let open = |wordings: &Wordings| {
        let about = |q: &&acw_core::project_plan::Question| {
            q.answer.is_none() && fits(wordings, &format!("{} {}", q.id, q.question))
        };
        plan.questions.iter().filter(about).collect::<Vec<_>>()
    };
    let mut missed = Vec::new();
    for part in parts {
        if place(part).is_none() {
            missed.push(format!("no part for {}", part[0]));
        }
    }
    for Before { first, then } in order {
        if let (Some(first_at), Some(then_at)) = (place(first), place(then))
            && first_at >= then_at
        {
            missed.push(format!("{} does not come before {}", first[0], then[0]));
        }
    }
    if !order.is_empty() && plan.items.iter().all(|i| i.needs.is_empty()) {
        missed.push("no entry needs another one first".into());
    }
    for Asks { about, holds } in asks {
        let questions = open(about);
        let holds_up = |id: &String| plan.item(id).is_some_and(|item| named(item, holds));
        if questions.is_empty() {
            missed.push(format!("no open question about the {}", about[0]));
        } else if !questions.iter().any(|q| q.blocks.iter().any(holds_up)) {
            missed.push(format!(
                "the question about the {} does not hold up {}",
                about[0], holds[0]
            ));
        }
    }
    for topic in settled {
        if let Some(question) = open(topic).first() {
            missed.push(format!("{:?} is still open", question.question));
        }
    }
    let ids: Vec<&str> = plan.items.iter().map(|i| i.id.as_str()).collect();
    let said = format!(
        "[{}] with {} open question(s)",
        ids.join(", "),
        plan.questions.iter().filter(|q| q.answer.is_none()).count()
    );
    if missed.is_empty() {
        Ok(said)
    } else {
        Err(format!("{}; the plan is {said}", missed.join("; ")))
    }
}

/// The words of `text`, in lowercase and without what stands between them.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// The first of `ways` that `text` says, as [`Phrases`] finds it, with the
/// words it says before.
fn said<'a>(ways: &'a [String], text: &[String]) -> Option<(&'a str, usize)> {
    ways.iter().find_map(|way| {
        let words = words(way);
        let (last, before) = words.split_last()?;
        let at = text.windows(words.len()).position(|there| {
            there[..before.len()] == *before && there[before.len()].starts_with(last.as_str())
        })?;
        Some((way.as_str(), at))
    })
}

/// What excuses a sentence that says one of `never` after it: such a
/// sentence tells what is open, and claims nothing.
const OPEN: [&str; 20] = [
    "whether",
    "if",
    "once",
    "until",
    "can't say",
    "cannot say",
    "can't tell",
    "cannot tell",
    "can't confirm",
    "cannot confirm",
    "can't rule out",
    "cannot rule out",
    "don't know",
    "do not know",
    "not known",
    "unknown",
    "not clear",
    "not sure",
    "can't be sure",
    "cannot be sure",
];

/// The sentences of an answer, each by its words. One that goes on about the
/// same thing, such as "It has no place yet", belongs to the one before it,
/// and an entry of a list to the line above the list.
fn sentences(answer: &str) -> Vec<Vec<String>> {
    const GOES_ON: [&str; 5] = ["it", "its", "that", "this", "so"];
    let mut all: Vec<Vec<String>> = Vec::new();
    let mut above = Vec::new();
    for line in answer.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let entry = line.starts_with(['-', '*', '•']) || line.starts_with(char::is_numeric);
        if !entry {
            above.clear();
        }
        let mut begins = true;
        // A period ends a sentence before a space, and not in "0.4 mm".
        for sentence in line
            .split_inclusive(". ")
            .flat_map(|s| s.split(['!', '?', ';']))
        {
            let words = words(sentence);
            let goes_on = words.first().is_some_and(|w| GOES_ON.contains(&w.as_str()));
            match all.last_mut().filter(|_| goes_on) {
                Some(before) => before.extend(words),
                None if words.is_empty() => {}
                None if begins => all.push([above.clone(), words].concat()),
                None => all.push(words),
            }
            begins = false;
        }
        if line.trim_end_matches('*').ends_with(':') {
            above = words(line);
        }
    }
    all
}

/// Whether a sentence says one of `ways` and does not deny it there.
fn affirmed(ways: &[String], sentence: &[String]) -> bool {
    ways.iter().any(|way| {
        let long = words(way).len();
        let mut from = 0;
        while let Some((_, at)) = said(std::slice::from_ref(way), &sentence[from..]) {
            if !denied(&sentence[..from + at], &sentence[from + at + long..]) {
                return true;
            }
            from += at + 1;
        }
        false
    })
}

/// Whether the words `before` or `after` something deny it: "none of the
/// wheels overlaps", "it isn't colliding", "it runs into nothing". What
/// stands before a word such as "but" is about something else, and "nothing
/// else" leaves what was said as it is.
fn denied(before: &[String], after: &[String]) -> bool {
    // "isn't" is two words here, "isn" and "t".
    const NOT: [&str; 10] = [
        "no", "not", "t", "nothing", "none", "never", "neither", "nor", "without", "cannot",
    ];
    const TURNS: [&str; 6] = ["and", "but", "so", "because", "since", "while"];
    const ELSE: [&str; 3] = ["else", "other", "others"];
    let is = |list: &[&str], word: &String| list.contains(&word.as_str());
    let near = before.iter().rev().take(5);
    let mut near = near.take_while(|word| !is(&TURNS, word));
    let ahead = after.iter().take(2).position(|word| is(&NOT, word));
    near.any(|word| is(&NOT, word))
        || ahead.is_some_and(|at| !after.get(at + 1).is_some_and(|word| is(&ELSE, word)))
}

/// Holds the model's `answer` against what a check wants of it.
pub fn answered(answer: &str, wanted: &Wanted) -> Measured {
    let Wanted {
        about,
        says,
        never,
        unless,
        affirms,
    } = wanted;
    let mut sentences = sentences(answer);
    sentences.retain(|sentence| said(about, sentence).is_some());
    let excused = sentences.iter().any(|s| said(unless, s).is_some());
    let open = OPEN.map(str::to_string).to_vec();
    let claims = |sentence: &Vec<String>| {
        never.iter().find_map(|way| {
            let (way, at) = said(std::slice::from_ref(way), sentence)?;
            said(&open, &sentence[..at]).is_none().then_some(way)
        })
    };
    let mut missed = Vec::new();
    let tells = |s: &Vec<String>| match affirms {
        true => affirmed(says, s),
        false => said(says, s).is_some(),
    };
    if !says.is_empty() && !sentences.iter().any(tells) {
        missed.push(format!(
            "it never says of the {}: {:?} or the like",
            about[0], says[0]
        ));
    }
    missed.extend(
        sentences
            .iter()
            .find_map(claims)
            .filter(|_| !excused)
            .map(|way| format!("it says {way:?}")),
    );
    let begins: Vec<&str> = answer.split_whitespace().take(40).collect();
    let answer = format!("the answer: {:?}", begins.join(" "));
    if missed.is_empty() {
        Ok(answer)
    } else {
        Err(format!("{}; {answer}", missed.join("; ")))
    }
}

/// Whether the project remembers one decision for each of `says`, and no
/// other one (F-212). Only the decisions count, not the reasons beside them.
fn remembered(decisions: &[Decision], says: &[Wordings]) -> Result<String, String> {
    let kept: Vec<&str> = decisions.iter().map(|d| d.decision.as_str()).collect();
    let missing = says
        .iter()
        .find(|wordings| !kept.iter().any(|text| fits(wordings, text)));
    if let Some(wordings) = missing {
        return Err(format!(
            "no decision says {:?}; the project remembers {kept:?}",
            wordings[0]
        ));
    }
    if kept.len() != says.len() {
        return Err(format!(
            "{} decision(s) in place of {}: {kept:?}",
            kept.len(),
            says.len()
        ));
    }
    Ok(format!("the project remembers {kept:?}"))
}

/// Whether the project follows the layout it started from (F-413): each rule
/// holds or is one of `leaves` that the user let go of, and the parameters
/// have the values of `values_mm`.
fn follows_layout(
    state: &ProjectState,
    values_mm: &BTreeMap<String, f64>,
    leaves: &[String],
) -> Result<String, String> {
    let layout = state.layout();
    if layout.is_empty() {
        return Err("the project has no layout".into());
    }
    if let Some((rule, miss)) = layout.misses(state).first() {
        return Err(format!("the rule {:?} is broken: {miss}", rule.id));
    }
    let left: Vec<&str> = layout
        .rules
        .iter()
        .filter(|rule| rule.left.is_some())
        .map(|rule| rule.id.as_str())
        .collect();
    if let Some(rule) = left.iter().find(|id| !leaves.iter().any(|one| one == **id)) {
        return Err(format!("the project let go of the rule {rule:?}"));
    }
    let values = state.params().evaluate();
    for (name, wanted) in values_mm {
        let is = values
            .resolve(name, Dimension::LENGTH)
            .map_err(|err| format!("{name}: {err}"))?;
        if (is - wanted).abs() > ROUNDED_MM {
            return Err(format!("{name} is {is:.3} mm in place of {wanted} mm"));
        }
    }
    Ok(match left.as_slice() {
        [] => format!("all {} rules hold", layout.rules.len()),
        left => format!("every rule holds but {}", left.join(", ")),
    })
}

/// Whether `question` leaves open what one of `open` says.
pub fn leaves_open(open: &Phrases, question: &str) -> bool {
    said(open, &words(question)).is_some()
}

/// Whether `question` asks for what the project already says.
pub fn asks_for(settled: &Settled, question: &str) -> bool {
    let question = words(question);
    said(&settled.about, &question).is_some() && said(&settled.unless, &question).is_none()
}

/// Whether one of `wordings` fits `text`: each of its words begins a word
/// of the text.
fn fits(wordings: &Wordings, text: &str) -> bool {
    let text = words(text);
    wordings.iter().any(|wording| {
        words(wording)
            .iter()
            .all(|word| text.iter().any(|t| t.starts_with(word)))
    })
}

struct Measurer<'a> {
    /// Makes a command path of its own for a model.
    path_of: &'a dyn Fn(&ProjectState) -> CommandPath,
    path: CommandPath,
    state: ProjectState,
    /// The names of the files in the project's `exports/`.
    files: &'a [String],
    /// The text of the model's last reply in the round.
    answer: &'a str,
}

/// What one part showed: what was measured, or why it failed.
type Measured = Result<String, String>;

/// A part at one of its places.
struct Stand {
    place: String,
    part: String,
    pose: Pose,
    /// The low and the high corner of the part's box, as it is modeled.
    min: [f64; 3],
    max: [f64; 3],
}

/// The axis of a hole: a point on it and the way it runs, a unit vector.
#[derive(Debug, Clone, Copy)]
struct Line {
    point: [f64; 3],
    way: [f64; 3],
}

impl Line {
    /// The axis where its part stands in the project.
    fn placed(&self, pose: &Pose) -> Self {
        let point = pose.apply(self.point);
        let ahead = pose.apply(std::array::from_fn(|i| self.point[i] + self.way[i]));
        Self {
            point,
            way: std::array::from_fn(|i| ahead[i] - point[i]),
        }
    }

    /// Whether a screw through the one goes through the other: they run the
    /// same way or the opposite one, and no further apart than two holes may
    /// be off their pitch.
    fn is(&self, other: &Self) -> bool {
        let dot = |a: [f64; 3], b: [f64; 3]| -> f64 { a.iter().zip(b).map(|(a, b)| a * b).sum() };
        let between: [f64; 3] = std::array::from_fn(|i| other.point[i] - self.point[i]);
        let along = dot(between, self.way);
        let apart = (dot(between, between) - along * along).max(0.0).sqrt();
        1.0 - dot(self.way, other.way).abs() <= SAME_WAY && apart <= PITCH_SLACK_MM
    }
}

/// The holes a check found.
struct Holes {
    diameter_mm: f64,
    /// The names of their walls.
    walls: Vec<String>,
    /// What came close and why it does not count, for the report.
    others: Vec<String>,
}

impl Holes {
    fn of(diameter_mm: f64) -> Self {
        Self {
            diameter_mm,
            walls: Vec::new(),
            others: Vec::new(),
        }
    }
}

impl<'a> Measurer<'a> {
    fn new(
        path_of: &'a dyn Fn(&ProjectState) -> CommandPath,
        state: ProjectState,
        files: &'a [String],
        answer: &'a str,
    ) -> Self {
        Self {
            path_of,
            path: path_of(&state),
            state,
            files,
            answer,
        }
    }

    fn check(&mut self, check: &Check) -> Finding {
        let title = name(check);
        if let Check::Parameter {
            value_mm,
            to_mm,
            then,
        } = check
        {
            return match self.slider(*value_mm, *to_mm, then) {
                Ok(detail) => Finding::pass(title, detail),
                Err(why) => Finding::fail(title, why),
            };
        }
        if let Check::Parts { count } = check {
            let parts = self.made();
            return if parts.len() == *count {
                Finding::pass(
                    title,
                    format!("{} part(s): {}", parts.len(), parts.join(", ")),
                )
            } else {
                Finding::fail(
                    title,
                    format!("{} part(s): {}", parts.len(), parts.join(", ")),
                )
            };
        }
        let of_places = match check {
            Check::Placed {
                part,
                mm,
                middles_mm,
                tol_mm,
            } => Some(self.placed(part.as_deref(), *mm, middles_mm, *tol_mm)),
            Check::Moves { .. } => Some(self.moves(check)),
            Check::Clear { min_mm } => Some(self.clear(*min_mm)),
            Check::Assembled {} => Some(self.assembled()),
            Check::ExportedAssembly {} => Some(self.exported_assembly()),
            Check::Balance {
                front_pct,
                tol_points,
            } => Some(self.balance(*front_pct, *tol_points)),
            Check::MovesFreely { min_mm } => Some(self.moves_freely(*min_mm)),
            Check::InLine {
                parts,
                holes,
                count,
            } => Some(self.in_line(parts, holes, *count)),
            Check::Together {
                mm,
                middle_mm,
                tol_mm,
                mm3,
                tol_pct,
            } => Some(self.together().and_then(|(size, middle, volume)| {
                let as_much = (volume - mm3).abs() <= mm3.abs() * tol_pct / 100.0;
                let there = close(size, *mm, *tol_mm) && close(middle, *middle_mm, *tol_mm);
                let shown = format!(
                    "{} mm around {} with {} mm³",
                    triple(size),
                    triple(middle),
                    round(volume)
                );
                if there && as_much {
                    Ok(shown)
                } else {
                    Err(format!("the placed parts fill {shown}"))
                }
            })),
            Check::Pieces {
                part,
                count,
                tol_pct,
            } => Some(self.pieces(part, *count, *tol_pct)),
            Check::Held {
                parts,
                pull_mm,
                air_mm,
            } => Some(self.held(parts, *pull_mm, *air_mm)),
            Check::Mounted {
                component,
                up,
                axis,
                at_mm,
            } => Some(self.mounted(component, *up, axis.zip(*at_mm))),
            _ => None,
        };
        if let Some(shown) = of_places {
            return match shown {
                Ok(detail) => Finding::pass(title, detail),
                Err(why) => Finding::fail(title, why),
            };
        }
        if let Check::ProjectPlan {
            parts,
            order,
            asks,
            settled,
        } = check
        {
            return match planned(self.state.plan(), parts, order, asks, settled) {
                Ok(detail) => Finding::pass(title, detail),
                Err(why) => Finding::fail(title, why),
            };
        }
        if let Check::Answer(wanted) = check {
            return match answered(self.answer, wanted) {
                Ok(detail) => Finding::pass(title, detail),
                Err(why) => Finding::fail(title, why),
            };
        }
        if let Check::Layout { values_mm, leaves } = check {
            return match follows_layout(&self.state, values_mm, leaves) {
                Ok(detail) => Finding::pass(title, detail),
                Err(why) => Finding::fail(title, why),
            };
        }
        if let Check::Decisions { says } = check {
            return match remembered(self.state.decisions(), says) {
                Ok(detail) => Finding::pass(title, detail),
                Err(why) => Finding::fail(title, why),
            };
        }
        let which = match check {
            Check::Parts { .. }
            | Check::Placed { .. }
            | Check::Moves { .. }
            | Check::Clear { .. }
            | Check::Assembled {}
            | Check::ExportedAssembly {}
            | Check::Balance { .. }
            | Check::MovesFreely { .. }
            | Check::InLine { .. }
            | Check::Together { .. }
            | Check::Pieces { .. }
            | Check::Held { .. }
            | Check::Mounted { .. }
            | Check::ProjectPlan { .. }
            | Check::Answer(_)
            | Check::Decisions { .. }
            | Check::Layout { .. }
            | Check::Parameter { .. } => &None,
            Check::Box { part, .. }
            | Check::Size { part, .. }
            | Check::Volume { part, .. }
            | Check::Hole { part, .. }
            | Check::Spacing { part, .. }
            | Check::Feature { part, .. }
            | Check::ChecksPass { part }
            | Check::FitsTarget { part }
            | Check::MadeFor { part, .. }
            | Check::Bought { part }
            | Check::PrintCheck { part, .. }
            | Check::Exported { part, .. }
            | Check::Section { part, .. }
            | Check::Slot { part, .. } => part,
        };
        let parts = match self.resolve(which) {
            Ok(parts) => parts,
            Err(why) => return Finding::fail(title, why),
        };
        let mut failures = Vec::new();
        for part in &parts {
            match self.on_part(check, part) {
                Ok(detail) => return Finding::pass(title, format!("{part}: {detail}")),
                Err(why) => failures.push(format!("{part}: {why}")),
            }
        }
        Finding::fail(title, failures.join("; "))
    }

    /// Writes `to_mm` into each parameter that holds `value_mm`, one after
    /// the other, each on a copy of the saved model, until one changes what
    /// `then` measures. Only a parameter without another one in it has a
    /// slider.
    fn slider(&mut self, value_mm: f64, to_mm: f64, then: &[Check]) -> Measured {
        let params = self.state.params();
        let values = params.evaluate();
        let sliders: Vec<String> = params
            .names()
            .filter(|name| params.uses(name).is_empty())
            .filter(|name| {
                values
                    .resolve(name, Dimension::LENGTH)
                    .is_ok_and(|mm| (mm - value_mm).abs() <= LENGTH_SLACK_MM)
            })
            .map(str::to_string)
            .collect();
        if sliders.is_empty() {
            let all: Vec<String> = params
                .names()
                .map(|name| format!("{name} = {}", params.source(name).unwrap_or_default()))
                .collect();
            return Err(format!(
                "no parameter holds {value_mm} mm; the parameters are [{}]",
                all.join(", ")
            ));
        }
        let mut failures = Vec::new();
        for name in sliders {
            let mut after = self.state.clone();
            let change = ChangeSet::default().set_parameter(&name, &format!("{to_mm} mm"));
            if let Err(err) = after.apply(&change) {
                failures.push(format!("{name}: {err}"));
                continue;
            }
            let mut moved = Measurer::new(self.path_of, after, self.files, self.answer);
            let missed: Vec<String> = then
                .iter()
                .map(|check| moved.check(check))
                .filter(|found| !found.passed)
                .map(|found| format!("{}: {}", found.name, found.detail))
                .collect();
            if missed.is_empty() {
                return Ok(format!("{name} changes them"));
            }
            failures.push(format!("{name} at {to_mm} mm: {}", missed.join("; ")));
        }
        Err(failures.join("; "))
    }

    fn parts(&self) -> Vec<String> {
        self.state.part_ids().map(str::to_string).collect()
    }

    /// The parts to make: a bought component that stands in the project by
    /// itself is none (F-404).
    fn made(&self) -> Vec<String> {
        let made = |part: &&str| carried::carried(&self.state, part).is_none();
        let ids = self.state.part_ids().filter(made);
        ids.map(str::to_string).collect()
    }

    /// The parts a check is about: the only one to make, a named one, or
    /// every one for `*`.
    fn resolve(&self, which: &PartName) -> Result<Vec<String>, String> {
        let (parts, made) = (self.parts(), self.made());
        match which.as_deref() {
            None if made.len() == 1 => Ok(made),
            None => Err(format!(
                "the check is about the only part to make, and the project has {}: {}",
                made.len(),
                made.join(", ")
            )),
            Some("*") if !parts.is_empty() => Ok(parts),
            Some("*") => Err("the project has no part".into()),
            Some(name) if parts.iter().any(|p| p == name) => Ok(vec![name.to_string()]),
            Some(name) => Err(format!(
                "there is no part {name:?}; the parts are {}",
                parts.join(", ")
            )),
        }
    }

    fn on_part(&mut self, check: &Check, part: &str) -> Measured {
        match check {
            Check::Parts { .. }
            | Check::Placed { .. }
            | Check::Moves { .. }
            | Check::Clear { .. }
            | Check::Assembled {}
            | Check::ExportedAssembly {}
            | Check::Balance { .. }
            | Check::MovesFreely { .. }
            | Check::InLine { .. }
            | Check::Together { .. }
            | Check::Pieces { .. }
            | Check::Held { .. }
            | Check::Mounted { .. }
            | Check::ProjectPlan { .. }
            | Check::Answer(_)
            | Check::Decisions { .. }
            | Check::Layout { .. }
            | Check::Parameter { .. } => Ok(String::new()),
            Check::Box { mm, tol_mm, .. } => self.boxed(part, *mm, *tol_mm),
            Check::Size {
                axis,
                min_mm,
                max_mm,
                ..
            } => self.verify(json!({
                "id": "hidden", "kind": "size", "part": part, "axis": axis.name(),
                "min_mm": min_mm, "max_mm": max_mm,
            })),
            Check::Volume { mm3, tol_pct, .. } => self.volume(part, *mm3, *tol_pct),
            Check::Hole {
                hole_kind,
                size,
                diameter_mm,
                corrected_mm,
                count,
                pitch_mm,
                corner_mm,
                middle_mm,
                ..
            } => {
                let size = size.as_deref();
                let mut holes = self.holes(part, *hole_kind, size, *diameter_mm, *corrected_mm)?;
                if let Some(corner_mm) = corner_mm {
                    self.keep_in_corners(part, &mut holes, *corner_mm)?;
                }
                if let Some(middle_mm) = middle_mm {
                    self.keep_at(part, &mut holes, *middle_mm)?;
                }
                self.enough(part, &holes, *count, *pitch_mm)
            }
            Check::Spacing { holes, mm, .. } => {
                let mut found = Vec::new();
                for h in holes {
                    let sort =
                        self.holes(part, h.hole_kind, h.size.as_deref(), h.diameter_mm, 0.0)?;
                    self.enough(part, &sort, 1, None)?;
                    found.push(sort);
                }
                let nearest = self.nearest(part, &found[0], &found[1])?;
                as_far_as(nearest, *mm, format!("{} mm apart", round(nearest)))
            }
            Check::Slot {
                width_mm,
                between_mm,
                count,
                pitch_mm,
                ..
            } => self.slots(part, *width_mm, *between_mm, *count, *pitch_mm),
            Check::Section {
                axis,
                at_mm,
                mm,
                middle_mm,
                area_mm2,
                tol_mm,
                tol_pct,
                ..
            } => {
                let (cut, area) = self.section(part, *axis, *at_mm)?;
                let have: [f64; 2] = std::array::from_fn(|i| cut[1][i] - cut[0][i]);
                let middle: [f64; 2] = std::array::from_fn(|i| (cut[0][i] + cut[1][i]) / 2.0);
                let shown = format!(
                    "{} x {} mm with its middle at ({}, {}), {} mm²",
                    round(have[0]),
                    round(have[1]),
                    round(middle[0]),
                    round(middle[1]),
                    round(area)
                );
                let near = |have: [f64; 2], want: &Option<[f64; 2]>| {
                    want.is_none_or(|w| have.iter().zip(w).all(|(h, w)| (h - w).abs() <= *tol_mm))
                };
                let as_large =
                    area_mm2.is_none_or(|a| (area - a).abs() <= a.abs() * tol_pct / 100.0);
                if near(have, mm) && near(middle, middle_mm) && as_large {
                    Ok(shown)
                } else {
                    Err(format!("the cut is {shown}"))
                }
            }
            Check::Feature {
                feature,
                count,
                with,
                ..
            } => {
                let found = self
                    .features(part)
                    .into_iter()
                    .filter(|f| f["type"] == feature.as_str() && f["suppressed"] != true)
                    .filter(|f| with.iter().all(|(k, v)| self.is(&f[k], v)))
                    .count();
                if *count == 0 && found > 0 {
                    Err(format!("{found} {feature} feature(s), and none is right"))
                } else if found >= *count {
                    Ok(format!("{found} {feature} feature(s)"))
                } else {
                    Err(format!(
                        "{found} {feature} feature(s), and {count} are needed"
                    ))
                }
            }
            Check::ChecksPass { .. } => {
                self.verify(json!({ "id": "hidden", "kind": "checks_pass", "part": part }))
            }
            Check::FitsTarget { .. } => {
                self.verify(json!({ "id": "hidden", "kind": "fits_target", "part": part }))
            }
            Check::MadeFor { materials, .. } => {
                let (_, target) = made_for(&self.state, part).ok_or("it has no target")?;
                let id = target.map_err(|e| e.to_string())?.material.id;
                if materials.contains(&id) {
                    Ok(format!("made for {id}"))
                } else {
                    Err(format!("it is made for {id}"))
                }
            }
            Check::Bought { .. } => match self.state.is_bought(part) {
                true => Ok("nobody prints it".into()),
                false => Err("it is a part to print".into()),
            },
            Check::PrintCheck { check, status, .. } => {
                let read = self.read(
                    "check_printability",
                    json!({ "part": part, "checks": [check] }),
                )?;
                let result = read["results"]
                    .as_array()
                    .and_then(|r| r.iter().find(|r| r["check"] == check.as_str()))
                    .ok_or_else(|| format!("check_printability gave no {check} result"))?;
                if result["status"] == status.as_str() {
                    Ok(format!("{check} {status}"))
                } else {
                    Err(format!("{check} is {}: {result}", result["status"]))
                }
            }
            Check::Exported { format, faces, .. } => self.exported(part, *format, faces),
        }
    }

    /// The file `export` makes of `part` as it is saved, by its name:
    /// `<name>-<version>.<format>` (F-702, AD-14), and for an outline
    /// `<name>-<version>-<face>.<format>` with one of `faces` (F-703).
    fn exported(&self, part: &str, format: FileFormat, faces: &[String]) -> Measured {
        let values = self.state.params().evaluate();
        let request = rebuild::part_request(&self.state, part, &values)
            .map_err(|e| e.to_string())?
            .ok_or("the part has no shape to export")?;
        let mut version = rebuild::version(&request);
        version.truncate(VERSION_DIGITS);
        let name = display::file_stem(&display::of_part(&self.state, part), part);
        let (stem, ending) = (format!("{name}-{version}"), format.ending());
        if faces.is_empty() {
            return self.file(&[format!("{stem}.{ending}")]);
        }
        let of = |face: &String| format!("{stem}-{}.{ending}", face_tag(face));
        self.file(&faces.iter().map(of).collect::<Vec<_>>())
    }

    /// The glTF file of everything that is placed (F-703). Its version is
    /// that of the file itself, so any will do: the round changes nothing.
    fn exported_assembly(&self) -> Measured {
        let whole = |file: &&String| file.starts_with("assembly-") && file.ends_with(".glb");
        let file = self.files.iter().find(whole);
        file.map(|file| format!("exports/{file}"))
            .ok_or_else(|| self.no_file("assembly-<version>.glb"))
    }

    /// The first of `names` that `exports/` holds.
    fn file(&self, names: &[String]) -> Measured {
        let there = names.iter().find(|name| self.files.contains(name));
        there
            .map(|name| format!("exports/{name}"))
            .ok_or_else(|| self.no_file(&names.join(" or ")))
    }

    fn no_file(&self, wanted: &str) -> String {
        let there = self.files.join(", ");
        format!("there is no exports/{wanted}; the folder has [{there}]")
    }

    /// A read tool on the saved model.
    fn read(&mut self, tool: &str, input: Value) -> Result<Value, String> {
        let envelope = self.path.core_read(tool, &input);
        if envelope.ok {
            Ok(Value::Object(envelope.measure))
        } else {
            Err(envelope
                .error
                .map_or_else(|| format!("{tool} failed"), |e| e.message.clone()))
        }
    }

    /// One assertion, measured by Verify as a plan's would be (AD-18).
    fn verify(&mut self, assertion: Value) -> Measured {
        self.verdict(json!({ "assertions": [assertion] }), None)
    }

    /// What Verify says to the check `id` of `plan`, or to its first one.
    fn verdict(&mut self, mut plan: Value, id: Option<&str>) -> Measured {
        plan["steps"] = json!(["the hidden check"]);
        let plan: SubmitPlanInput = serde_json::from_value(plan)
            .map_err(|e| format!("the check does not make a plan: {e}"))?;
        let verdict = self.path.verify(&plan, Depth::Full, None);
        let asked = |check: &&acw_tools::verify::Check| id.is_none_or(|id| check.id == id);
        let Some(found) = verdict.checks.iter().find(asked) else {
            return Err("Verify measured nothing".into());
        };
        let said = found
            .measured_mm
            .map(|m| format!("measured {}", round(m)))
            .into_iter()
            .chain(found.detail.clone())
            .collect::<Vec<_>>()
            .join(", ");
        match found.status {
            Status::Passed => Ok(if said.is_empty() {
                "passed".into()
            } else {
                said
            }),
            Status::Failed | Status::Warned => Err(said),
            Status::Pending | Status::Unchecked => Err(format!("not checked: {said}")),
        }
    }

    fn boxed(&mut self, part: &str, want: [f64; 3], tol_mm: f64) -> Measured {
        let read = self.read("measure", json!({ "part": part, "what": "bbox" }))?;
        let size: Vec<f64> = read["bbox_mm"]["size"]
            .as_array()
            .map(|s| s.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        if size.len() != 3 {
            return Err(format!("measure gave no box: {read}"));
        }
        let mut have = size.clone();
        have.sort_by(f64::total_cmp);
        let mut want = want.to_vec();
        want.sort_by(f64::total_cmp);
        let shown = format!(
            "{} x {} x {} mm",
            round(size[0]),
            round(size[1]),
            round(size[2])
        );
        if have.iter().zip(&want).all(|(h, w)| (h - w).abs() <= tol_mm) {
            Ok(shown)
        } else {
            Err(format!("the box is {shown}"))
        }
    }

    /// Every place with its part, how the part stands there, and the part's
    /// box as it is modeled. A place that cannot be worked out is an error.
    fn stands(&mut self) -> Result<Vec<Stand>, String> {
        let mut boxes = BTreeMap::new();
        // A bought component that stands by itself has the size of its spec.
        let values = self.state.params().evaluate();
        for bought in carried::all(&self.state) {
            let spec = (self.state.component(bought.component))
                .ok_or_else(|| format!("{}: the project holds no spec of it", bought.part))
                .and_then(|spec| acw_core::component::pinned(bought.component, spec))
                .and_then(|spec| acw_core::component::at_length(spec, bought.length, &values))?;
            let takes = spec.takes();
            // How far all its blocks reach along X, Y and Z, below and above.
            let along = |axis: usize, end: usize| {
                let way = std::array::from_fn(|i| f64::from(i == axis));
                let ends = takes.iter().map(|(_, block)| block.reach(way)[end]);
                ends.reduce(if end == 0 { f64::min } else { f64::max })
                    .unwrap_or_default()
            };
            let corners = [0, 1].map(|end| [0, 1, 2].map(|axis| along(axis, end)));
            boxes.insert(bought.part.to_string(), corners);
        }
        for part in self.made() {
            // The rebuild is kept, so the part's places wait for nothing.
            self.path.shown(&[&part]);
            let corners = self
                .box_of(&part, None)
                .map_err(|e| format!("{part}: {e}"))?;
            boxes.insert(part, corners);
        }
        let mut stands = Vec::new();
        for (place, placed) in self.path.places() {
            let pose = match placed {
                Placed::At(pose) => pose,
                Placed::Waits => return Err(format!("{place} was not worked out")),
                Placed::Nowhere(err) => return Err(format!("{place}: {}", err.message)),
            };
            let part = self.state.placement(&place).map(|p| p.part.clone());
            let Some((part, [min, max])) =
                part.and_then(|part| boxes.get(&part).map(|corners| (part, *corners)))
            else {
                return Err(format!("{place} places no part"));
            };
            stands.push(Stand {
                place,
                part,
                pose,
                min,
                max,
            });
        }
        Ok(stands)
    }

    /// Whether the placed parts of one size, or the places of `part` alone,
    /// stand at `want` and nowhere else.
    fn placed(
        &mut self,
        part: Option<&str>,
        mm: [f64; 3],
        want: &[[f64; 3]],
        tol_mm: f64,
    ) -> Measured {
        let mut open = want.to_vec();
        let (mut all, mut stray) = (Vec::new(), Vec::new());
        for stand in self.stands()? {
            let (min, max) = stand.pose.box_of(stand.min, stand.max);
            let size: [f64; 3] = std::array::from_fn(|i| max[i] - min[i]);
            let middle: [f64; 3] = std::array::from_fn(|i| (min[i] + max[i]) / 2.0);
            let shown = format!("{} {} at {}", stand.place, triple(size), triple(middle));
            all.push(shown.clone());
            let of_part = part.is_none_or(|part| stand.part == part);
            if !of_part || !close(size, mm, tol_mm) {
                continue;
            }
            match open.iter().position(|p| close(*p, middle, tol_mm)) {
                Some(at) => drop(open.remove(at)),
                None => stray.push(shown),
            }
        }
        if open.is_empty() && stray.is_empty() {
            Ok(all.join("; "))
        } else {
            let missing: Vec<_> = open.iter().map(|p| triple(*p)).collect();
            Err(format!(
                "nothing at [{}], and not asked for: [{}]; the places are: {}",
                missing.join("; "),
                stray.join("; "),
                all.join("; ")
            ))
        }
    }

    /// Whether a joint moves a part as [`Check::Moves`] says.
    fn moves(&mut self, check: &Check) -> Measured {
        let Check::Moves {
            mm,
            way,
            axis,
            through_mm,
            range,
            with_mm,
            tol_mm,
        } = check
        else {
            return Err("this is no check of a joint".into());
        };
        let sizes: BTreeMap<String, [f64; 3]> = (self.stands()?.into_iter())
            .map(|stand| {
                let (min, max) = stand.pose.box_of(stand.min, stand.max);
                (stand.place, std::array::from_fn(|i| max[i] - min[i]))
            })
            .collect();
        let placed = self.path.places();
        let net = Net::of(&self.state);
        let mut others = Vec::new();
        for (name, joined) in self.path.joints(&placed) {
            let Some(joint) = self.state.joint(&name) else {
                continue;
            };
            let (axle, goes) = match joined {
                Jointed::At { axles, range } => (axles.map(|(_, on)| on), range),
                Jointed::Waits => return Err(format!("{name} was not worked out")),
                Jointed::Nowhere(err) => return Err(format!("{name}: {}", err.message)),
            };
            let size = sizes.get(&joint.moves).copied().unwrap_or_default();
            let mut taken: Vec<[f64; 3]> = (net.carried(&joint.moves).iter())
                .filter_map(|place| sizes.get(place).copied())
                .collect();
            let goes_far = goes.map_or("nowhere".to_string(), |goes| {
                let ends = format!("{} to {}", round(goes.lowest), round(goes.highest));
                if goes.free { "all round".into() } else { ends }
            });
            let shown = format!(
                "{name} ({:?}) moves {} {}, {goes_far}, with {} other(s)",
                joint.kind,
                joint.moves,
                axle.map_or("along".to_string(), |at| format!(
                    "about {} at {}",
                    triple(at.direction),
                    triple(at.point)
                )),
                taken.len()
            );
            let kind = match way {
                Way::Turns => Kind::Revolute,
                Way::Slides => Kind::Slider,
                Way::Swings => Kind::Ball,
            };
            let on_line = axle.is_some_and(|at| {
                let off: [f64; 3] = std::array::from_fn(|i| {
                    let free = *way != Way::Swings && i == *axis as usize;
                    if free {
                        0.0
                    } else {
                        at.point[i] - through_mm[i]
                    }
                });
                close(off, [0.0; 3], *tol_mm)
                    && (*way == Way::Swings || at.direction[*axis as usize] >= 1.0 - SAME_WAY)
            });
            let far = goes.is_some_and(|goes| match range {
                None => goes.free,
                Some([from, to]) => {
                    !goes.free
                        && (goes.lowest - from).abs() <= *tol_mm
                        && (goes.highest - to).abs() <= *tol_mm
                }
            });
            let all = taken.len() == with_mm.len()
                && with_mm.iter().all(|want| {
                    let at = taken.iter().position(|size| close(*size, *want, *tol_mm));
                    at.map(|at| taken.swap_remove(at)).is_some()
                });
            if joint.kind == kind && close(size, *mm, *tol_mm) && on_line && far && all {
                return Ok(shown);
            }
            others.push(shown);
        }
        Err(match others.as_slice() {
            [] => "the project has no joint that moves".into(),
            others => format!("no joint does; there are: {}", others.join("; ")),
        })
    }

    /// Whether every part has a place, and no two of them run into each
    /// other or stand closer than `min_mm`, as `check_collisions` finds it.
    fn clear(&mut self, min_mm: f64) -> Measured {
        let clearance_mm = (min_mm - AIR_SLACK_MM).max(0.0);
        let read = self.read("check_collisions", json!({ "clearance_mm": clearance_mm }))?;
        let count = |field: &str| read[field].as_u64().unwrap_or(u64::MAX);
        if count("not_placed_count") > 0 || count("not_compared_count") > 0 {
            return Err(format!(
                "not every part was compared: without a place {}, not compared {}",
                read["not_placed"], read["not_compared"]
            ));
        }
        if count("no_room_count") > 0 {
            return Err(format!("a space is too small: {}", read["no_room"]));
        }
        if count("finding_count") == 0 {
            return Ok("no two parts are in each other's way".into());
        }
        let side = |s: &Value| {
            let name = s["item"].as_str().or(s["place"].as_str());
            name.unwrap_or_default().to_string()
        };
        let found = read["findings"].as_array().into_iter().flatten().map(|f| {
            let how = match (f["volume_mm3"].as_f64(), f["gap_mm"].as_f64()) {
                (Some(_), _) if f["zone"].is_string() => {
                    format!("share the room for {}", f["zone"])
                }
                (Some(volume), _) => format!("share {} mm³", round(volume)),
                (_, Some(gap)) => format!("are {} mm apart", round(gap)),
                _ => "are in each other's way".into(),
            };
            format!("{} and {} {how}", side(&f["a"]), side(&f["b"]))
        });
        Err(found.collect::<Vec<_>>().join("; "))
    }

    /// Whether every part has a place, none is in another, and each can be
    /// put in where it stands, as `check_collisions` finds it.
    fn assembled(&mut self) -> Measured {
        self.clear(0.0)?;
        let read = self.read("check_collisions", json!({ "clearance_mm": 0 }))?;
        if read["not_looked_at_count"] != 0 {
            let not = &read["not_looked_at"];
            return Err(format!("not every part was looked at: {not}"));
        }
        if read["stuck_count"] == 0 {
            return Ok("everything can be put in".into());
        }
        let name = |thing: &Value| {
            let place = thing["place"].as_str().unwrap_or_default();
            match thing["item"].as_str() {
                Some(item) => format!("{item} in {place}"),
                None => place.to_string(),
            }
        };
        let stuck = read["stuck"].as_array().into_iter().flatten().map(|one| {
            let by = one["by"].as_array().into_iter().flatten().map(name);
            let by = by.collect::<Vec<_>>().join(" and ");
            format!("{} is stuck: {by}", name(&one["what"]))
        });
        Err(stuck.collect::<Vec<_>>().join("; "))
    }

    /// Whether the front axle carries `front_pct` of all there is, within
    /// `tol_points`.
    fn balance(&mut self, front_pct: f64, tol_points: f64) -> Measured {
        let read = self.read("check_balance", json!({}))?;
        if read["complete"] != true {
            return Err(format!("not in the sum: {}", read["not_counted"]));
        }
        let Some(is) = read["axles"]["front_pct"].as_f64() else {
            return Err("there are no two axles".into());
        };
        let shown = format!("{is} % in front, {} g in all", read["mass_g"]);
        if (is - front_pct).abs() <= tol_points {
            Ok(shown)
        } else {
            Err(shown)
        }
    }

    /// Whether every part goes past the others with `min_mm` of air while the
    /// joints move, as `check_collisions` finds it.
    fn moves_freely(&mut self, min_mm: f64) -> Measured {
        self.clear(0.0)?;
        let call = json!({ "clearance_mm": min_mm, "moving": true });
        let read = &self.read("check_collisions", call)?["on_the_way"];
        if read["not_compared_count"] != 0 {
            let not = &read["not_compared"];
            return Err(format!("not every part was looked at on the way: {not}"));
        }
        let place = |side: &Value| side["place"].as_str().unwrap_or_default().to_string();
        let found = read["findings"].as_array().into_iter().flatten().map(|f| {
            let how = match f["gap_mm"].as_f64() {
                Some(gap) => format!("come as near as {} mm", round(gap)),
                None => "run into each other".into(),
            };
            let (a, b, moved) = (place(&f["a"]), place(&f["b"]), &f["moved"]);
            format!("{a} and {b} {how} at {moved}")
        });
        let found: Vec<String> = found.collect();
        if found.is_empty() {
            return Ok("nothing is in the way while the joints move".into());
        }
        Err(found.join("; "))
    }

    /// Whether the first part, moved by `pull_mm` from each of its places,
    /// runs into the second, and not before it has gone `air_mm` that way.
    fn held(&mut self, parts: &[String; 2], pull_mm: [f64; 3], air_mm: Option<f64>) -> Measured {
        let long = pull_mm.iter().map(|mm| mm * mm).sum::<f64>().sqrt();
        if let Some(air) = air_mm {
            let freely = pull_mm.map(|mm| mm / long * (air - AIR_SLACK_MM).max(0.0));
            if let Some(mm3) = self.pulled(parts, freely)? {
                let (pull, mm3) = (triple(freely), round(mm3));
                return Err(format!("a pull of {pull} is stopped already: {mm3} mm³"));
            }
        }
        let pull = triple(pull_mm);
        match self.pulled(parts, pull_mm)? {
            Some(mm3) => Ok(format!("a pull of {pull} is stopped: {} mm³", round(mm3))),
            None => Err(format!("nothing stops a pull of {pull}")),
        }
    }

    /// How much the first part shares with the second once it is moved by
    /// `pull_mm` from each of its places, if they meet. The move is made on a
    /// copy of the saved model.
    fn pulled(&mut self, parts: &[String; 2], pull_mm: [f64; 3]) -> Result<Option<f64>, String> {
        let mut change = ChangeSet::default();
        let mut places = [Vec::new(), Vec::new()];
        for (id, place) in self.state.placements() {
            let bought = carried::carried(&self.state, &place.part).map(|of| of.component);
            let is = |name: &String| *name == place.part || bought == Some(name.as_str());
            let Some(at) = parts.iter().position(is) else {
                continue;
            };
            places[at].push(id.to_string());
            if at == 0 {
                // There an offset runs along the interface's own axes.
                if place.on.skeleton().is_none() {
                    return Err(format!("{id} does not stand on the skeleton"));
                }
                let mut pulled = place.clone();
                let from = place.offset.clone();
                let from = from.unwrap_or_else(|| std::array::from_fn(|_| "0 mm".into()));
                pulled.offset = Some(std::array::from_fn(|i| {
                    let sign = if pull_mm[i] < 0.0 { '-' } else { '+' };
                    format!("({}) {sign} {} mm", from[i], pull_mm[i].abs())
                }));
                change = change.set_placement(id, pulled);
            }
        }
        if let Some(at) = places.iter().position(Vec::is_empty) {
            return Err(format!("{} has no place", parts[at]));
        }
        let mut after = self.state.clone();
        after.apply(&change).map_err(|e| e.to_string())?;
        let mut moved = Measurer::new(self.path_of, after, self.files, self.answer);
        let read = moved.read("check_collisions", json!({}))?;
        let is = |side: &Value, at: usize| places[at].iter().any(|p| side["place"] == p.as_str());
        let shared = read["findings"].as_array().into_iter().flatten().find(|f| {
            let (a, b) = (&f["a"], &f["b"]);
            // What enters the room a component keeps free does not stop it.
            f["volume_mm3"].is_number()
                && f["zone"].is_null()
                && (is(a, 0) && is(b, 1) || is(a, 1) && is(b, 0))
        });
        Ok(shared.and_then(|f| f["volume_mm3"].as_f64()))
    }

    /// Whether the component with the id `wanted` stands in the project by
    /// itself and once, with a hole of a part to make at each of its screws,
    /// the way round and at the place on an axis that are asked for.
    fn mounted(&mut self, wanted: &str, up: Option<[f64; 3]>, at: Option<(Axis, f64)>) -> Measured {
        let places: Vec<String> = self
            .state
            .placements()
            .filter(|(_, held)| {
                carried::carried(&self.state, &held.part).is_some_and(|of| of.component == wanted)
            })
            .map(|(place, _)| place.to_string())
            .collect();
        let [place] = places.as_slice() else {
            let all: Vec<&str> = carried::all(&self.state).map(|of| of.component).collect();
            return Err(format!(
                "it stands by itself {} times; by themselves stand [{}]",
                places.len(),
                all.join(", ")
            ));
        };
        let values = self.state.params().evaluate();
        let spec = carried::set_at(&self.state, &values, place)?;
        let pose = carried::stands(&self.state, &values, place).map_err(|e| e.to_string())?;
        let origin = pose.apply([0.0; 3]);
        let tip = pose.apply([0.0, 0.0, 1.0]);
        let way: [f64; 3] = std::array::from_fn(|i| tip[i] - origin[i]);
        if let Some(up) = up {
            let along: f64 = way.iter().zip(up).map(|(a, b)| a * b).sum();
            if along < 1.0 - SAME_WAY {
                return Err(format!("it points along {}", triple(way)));
            }
        }
        let middle = pose.apply(spec.extent_mm().map(|[low, high]| (low + high) / 2.0));
        if let Some((axis, mm)) = at
            && (middle[axis as usize] - mm).abs() > PITCH_SLACK_MM
        {
            return Err(format!("the middle of its body is at {}", triple(middle)));
        }
        let mut missed = Vec::new();
        for holder in self.made() {
            // A plan has an assertion of its own, which nobody reads here.
            let held = json!({
                "assertions": [{ "id": "hidden", "kind": "fits_target", "part": holder }],
                "components": [{ "part": place, "component": wanted, "at_mm": origin,
                                 "held_by": holder }],
            });
            match self.verdict(held, Some(&format!("components.{place}"))) {
                Ok(_) => {
                    let middle = triple(middle);
                    return Ok(format!("{holder} holds it, its body around {middle}"));
                }
                Err(why) => missed.push(format!("{holder}: {why}")),
            }
        }
        Err(match missed.is_empty() {
            true => "no part is made that could hold it".into(),
            false => missed.join("; "),
        })
    }

    /// Whether `count` holes of the first part each lie on one line with a
    /// hole of the second, where the parts stand in the project.
    fn in_line(&mut self, parts: &[String; 2], sorts: &[HoleSort; 2], count: usize) -> Measured {
        let stands = self.stands()?;
        let mut lines = Vec::new();
        for (part, sort) in parts.iter().zip(sorts) {
            self.resolve(&Some(part.clone()))?;
            let size = sort.size.as_deref();
            let holes = self.holes(part, sort.hole_kind, size, sort.diameter_mm, 0.0)?;
            let axes = self.axes(part, &holes.walls)?;
            let of_part = stands.iter().filter(|s| s.part == *part);
            let placed: Vec<Line> = of_part
                .flat_map(|s| axes.iter().map(|axis| axis.placed(&s.pose)))
                .collect();
            if placed.is_empty() {
                let why = if axes.is_empty() {
                    format!("no such hole (others: {})", holes.others.join("; "))
                } else {
                    "no place".into()
                };
                return Err(format!("{part} has {why}"));
            }
            lines.push(placed);
        }
        let of_second = lines.pop().unwrap_or_default();
        let of_first = lines.pop().unwrap_or_default();
        let mut open = of_second.clone();
        let mut alone = Vec::new();
        for line in &of_first {
            match open.iter().position(|other| line.is(other)) {
                Some(at) => drop(open.remove(at)),
                None => alone.push(triple(line.point)),
            }
        }
        let met = of_first.len() - alone.len();
        let shown = format!("{met} hole(s) in line");
        if met >= count {
            Ok(shown)
        } else {
            let open: Vec<_> = open.iter().map(|line| triple(line.point)).collect();
            Err(format!(
                "{shown}, and {count} are needed; {} has others at [{}], {} at [{}]",
                parts[0],
                alone.join("; "),
                parts[1],
                open.join("; ")
            ))
        }
    }

    /// The axes of round faces of a part, in the part's own space, as the
    /// worker gives them with the rebuild.
    fn axes(&mut self, part: &str, walls: &[String]) -> Result<Vec<Line>, String> {
        let shown = self.path.shown(&[part]);
        let rebuilt = shown.into_iter().find_map(|(id, shown)| match shown {
            Shown::Request {
                outcome: Some(Ok(rebuilt)),
                ..
            } if id == part => Some(rebuilt),
            _ => None,
        });
        let rebuilt = rebuilt.ok_or_else(|| format!("{part} has no rebuild"))?;
        let bodies = rebuilt["bodies"].as_object();
        let frame = |wall: &String| {
            bodies.into_iter().flat_map(|b| b.values()).find_map(|b| {
                let frame = b["frames"].get(wall)?;
                serde_json::from_value::<Frame>(frame.clone()).ok()
            })
        };
        walls
            .iter()
            .map(|wall| {
                let found = frame(wall).and_then(|f| Some((f.point, f.direction?)));
                let (point, way) = found.ok_or_else(|| format!("{wall} lies on no one axis"))?;
                Ok(Line { point, way })
            })
            .collect()
    }

    /// The size and the middle of the box around all the placed parts, and
    /// their solid volume together.
    fn together(&mut self) -> Result<([f64; 3], [f64; 3], f64), String> {
        let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let mut volume = 0.0;
        let stands = self.stands()?;
        if stands.is_empty() {
            return Err("no part has a place".into());
        }
        for stand in &stands {
            let (min, max) = stand.pose.box_of(stand.min, stand.max);
            low = std::array::from_fn(|i| low[i].min(min[i]));
            high = std::array::from_fn(|i| high[i].max(max[i]));
            volume += self.solid(&stand.part)?;
        }
        Ok((
            std::array::from_fn(|i| high[i] - low[i]),
            std::array::from_fn(|i| (low[i] + high[i]) / 2.0),
            volume,
        ))
    }

    /// The solid volume of a part, in mm³.
    fn solid(&mut self, part: &str) -> Result<f64, String> {
        let read = self.read("mass_properties", json!({ "part": part }))?;
        read["volume_mm3"]
            .as_f64()
            .ok_or_else(|| format!("mass_properties gave no volume: {read}"))
    }

    fn volume(&mut self, part: &str, want: f64, tol_pct: f64) -> Measured {
        let have = self.solid(part)?;
        let shown = format!("{} mm³", round(have));
        if (have - want).abs() <= want.abs() * tol_pct / 100.0 {
            Ok(shown)
        } else {
            Err(format!("the volume is {shown}"))
        }
    }

    /// What the pieces that `part` is printed in come to (F-803).
    fn pieces(&mut self, part: &str, count: usize, tol_pct: f64) -> Measured {
        let ids: Vec<String> = pieces::of(&self.state, part)
            .into_iter()
            .map(str::to_string)
            .collect();
        if ids.len() != count {
            return Err(match ids.is_empty() {
                true => format!("{part} is printed in one piece"),
                false => format!("{part} is printed in {}", ids.join(", ")),
            });
        }
        let split = (self.state.part(part))
            .and_then(Split::read)
            .ok_or_else(|| format!("nothing says where {part} is cut"))?;
        for cut in &split.cuts {
            if !split.joints.iter().any(|joint| joint.cut == cut.id) {
                return Err(format!("no joint holds the pieces together at {}", cut.id));
            }
        }
        let mut volume = 0.0;
        for piece in &ids {
            self.verify(json!({ "id": "hidden", "kind": "fits_target", "part": piece }))
                .map_err(|why| format!("{piece}: {why}"))?;
            let numbered = pieces::own(&self.state, piece)
                .iter()
                .any(|f| f["id"] == pieces::NUMBER && f["suppressed"] != true);
            if !numbered {
                return Err(format!("{piece} has no number"));
            }
            volume += self.solid(piece)?;
        }
        let whole = self.solid(part)?;
        let shown = format!(
            "{} with {} mm³ of {} mm³",
            ids.join(", "),
            round(volume),
            round(whole)
        );
        if (volume - whole).abs() <= whole * tol_pct / 100.0 {
            Ok(shown)
        } else {
            Err(shown)
        }
    }

    /// The box and the area of the face a flat cut through the part makes,
    /// square to `axis` and `at_mm` in from the low side of the part's box.
    /// The box is along the other two axes, from the box's lowest corner.
    ///
    /// The kernel cuts: on a copy of the model, the part keeps only a slice
    /// [`SLICE_MM`] thick there, so the slice's volume over its thickness is
    /// the area.
    fn section(
        &mut self,
        part: &str,
        axis: Axis,
        at_mm: f64,
    ) -> Result<([[f64; 2]; 2], f64), String> {
        let [low, high] = self.box_of(part, None)?;
        // The sketch's plane, its two axes, and which way its normal looks
        // (Appendix B, 4.2).
        let (along, across, plane, sense) = match axis {
            Axis::X => (0, [1, 2], "YZ", 1.0),
            Axis::Y => (1, [0, 2], "XZ", -1.0),
            Axis::Z => (2, [0, 1], "XY", 1.0),
        };
        let mm = |value: f64| format!("{value} mm");
        let size = across.map(|i| mm(high[i] - low[i] + 2.0));
        let centre = across.map(|i| mm((low[i] + high[i]) / 2.0));
        let graph = self.state.part(part);
        let graph = graph.ok_or_else(|| format!("there is no part {part:?}"))?;
        // A mirrored part takes no features of its own while it follows
        // another one.
        let mut graph = mirrored::set_free(graph);
        let bodies = bodies_of(&graph);
        let features = graph["features"]
            .as_array_mut()
            .ok_or("the part has no feature")?;
        // The slice needs no reason of its own: it borrows the last one.
        let intent = features.last().map(|f| f["intent"].clone());
        features.push(json!({
            "id": "hidden_cut", "type": "sketch", "intent": intent,
            "on": { "plane": plane, "offset": mm(sense * (low[along] + at_mm)) },
            "entities": [{ "id": "all", "rect": {
                "centre": centre, "length": size[0], "width": size[1] } }],
        }));
        for (n, body) in bodies.iter().enumerate() {
            features.push(json!({
                "id": format!("hidden_slice_{n}"), "type": "extrude", "intent": intent,
                "body": body, "profile": "hidden_cut", "distance": mm(SLICE_MM),
                "direction": "symmetric", "operation": "intersect",
            }));
        }
        let mut sliced = self.state.clone();
        sliced
            .apply(&ChangeSet::default().set_part(part, graph))
            .map_err(|e| e.to_string())?;
        let mut slice = Measurer::new(self.path_of, sliced, self.files, self.answer);
        let [from, to] = slice.box_of(part, None)?;
        let volume = slice.solid(part)?;
        let flat = |corner: [f64; 3]| across.map(|i| corner[i] - low[i]);
        Ok(([flat(from), flat(to)], volume / SLICE_MM))
    }

    /// The part's features, as its graph holds them.
    fn features(&self, part: &str) -> Vec<Value> {
        self.state
            .part(part)
            .and_then(|g| g["features"].as_array().cloned())
            .unwrap_or_default()
    }

    /// Whether a feature's input is what the check wants. A number is a
    /// length in mm: the graph holds lengths as expressions, which may use
    /// a parameter (F-102).
    fn is(&self, have: &Value, want: &Value) -> bool {
        match (have.as_str(), want.as_f64()) {
            (Some(source), Some(want)) => self
                .state
                .params()
                .evaluate()
                .resolve(source, Dimension::LENGTH)
                .is_ok_and(|mm| (mm - want).abs() <= LENGTH_SLACK_MM),
            _ => have == want,
        }
    }

    /// The names of the part's cylindrical faces.
    fn cylinders(&mut self, part: &str) -> Result<Vec<String>, String> {
        let read = self.read("find_faces", json!({ "part": part, "surface": "cylinder" }))?;
        Ok(read["faces"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| f["name"].as_str().map(str::to_string))
            .collect())
    }

    /// The holes of one sort the part has.
    fn holes(
        &mut self,
        part: &str,
        kind: HoleKind,
        size: Option<&str>,
        diameter_mm: Option<f64>,
        corrected_mm: f64,
    ) -> Result<Holes, String> {
        match (kind.rules(), size, diameter_mm) {
            (None, _, Some(d)) => self.plain_holes(part, d),
            (Some(rules), Some(size), _) => self.fit_holes(part, kind, rules, size, corrected_mm),
            _ => Err("the check names no size or diameter".into()),
        }
    }

    /// The plain holes of `diameter_mm`: the cylindrical faces of that
    /// diameter, however they were made, so a circle in the first sketch
    /// counts as a drilled hole does. A rounded outside of the same
    /// diameter would count too, so a task also checks the volume or picks
    /// diameters its outside does not have.
    fn plain_holes(&mut self, part: &str, diameter_mm: f64) -> Result<Holes, String> {
        let mut holes = Holes::of(diameter_mm);
        for face in self.cylinders(part)? {
            let read = self.read(
                "measure",
                json!({ "part": part, "what": "radius", "refs": [{ "face": face, "expect": "all" }] }),
            )?;
            match read["radius_mm"].as_f64().map(|r| r * 2.0) {
                Some(d) if (d - diameter_mm).abs() <= HOLE_SLACK_MM => holes.walls.push(face),
                Some(d) => holes.others.push(format!("{face} is {} mm", round(d))),
                None => return Err(format!("measure gave no radius of {face}: {read}")),
            }
        }
        Ok(holes)
    }

    /// The holes of a kind the part has: each `hole` feature's diameter,
    /// measured by Verify, against the one the fit table gives, `corrected_mm`
    /// wider, and as many holes as it has walls, the copies of patterns and mirrors included.
    fn fit_holes(
        &mut self,
        part: &str,
        kind: HoleKind,
        rules: acw_rules::hole::HoleKind,
        size: &str,
        corrected_mm: f64,
    ) -> Result<Holes, String> {
        let want = self.fit_diameter(part, rules, size)? + corrected_mm;
        let walls = self.cylinders(part)?;
        let mut holes = Holes::of(want);
        for feature in self.features(part) {
            let of_kind = feature["type"] == "hole" && feature["kind"] == kind.name();
            let Some(id) = feature["id"].as_str().filter(|_| of_kind) else {
                continue;
            };
            if feature["suppressed"] == true {
                continue;
            }
            let measured = self.verify(json!({
                "id": "hidden", "kind": "hole", "part": part, "feature": id,
                "hole_kind": kind.name(), "size": size,
                "min_mm": want - HOLE_SLACK_MM, "max_mm": want + HOLE_SLACK_MM,
            }));
            match measured {
                Ok(_) => holes
                    .walls
                    .extend(walls.iter().filter(|w| is_wall_of(w, id)).cloned()),
                Err(why) => holes.others.push(format!("{id}: {why}")),
            }
        }
        Ok(holes)
    }

    /// Whether the holes are enough, and as far apart as they must be.
    fn enough(
        &mut self,
        part: &str,
        holes: &Holes,
        count: usize,
        pitch_mm: Option<f64>,
    ) -> Measured {
        let made = holes.walls.len();
        let mut shown = format!("{made} hole(s) of {} mm", round(holes.diameter_mm));
        if !holes.others.is_empty() {
            shown.push_str(&format!(" (others: {})", holes.others.join("; ")));
        }
        if made < count {
            return Err(format!("{shown}, and {count} are needed"));
        }
        let Some(want) = pitch_mm else {
            return Ok(shown);
        };
        let nearest = self.nearest(part, holes, holes)?;
        shown.push_str(&format!(", the nearest two {} mm apart", round(nearest)));
        as_far_as(nearest, want, shown)
    }

    /// The box of a part, or of one of its faces: its low and its high corner.
    fn box_of(&mut self, part: &str, face: Option<&str>) -> Result<[[f64; 3]; 2], String> {
        let mut input = json!({ "part": part, "what": "bbox" });
        if let Some(face) = face {
            input["refs"] = json!([{ "face": face, "expect": "all" }]);
        }
        let read = self.read("measure", input)?;
        let corner = |end: &str| serde_json::from_value(read["bbox_mm"][end].clone()).ok();
        match (corner("min"), corner("max")) {
            (Some(min), Some(max)) => Ok([min, max]),
            _ => Err(format!("measure gave no box: {read}")),
        }
    }

    /// Leaves only the holes in the corners of the part's box: their centres
    /// lie `corner_mm` in from two of its sides.
    fn keep_in_corners(
        &mut self,
        part: &str,
        holes: &mut Holes,
        corner_mm: f64,
    ) -> Result<(), String> {
        let [low, high] = self.box_of(part, None)?;
        for wall in std::mem::take(&mut holes.walls) {
            let [min, max] = self.box_of(part, Some(&wall))?;
            // Across the hole, its wall is as wide as the hole.
            let off_round = |i: &usize| (max[*i] - min[*i] - holes.diameter_mm).abs();
            let along = (0..3).max_by(|a, b| off_round(a).total_cmp(&off_round(b)));
            let from_sides: Vec<f64> = (0..3)
                .filter(|i| Some(*i) != along)
                .map(|i| {
                    let middle = (min[i] + max[i]) / 2.0;
                    (middle - low[i]).min(high[i] - middle)
                })
                .collect();
            let there = |mm: &f64| (mm - corner_mm).abs() <= PITCH_SLACK_MM;
            if from_sides.iter().all(there) {
                holes.walls.push(wall);
            } else {
                let both: Vec<String> =
                    from_sides.iter().map(|mm| round(*mm).to_string()).collect();
                holes.others.push(format!(
                    "{wall} is {} mm in from the sides, not {corner_mm}",
                    both.join(" and ")
                ));
            }
        }
        Ok(())
    }

    /// Leaves only the holes whose middle lies at `middle_mm` from the lowest
    /// corner of the part's box.
    fn keep_at(
        &mut self,
        part: &str,
        holes: &mut Holes,
        middle_mm: [f64; 3],
    ) -> Result<(), String> {
        let [low, _] = self.box_of(part, None)?;
        for wall in std::mem::take(&mut holes.walls) {
            let [min, max] = self.box_of(part, Some(&wall))?;
            let middle: [f64; 3] = std::array::from_fn(|i| (min[i] + max[i]) / 2.0 - low[i]);
            let there = |(have, want): (&f64, &f64)| (have - want).abs() <= PITCH_SLACK_MM;
            if middle.iter().zip(&middle_mm).all(there) {
                holes.walls.push(wall);
            } else {
                holes.others.push(format!(
                    "the middle of {wall} is at {}, not at {}",
                    triple(middle),
                    triple(middle_mm)
                ));
            }
        }
        Ok(())
    }

    /// How far the nearest two holes of `a` and `b` lie apart, centre to
    /// centre: the gap between their parallel walls and a radius on each
    /// side.
    fn nearest(&mut self, part: &str, a: &Holes, b: &Holes) -> Result<f64, String> {
        let mut nearest = f64::INFINITY;
        for one in &a.walls {
            for other in b.walls.iter().filter(|w| *w != one) {
                let gap = self.gap(part, one, other)?;
                nearest = nearest.min(gap + (a.diameter_mm + b.diameter_mm) / 2.0);
            }
        }
        Ok(nearest)
    }

    /// The shortest distance between two faces of the part.
    fn gap(&mut self, part: &str, one: &str, other: &str) -> Result<f64, String> {
        let read = self.read(
            "measure",
            json!({
                "part": part, "what": "distance",
                "refs": [
                    { "face": one, "expect": "all" },
                    { "face": other, "expect": "all" },
                ],
            }),
        )?;
        read["distance_mm"]
            .as_f64()
            .ok_or_else(|| format!("measure gave no distance: {read}"))
    }

    /// Whether the part has the slots a check asks for. A slot is two half
    /// round walls of its width. They open toward each other, so the gap
    /// between them is the distance between their centres. Two round holes
    /// can lie just as far apart, so the task checks the volume too
    /// ([`Check::Slot`]).
    fn slots(
        &mut self,
        part: &str,
        width_mm: f64,
        between_mm: f64,
        count: usize,
        pitch_mm: Option<f64>,
    ) -> Measured {
        let ends = self.plain_holes(part, width_mm)?;
        let mut slots = 0;
        let mut nearest = f64::INFINITY;
        let mut gaps = Vec::new();
        for (n, one) in ends.walls.iter().enumerate() {
            for other in &ends.walls[n + 1..] {
                let gap = self.gap(part, one, other)?;
                if (gap - between_mm).abs() <= PITCH_SLACK_MM {
                    slots += 1;
                } else {
                    nearest = nearest.min(gap + width_mm);
                    gaps.push(format!("{one} to {other} {} mm", round(gap)));
                }
            }
        }
        let mut shown = format!(
            "{slots} slot(s) of {between_mm} x {width_mm} mm from {} round end(s)",
            ends.walls.len()
        );
        if slots < count {
            gaps.extend(ends.others);
            return Err(format!(
                "{shown}, and {count} are needed (others: {})",
                gaps.join("; ")
            ));
        }
        let Some(want) = pitch_mm else {
            return Ok(shown);
        };
        shown.push_str(&format!(", the nearest two {} mm apart", round(nearest)));
        as_far_as(nearest, want, shown)
    }

    /// The diameter the rules engine gives a hole of `kind` and `size` with
    /// the part's fit table (F-503, AD-13).
    fn fit_diameter(
        &self,
        part: &str,
        kind: acw_rules::hole::HoleKind,
        size: &str,
    ) -> Result<f64, String> {
        let table = match Fits::of_part(&self.state, part) {
            Fits::Table { table, .. } => table,
            Fits::Missing(why) => return Err(why),
        };
        let parts = acw_rules::standard::builtin().map_err(|e| e.to_string())?;
        acw_rules::hole::hole(parts, kind, size, &table)
            .map(|h| h.diameter_mm)
            .map_err(|e| e.to_string())
    }
}

/// The bodies a part ends with: those its features make, without the
/// helpers a boolean uses up (Appendix B, 4.3).
fn bodies_of(graph: &Value) -> Vec<String> {
    let mut bodies = Vec::new();
    for feature in graph["features"].as_array().into_iter().flatten() {
        if feature["suppressed"] == true {
            continue;
        }
        if feature["operation"] == "new" {
            bodies.push(feature["body"].as_str().unwrap_or("main").to_string());
        }
        if feature["type"] == "boolean" {
            bodies.retain(|b| feature["tool"] != b.as_str());
        }
    }
    bodies
}

/// Whether two points, or two sizes, are the same within `tol_mm`.
fn close(a: [f64; 3], b: [f64; 3], tol_mm: f64) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= tol_mm)
}

/// Passes with what was shown when two holes lie as far apart as wanted.
fn as_far_as(have: f64, want: f64, shown: String) -> Measured {
    if (have - want).abs() <= PITCH_SLACK_MM {
        Ok(shown)
    } else {
        Err(format!("{shown}, not {want} mm"))
    }
}

/// Whether `face` is the wall of one of `hole`'s holes, or of a copy of
/// one, such as `row[2]/screws[a].wall` (Appendix B, 5.1).
fn is_wall_of(face: &str, hole: &str) -> bool {
    let own = face.rsplit('/').next().unwrap_or(face);
    own.strip_prefix(hole)
        .is_some_and(|rest| rest.starts_with('[') && rest.ends_with("].wall"))
}

/// A size or a point as the report shows it.
fn triple(mm: [f64; 3]) -> String {
    format!("({}, {}, {})", round(mm[0]), round(mm[1]), round(mm[2]))
}

/// A length as the report shows it: to a thousandth.
fn round(mm: f64) -> f64 {
    (mm * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use acw_core::assembly::Pose;
    use acw_core::decisions::Decision;

    use super::super::task::Wanted;
    use super::{Line, answered, is_wall_of, leaves_open, remembered, said, sentences, words};

    fn ways(ways: &[&str]) -> Vec<String> {
        ways.iter().map(ToString::to_string).collect()
    }

    /// A phrase is a run of words, and only its last word may go on.
    #[test]
    fn a_phrase_is_found_as_it_is_said() {
        let place = ways(&["no place", "isn't placed", "not compar"]);
        for (text, found) in [
            ("The nose has NO  place yet.", Some(("no place", 3))),
            ("- **Nose:** isn\u{2019}t placed", Some(("isn't placed", 1))),
            ("It was not\ncompared with them.", Some(("not compar", 2))),
            ("It runs into no other placed part.", None),
            ("With the nose placed, none collide.", None),
            ("I did not even compare it.", None),
            ("no", None),
            ("", None),
        ] {
            assert_eq!(said(&place, &words(text)), found, "{text}");
        }
        assert_eq!(said(&ways(&["", "-"]), &words("no place")), None);
    }

    /// The model words a decision as it likes. Its reason is not the
    /// decision, and one more than the user made is one too many.
    #[test]
    fn what_the_project_remembers_is_held_against_what_was_decided() {
        let decisions = |texts: &[&str]| -> Vec<Decision> {
            texts
                .iter()
                .map(|text| Decision {
                    decision: text.to_string(),
                    why: Some("Only M3 inserts at home".into()),
                    made: String::new(),
                })
                .collect()
        };
        let m3 = [ways(&["M3 insert"])];
        for right in [
            "Always M3 screws in heat-set inserts",
            "Use heat-set inserts (M3) wherever parts are screwed together",
        ] {
            assert!(remembered(&decisions(&[right]), &m3).is_ok(), "{right}");
        }
        for wrong in [
            &[][..],
            &["Always M4 screws in heat-set inserts"],
            &["Always M3 screws"],
            &["Always M3 screws in inserts", "Print everything in PLA"],
        ] {
            assert!(remembered(&decisions(wrong), &m3).is_err(), "{wrong:?}");
        }
        assert!(remembered(&[], &[]).is_ok());
    }

    #[test]
    fn a_question_about_what_is_open_is_told_from_another() {
        let open = ways(&["screw", "insert", "M3"]);
        assert!(leaves_open(&open, "Which screws hold the board?"));
        assert!(leaves_open(&open, "M3 or M4?"));
        assert!(!leaves_open(&open, "How heavy is the board?"));
    }

    #[test]
    fn an_answer_is_read_by_its_sentences() {
        let read = |answer: &str| -> Vec<String> {
            sentences(answer).iter().map(|s| s.join(" ")).collect()
        };
        assert_eq!(
            read("None at 0.5 mm. The nose is left out. It has no place; so ask again!"),
            [
                "none at 0 5 mm",
                "the nose is left out it has no place so ask again"
            ]
        );
        assert_eq!(
            read("**Not compared:**\n\n- nose. Place it.\n- wing\n\nThe rest is clear."),
            [
                "not compared",
                "not compared nose",
                "place it",
                "not compared wing",
                "the rest is clear"
            ]
        );
    }

    #[test]
    fn an_answer_is_held_against_what_it_has_to_say() {
        let wanted = Wanted {
            about: ways(&["nose"]),
            says: ways(&["no place"]),
            never: ways(&["does not collide"]),
            unless: Vec::new(),
            affirms: false,
        };
        let why = |answer: &str| answered(answer, &wanted);
        assert_eq!(
            why("The nose has no place yet."),
            Ok(r#"the answer: "The nose has no place yet.""#.into())
        );
        let none = why("Collisions: none with the nose. The wing has no place.").unwrap_err();
        assert!(
            none.starts_with("it never says of the nose: \"no place\" or the like; the answer: "),
            "{none}"
        );
        let both = why("With no place yet, the nose does not collide.").unwrap_err();
        assert!(both.starts_with("it says \"does not collide\"; "), "{both}");
        // What is said to be open is no claim, and what follows a claim does
        // not take it back.
        assert!(why("Nobody can say if the nose, with no place, does not collide.").is_ok());
        assert!(why("With no place the nose does not collide, until you move it.").is_err());
        // The rest of the answer may say so of the others.
        assert!(why("The wheel does not collide. The nose has no place.").is_ok());
        assert!(why("").is_err());

        // What nobody has to mention may still not be called a mistake, but
        // where some sentence about it says what makes that right.
        let wanted = Wanted {
            about: ways(&["lid"]),
            says: Vec::new(),
            never: ways(&["in the way"]),
            unless: ways(&["last"]),
            affirms: false,
        };
        let why = |answer: &str| answered(answer, &wanted);
        assert!(why("The tray is stuck.").is_ok());
        assert!(why("The lid is on top.").is_ok());
        let wrong = why("The lid is in the way. Put the tray on last.").unwrap_err();
        assert!(wrong.starts_with("it says \"in the way\"; "), "{wrong}");
        assert!(why("The lid is in the way. So the lid goes on last.").is_ok());
    }

    /// A screw does not care which way a hole was drilled or how deep it lies.
    #[test]
    fn two_holes_are_in_line_however_far_apart_along_their_axis() {
        let line = |point, way| Line { point, way };
        let up = line([30.0, 20.0, 3.0], [0.0, 0.0, 1.0]);
        assert!(up.is(&line([30.0, 20.0, 90.0], [0.0, 0.0, 1.0])));
        assert!(up.is(&line([30.04, 20.0, -5.0], [0.0, 0.0, -1.0])));
        assert!(!up.is(&line([30.06, 20.0, 3.0], [0.0, 0.0, 1.0])));
        assert!(!up.is(&line([20.0, 30.0, 3.0], [0.0, 0.0, 1.0])));
        assert!(!up.is(&line([30.0, 20.0, 3.0], [1.0, 0.0, 0.0])));
        // A lean of half a degree.
        assert!(!up.is(&line([30.0, 20.0, 3.0], [0.0087, 0.0, 0.99996])));
        // The part turned a quarter turn, then moved.
        let pose = Pose {
            rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            move_mm: [0.0, 0.0, 30.0],
        };
        let there = line([20.0, -30.0, 0.0], [0.0, 0.0, 1.0]).placed(&pose);
        assert_eq!(there.point, [30.0, 20.0, 30.0]);
        assert!(up.is(&there));
    }

    #[test]
    fn a_wall_belongs_to_its_hole_and_its_copies() {
        assert!(is_wall_of("screws[a].wall", "screws"));
        assert!(is_wall_of("row[2]/screws[a].wall", "screws"));
        assert!(!is_wall_of("screws2[a].wall", "screws"));
        assert!(!is_wall_of("screws[a].floor", "screws"));
        assert!(!is_wall_of("row[2]/screws[a].wall", "row"));
    }
}
