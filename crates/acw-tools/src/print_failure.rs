//! The changes that answer a print that went wrong (F-907; architecture,
//! "A print that went wrong").
//!
//! The user says what they see, such as a corner that lifted. The rules
//! ([`acw_rules::print_failure`]) name the changes of the design that answer
//! it, and a [`FailureSearch`] tries each on a copy of the model, one after
//! the other. What works is offered with the rule's sources, one [`Cure`] for
//! each kind of change. No language model takes part, and every number comes
//! from the rules engine or from the part (AD-04).
//!
//! - **The part as it is now** is what counts, laid as it lies now. It may
//!   have changed since the print.
//! - **The changes are those the app knows**: the fixes of
//!   [`crate::print_fixes`], and the rounded corners and the chamfer at the
//!   foot of [`crate::optimize`]. The limits are stricter where the print has
//!   shown the usual ones to be too little: a wall that has to hold is thicker
//!   than one that prints, and a warning the user accepted counts again.
//! - **A change brings nothing new.** It goes through the rebuild and every
//!   check, and moves no other part. Only a turn may bring a warning when no
//!   way to lie is without one: a part that broke along a layer is better
//!   printed with supports than the same way again. [`Cure::brings`] says so.
//! - **Another material** has to print on the same machine. It says what heat
//!   both stand, since the app does not know how hot the part gets.
//!
//! Like the search for the fixes of one finding, it runs step by step, and
//! nothing changes until the user accepts.

use std::collections::VecDeque;
use std::sync::Arc;

use acw_checks::acceptance::is_new;
use acw_checks::orientation::{BETTER_BY, Way, longest};
use acw_checks::{Check, CheckResult, Status};
use acw_core::ProjectState;
use acw_core::prints::Cause;
use acw_rules::filament::{FilamentRules, Need, Suited, Wanted};
use acw_rules::orientation::Axis;
use acw_rules::print_failure::{self as rules, At, Change, Outside, PrintFailures, Remedy};
use acw_rules::{Material, Source};
use serde_json::{Value, json};

use crate::error::{ErrorCode, ToolError};
use crate::optimize::{Alone, Left};
use crate::policy::Context;
use crate::print_fixes::{fixable, lay};
use crate::recovery::{
    Bench, Fix, FixAction, FixCall, OtherMaterial, Surroundings, about_the_part, label,
};
use crate::target::made_for;

/// How many ways to lay the part down are tried for each reason to turn it,
/// the best first. Each takes a round of checks.
const WAYS: usize = 3;

/// The checks that find what sags.
const SAGS: &[Check] = &[
    Check::Overhang,
    Check::HorizontalHole,
    Check::Bridge,
    Check::Island,
];

/// How much less support a way to lie has to need to count as one where less
/// hangs over, in mm^3: what the measures of two ways may differ by.
const LESS_SUPPORT_MM3: f64 = 1.0;

/// A change of the design that answers the failure and works.
#[derive(Debug, Clone, PartialEq)]
pub struct Cure {
    pub remedy: Remedy,
    pub fix: Fix,
    /// The warning it brings: the part needs supports, say.
    pub brings: Option<CheckResult>,
    pub sources: Vec<Source>,
}

/// A cause that no change of the design cures.
#[derive(Debug, Clone, PartialEq)]
pub struct NotTheDesign {
    pub what: Outside,
    pub at: At,
    pub sources: Vec<Source>,
}

/// The main load the search went by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Load {
    pub axis: Axis,
    /// Whether the user named it. Else it is the part's longest side, which
    /// says where a corner counts. The ways to lie then go by all three
    /// sides, most by this one (F-506): a part that broke between its layers
    /// was loaded across them, so this side alone would hide what helps.
    pub named: bool,
}

/// The search for the changes that answer one print.
pub struct FailureSearch {
    ctx: Context,
    part: String,
    cause: Cause,
    base: ProjectState,
    waiting: VecDeque<Change>,
    now: Option<Now>,
    doing: Option<Doing>,
    found: Vec<Cure>,
    left: Vec<Left>,
    stopped: Option<ToolError>,
}

/// The part before anything changes.
struct Now {
    results: Vec<CheckResult>,
    ways: Vec<Way>,
    /// The way it lies in.
    way: Way,
    load: Load,
}

/// One kind of change being tried.
struct Doing {
    change: Change,
    try_out: TryOut,
}

enum TryOut {
    /// The ways to lie, and the first that brings a warning alone.
    Turns(VecDeque<Way>, Option<Box<Cure>>),
    Alone(Box<Alone>, Stricter),
    Materials(VecDeque<OtherMaterial>),
}

/// What a failed print makes stricter.
#[derive(Debug, Clone, Copy, Default)]
struct Stricter {
    /// How thick a wall has to be, in mm.
    wall_mm: Option<f64>,
}

/// The checks as a failed print has them read: with stricter limits, and
/// without what the user accepted before.
struct Harder<'a> {
    bench: &'a mut dyn Surroundings,
    stricter: Stricter,
}

impl Bench for Harder<'_> {
    fn run(
        &mut self,
        ctx: &Context,
        state: &ProjectState,
        call: &FixCall,
    ) -> Result<ProjectState, ToolError> {
        self.bench.run(ctx, state, call)
    }

    fn rebuilt(
        &mut self,
        state: &ProjectState,
        part: &str,
    ) -> Result<Option<Arc<Value>>, ToolError> {
        self.bench.rebuilt(state, part)
    }

    fn query(
        &mut self,
        state: &ProjectState,
        part: &str,
        measure: Value,
    ) -> Result<Value, ToolError> {
        self.bench.query(state, part, measure)
    }

    fn checks(&mut self, state: &ProjectState, part: &str) -> Result<Vec<CheckResult>, ToolError> {
        let mut results = self.bench.checks(state, part)?;
        if let Some(mm) = self.stricter.wall_mm {
            let walls = self.bench.walls(state, part, mm)?;
            results.retain(|r| r.check != walls.check);
            results.push(walls);
        }
        Ok(results)
    }

    fn ways(&mut self, state: &ProjectState, part: &str) -> Result<Vec<Way>, ToolError> {
        self.bench.ways(state, part)
    }
}

impl Surroundings for Harder<'_> {
    fn accepted(&mut self, _: &ProjectState, _: &str) -> Result<Vec<Check>, ToolError> {
        Ok(Vec::new())
    }

    fn nozzle_mm(&mut self, state: &ProjectState, part: &str) -> Result<f64, ToolError> {
        self.bench.nozzle_mm(state, part)
    }

    fn others(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
        part: &str,
    ) -> Result<Vec<String>, ToolError> {
        self.bench.others(before, after, part)
    }

    fn clashes(&mut self, before: &ProjectState, after: &ProjectState, part: &str) -> bool {
        self.bench.clashes(before, after, part)
    }

    fn walls(
        &mut self,
        state: &ProjectState,
        part: &str,
        mm: f64,
    ) -> Result<CheckResult, ToolError> {
        self.bench.walls(state, part, mm)
    }

    fn materials(&self) -> Vec<Material> {
        self.bench.materials()
    }
}

fn data(part: &str) -> Result<PrintFailures, ToolError> {
    rules::builtin()
        .map_err(|err| ToolError::new(ErrorCode::CheckFailed, err.to_string()).in_part(part))
}

/// The causes of a failure by `cause` that lie outside the design (F-907), the
/// likeliest first.
pub fn not_the_design(cause: Cause) -> Vec<NotTheDesign> {
    let Ok(rules) = rules::builtin() else {
        return Vec::new();
    };
    let outside = rules.of(cause).outside.iter();
    outside
        .map(|one| NotTheDesign {
            what: one.what,
            at: one.at,
            sources: rules.cited(&one.cite),
        })
        .collect()
}

impl FailureSearch {
    /// The search for `part` of `base`, whose print went wrong by `cause`.
    pub(crate) fn new(base: ProjectState, part: &str, cause: Cause) -> Self {
        let (waiting, stopped) = match data(part) {
            Ok(rules) => (rules.of(cause).changes.iter().cloned().collect(), None),
            Err(err) => (VecDeque::new(), Some(err)),
        };
        Self {
            ctx: Context::user(),
            part: part.to_string(),
            cause,
            base,
            waiting,
            now: None,
            doing: None,
            found: Vec::new(),
            left: Vec::new(),
            stopped,
        }
    }

    pub fn part(&self) -> &str {
        &self.part
    }

    pub fn cause(&self) -> Cause {
        self.cause
    }

    /// The changes found so far. One that is there keeps its place.
    pub fn cures(&self) -> &[Cure] {
        &self.found
    }

    /// What was left alone, and why.
    pub fn left(&self) -> &[Left] {
        &self.left
    }

    /// The main load the search goes by, where the failure is about one.
    pub fn load(&self) -> Option<Load> {
        let about = matches!(self.cause, Cause::BrokeAlongLayer | Cause::BrokeElsewhere);
        self.now.as_ref().filter(|_| about).map(|now| now.load)
    }

    /// Whether the rules know a change of the design for this failure at all.
    pub fn may_be_the_design(&self) -> bool {
        rules::builtin().is_ok_and(|rules| !rules.of(self.cause).changes.is_empty())
    }

    /// Why the search ended before it had tried everything: the part cannot
    /// be checked, or the worker crashed or took too long.
    pub fn stopped(&self) -> Option<&ToolError> {
        self.stopped.as_ref()
    }

    pub fn is_searching(&self) -> bool {
        self.stopped.is_none() && (self.doing.is_some() || !self.waiting.is_empty())
    }

    /// One rebuild, one round of checks or one question to the worker.
    pub(crate) fn step(&mut self, bench: &mut dyn Surroundings) {
        if !self.is_searching() {
            return;
        }
        let done = match (&self.now, self.doing.take()) {
            (None, _) => self.look(bench),
            (Some(_), Some(doing)) => match self.go_on(bench, doing) {
                // This kind of change does not work here. The next one may.
                Err(err) if about_the_part(&err) => Ok(()),
                done => done,
            },
            (Some(_), None) => match self.start_next(bench) {
                Err(err) if about_the_part(&err) => Ok(()),
                done => done,
            },
        };
        if let Err(err) = done {
            self.doing = None;
            self.waiting.clear();
            self.stopped = Some(err);
        }
    }

    /// How the part is now.
    fn look(&mut self, bench: &mut dyn Surroundings) -> Result<(), ToolError> {
        let (state, part) = (&self.base, self.part.as_str());
        let results = bench.checks(state, part)?;
        let ways = bench.ways(state, part)?;
        let way = ways.iter().find(|way| way.chosen).cloned();
        let way = way.ok_or_else(|| {
            ToolError::invalid(
                "part",
                format!("{part} cannot lie as it was laid; lay it down again first"),
            )
            .in_part(part)
        })?;
        let named = crate::orientation::of(state, part).and_then(|o| o.load);
        let load = match named {
            Some(axis) => Load { axis, named: true },
            None => {
                let rebuilt = bench.rebuilt(state, part)?.unwrap_or_default();
                let axis = longest(&rebuilt).map_err(|err| {
                    ToolError::new(ErrorCode::CheckFailed, err.to_string()).in_part(part)
                })?;
                Load { axis, named: false }
            }
        };
        self.now = Some(Now {
            results,
            ways,
            way,
            load,
        });
        Ok(())
    }

    fn start_next(&mut self, bench: &mut dyn Surroundings) -> Result<(), ToolError> {
        let (Some(now), Some(change)) = (&self.now, self.waiting.pop_front()) else {
            return Ok(());
        };
        let (state, part) = (&self.base, self.part.as_str());
        let results = || now.results.clone();
        let usual = Stricter::default();
        let try_out = match change.what {
            Remedy::WiderFoot | Remedy::NoOverhang | Remedy::AlongLayers => {
                TryOut::Turns(self.turns(now, change.what)?, None)
            }
            Remedy::FootChamfer => {
                TryOut::Alone(Box::new(Alone::foot(state, &now.way, results())), usual)
            }
            Remedy::Shape => {
                let alone = Alone::findings(state, &now.way, results(), SAGS);
                TryOut::Alone(Box::new(alone), usual)
            }
            Remedy::RoundCorners => {
                let alone = Alone::corners(state, &now.way, results(), now.load.axis);
                TryOut::Alone(Box::new(alone), usual)
            }
            Remedy::ThickerWalls => {
                let nozzle_mm = bench.nozzle_mm(state, part)?;
                let wall_mm = Some(data(part)?.strong_wall.nozzles * nozzle_mm);
                let stricter = Stricter { wall_mm };
                let results = Harder { bench, stricter }.checks(state, part)?;
                let alone = Alone::findings(state, &now.way, results, &[Check::MinWall]);
                TryOut::Alone(Box::new(alone), stricter)
            }
            Remedy::LessWarp | Remedy::Stronger => {
                TryOut::Materials(self.materials(bench, change.what)?)
            }
        };
        self.doing = Some(Doing { change, try_out });
        Ok(())
    }

    fn go_on(&mut self, bench: &mut dyn Surroundings, doing: Doing) -> Result<(), ToolError> {
        let Doing { change, try_out } = doing;
        let try_out = match try_out {
            TryOut::Turns(ways, fallback) => self.turn(bench, &change, ways, fallback)?,
            TryOut::Alone(mut alone, stricter) => {
                let mut harder = Harder { bench, stricter };
                alone.step(&mut harder, &self.ctx, &self.part)?;
                if alone.is_done() {
                    self.keep_alone(&change, *alone)?;
                    None
                } else {
                    Some(TryOut::Alone(alone, stricter))
                }
            }
            TryOut::Materials(others) => self.material(bench, &change, others)?,
        };
        self.doing = try_out.map(|try_out| Doing { change, try_out });
        Ok(())
    }

    fn cure(
        &self,
        change: &Change,
        action: FixAction,
        calls: Vec<FixCall>,
        brings: Option<CheckResult>,
    ) -> Result<Cure, ToolError> {
        Ok(Cure {
            remedy: change.what,
            fix: Fix {
                label: label(&action, None),
                action,
                change: None,
                result: None,
                calls,
            },
            brings,
            sources: data(&self.part)?.cited(&change.cite),
        })
    }

    // ---- The part's shape --------------------------------------------------

    /// What a search for changes of one kind found, as one cure.
    fn keep_alone(&mut self, change: &Change, alone: Alone) -> Result<(), ToolError> {
        let (changes, left) = alone.found();
        for one in left {
            if !self.left.contains(&one) {
                self.left.push(one);
            }
        }
        let calls = changes.iter().flat_map(|one| one.calls.clone()).collect();
        let mut actions: Vec<FixAction> = changes.into_iter().map(|one| one.action).collect();
        let action = match actions.len() {
            0 => return Ok(()),
            1 => actions.remove(0),
            _ => FixAction::Together { actions },
        };
        let cure = self.cure(change, action, calls, None)?;
        self.found.push(cure);
        Ok(())
    }

    // ---- Turning the part --------------------------------------------------

    /// The ways to lie that answer `why`, the best first.
    fn turns(&self, now: &Now, why: Remedy) -> Result<VecDeque<Way>, ToolError> {
        let rules = data(&self.part)?;
        let was = &now.way;
        let mut ways: Vec<Way> = now
            .ways
            .iter()
            .filter(|way| !way.chosen && way.fits && way.contact_mm2 > 0.0)
            .filter(|way| match why {
                Remedy::WiderFoot => {
                    way.contact_mm2 >= was.contact_mm2 * rules.wider_foot.least_gain
                }
                Remedy::NoOverhang => way.support_mm3 < was.support_mm3 - LESS_SUPPORT_MM3,
                _ => way.strength_score >= was.strength_score + BETTER_BY,
            })
            .cloned()
            .collect();
        // They come with the best score first, which decides between equals.
        let good = |way: &Way| match why {
            Remedy::WiderFoot => way.contact_mm2,
            Remedy::AlongLayers => (way.strength_score / BETTER_BY).round(),
            _ => way.score,
        };
        ways.sort_by(|a, b| good(b).total_cmp(&good(a)));
        Ok(ways.into_iter().take(WAYS).collect())
    }

    /// Tries the next way to lie. One that brings only a warning waits for a
    /// better one.
    fn turn(
        &mut self,
        bench: &mut dyn Surroundings,
        change: &Change,
        mut ways: VecDeque<Way>,
        fallback: Option<Box<Cure>>,
    ) -> Result<Option<TryOut>, ToolError> {
        let Some(way) = ways.pop_front() else {
            self.found.extend(fallback.map(|cure| *cure));
            return Ok(None);
        };
        let brings = lay(&self.part, &way)
            .map(|call| self.laid(bench, change.what, &call).map(|new| (call, new)))
            .transpose();
        let (call, new) = match brings {
            Ok(Some(tried)) => tried,
            Ok(None) => return Ok(Some(TryOut::Turns(ways, fallback))),
            Err(err) if about_the_part(&err) => {
                return Ok(Some(TryOut::Turns(ways, fallback)));
            }
            Err(err) => return Err(err),
        };
        let action = FixAction::Turn {
            face: way.face,
            up: way.up,
        };
        let cure = match new {
            Laid::Clean => self.cure(change, action, vec![call], None)?,
            Laid::Warns(warning) if fallback.is_none() => {
                let cure = self.cure(change, action, vec![call], Some(*warning))?;
                return Ok(Some(TryOut::Turns(ways, Some(Box::new(cure)))));
            }
            Laid::Warns(_) | Laid::No => return Ok(Some(TryOut::Turns(ways, fallback))),
        };
        self.found.push(cure);
        Ok(None)
    }

    /// What the checks find new of the part once `call` laid it down.
    fn laid(
        &self,
        bench: &mut dyn Surroundings,
        why: Remedy,
        call: &FixCall,
    ) -> Result<Laid, ToolError> {
        let state = bench.run(&self.ctx, &self.base, call)?;
        let after = bench.checks(&state, &self.part)?;
        let sags = |r: &CheckResult| SAGS.contains(&r.check) && fixable(r);
        if why == Remedy::NoOverhang && after.iter().any(sags) {
            return Ok(Laid::No);
        }
        let before = self.now.iter().flat_map(|now| &now.results);
        let new: Vec<&CheckResult> = after
            .iter()
            .filter(|now| fixable(now))
            .filter(|now| is_new(before.clone().find(|was| was.check == now.check), now))
            .collect();
        Ok(match new.as_slice() {
            [] => Laid::Clean,
            all if all.iter().any(|r| r.status == Status::Fail) => Laid::No,
            // Supports are the price of stronger layers alone, and
            // what they do not answer is no price of a turn.
            [first, ..]
                if why == Remedy::AlongLayers && new.iter().all(|r| SAGS.contains(&r.check)) =>
            {
                Laid::Warns(Box::new((*first).clone()))
            }
            _ => Laid::No,
        })
    }

    // ---- Another material --------------------------------------------------

    /// The materials of the library that answer `why`, the best first. They
    /// print on the machine the part is made for.
    fn materials(
        &self,
        bench: &mut dyn Surroundings,
        why: Remedy,
    ) -> Result<VecDeque<OtherMaterial>, ToolError> {
        let part = self.part.as_str();
        let Some((_, Ok(target))) = made_for(&self.base, part) else {
            return Ok(VecDeque::new());
        };
        let unread = |err: acw_rules::Error| {
            ToolError::new(ErrorCode::CheckFailed, err.to_string()).in_part(part)
        };
        let filament = FilamentRules::builtin().map_err(unread)?;
        let failures = data(part)?;
        let library = bench.materials();
        let machine = crate::filament::machine_of(&target);
        let wanted = Wanted::new([Need::Load], None)
            .map_err(|(_, why)| ToolError::new(ErrorCode::CheckFailed, why).in_part(part))?;
        let was = &target.material;
        let ranking = filament.rank(&library, &wanted, &machine);
        let holds = |material: &Material| filament.least_z_mpa(material);
        let mut suited: Vec<&Suited<'_>> = match why {
            Remedy::LessWarp => {
                let milder = failures.warping.milder(was.fit_key());
                let place = |one: &Suited<'_>| milder.iter().position(|id| *id == one.material.id);
                let suited = ranking.suited.iter();
                let mut fit: Vec<_> = suited.filter_map(|s| Some((place(s)?, s))).collect();
                fit.sort_by_key(|(place, _)| *place);
                fit.into_iter().map(|(_, one)| one).collect()
            }
            _ => {
                // A part that bends is meant to: a stiff one would not do.
                if filament.is_flexible(was) {
                    return Ok(VecDeque::new());
                }
                let least = holds(was) * failures.stronger.least_gain;
                let mut fit: Vec<_> = ranking
                    .suited
                    .iter()
                    .filter(|s| !s.flexes && holds(s.material) >= least)
                    .collect();
                // The strongest first, and of two alike the one that asks for
                // less.
                fit.sort_by(|a, b| {
                    let strength = holds(b.material).total_cmp(&holds(a.material));
                    strength.then(a.care.len().cmp(&b.care.len()))
                });
                fit
            }
        };
        suited.retain(|one| one.material.id != was.id);
        let heat = |material: &Material| material.heat_limit.as_ref().map(|h| h.hdt_c);
        Ok(suited
            .into_iter()
            .map(|one| OtherMaterial {
                id: one.material.id.clone(),
                was: was.name.clone(),
                name: one.material.name.clone(),
                was_heat_c: heat(was),
                heat_c: heat(one.material),
                was_z_mpa: holds(was),
                z_mpa: holds(one.material),
                care: one.care.clone(),
            })
            .collect())
    }

    /// Tries the next material: its holes take other sizes, and the part has
    /// to pass every check in it as it did.
    fn material(
        &mut self,
        bench: &mut dyn Surroundings,
        change: &Change,
        mut others: VecDeque<OtherMaterial>,
    ) -> Result<Option<TryOut>, ToolError> {
        let Some(other) = others.pop_front() else {
            return Ok(None);
        };
        let call = FixCall {
            tool: "set_target".into(),
            input: json!({ "part": self.part, "material": other.id }),
        };
        let left = match self.made_of(bench, &call) {
            Ok(left) => left,
            Err(err) if about_the_part(&err) => return Ok(Some(TryOut::Materials(others))),
            Err(err) => return Err(err),
        };
        let action = FixAction::Material(Box::new(other));
        match left {
            Made::Sound => {
                let cure = self.cure(change, action, vec![call], None)?;
                self.found.push(cure);
                Ok(None)
            }
            // Any other would move them too.
            Made::Moves(parts) => {
                self.left.push(Left::Moves {
                    change: action,
                    parts,
                });
                Ok(None)
            }
            Made::Worse => Ok(Some(TryOut::Materials(others))),
        }
    }

    fn made_of(&self, bench: &mut dyn Surroundings, call: &FixCall) -> Result<Made, ToolError> {
        let part = self.part.as_str();
        let state = bench.run(&self.ctx, &self.base, call)?;
        let after = bench.checks(&state, part)?;
        let before = self.now.iter().flat_map(|now| &now.results);
        // Its limits are others, so a warning that was there stays the same
        // one: only a check that says more than before counts.
        let worse = after.iter().any(|now| {
            let was = before.clone().find(|was| was.check == now.check);
            fixable(now) && was.is_none_or(|was| now.status > was.status)
        });
        if worse {
            return Ok(Made::Worse);
        }
        let moved = bench.others(&self.base, &state, part)?;
        Ok(if moved.is_empty() {
            Made::Sound
        } else {
            Made::Moves(moved)
        })
    }
}

/// What a way to lie brings.
enum Laid {
    Clean,
    /// Only what supports answer.
    Warns(Box<CheckResult>),
    No,
}

/// What another material brings.
enum Made {
    Sound,
    /// It changes or moves other parts.
    Moves(Vec<String>),
    Worse,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use acw_core::ChangeSet;

    use super::*;

    /// A part that can be laid down in `ways`, whose checks say what `finds`
    /// has for the face it lies on, and whose change to another material
    /// moves the parts of `moves`.
    struct Shop {
        ways: Vec<Way>,
        finds: BTreeMap<&'static str, Vec<CheckResult>>,
        laid: Option<String>,
        moves: Vec<String>,
        /// The answer to the next call, if not the usual one.
        fails: Option<ToolError>,
    }

    impl Shop {
        fn new(ways: Vec<Way>) -> Self {
            Self {
                ways,
                finds: BTreeMap::new(),
                laid: None,
                moves: Vec::new(),
                fails: None,
            }
        }

        fn finds(mut self, face: &'static str, check: &str, status: &str) -> Self {
            let found = json!({ "check": check, "status": status });
            let found = serde_json::from_value(found).unwrap();
            self.finds.entry(face).or_default().push(found);
            self
        }
    }

    impl Bench for Shop {
        fn run(
            &mut self,
            _: &Context,
            state: &ProjectState,
            call: &FixCall,
        ) -> Result<ProjectState, ToolError> {
            self.laid = call.input["face"].as_str().map(str::to_string);
            self.fails.take().map_or_else(|| Ok(state.clone()), Err)
        }
        fn rebuilt(&mut self, _: &ProjectState, _: &str) -> Result<Option<Arc<Value>>, ToolError> {
            let bbox = json!({ "min": [0, 0, 0], "max": [10, 60, 10] });
            Ok(Some(Arc::new(
                json!({ "bodies": { "arm": { "bbox_mm": bbox } } }),
            )))
        }
        fn query(&mut self, _: &ProjectState, _: &str, _: Value) -> Result<Value, ToolError> {
            Err(ToolError::new(ErrorCode::CheckFailed, "nothing to measure"))
        }
        fn checks(&mut self, _: &ProjectState, _: &str) -> Result<Vec<CheckResult>, ToolError> {
            let face = self.laid.take();
            let found = face.and_then(|face| self.finds.get(face.as_str()));
            Ok(found.cloned().unwrap_or_default())
        }
        fn ways(&mut self, _: &ProjectState, _: &str) -> Result<Vec<Way>, ToolError> {
            Ok(self.ways.clone())
        }
    }

    impl Surroundings for Shop {
        fn accepted(&mut self, _: &ProjectState, _: &str) -> Result<Vec<Check>, ToolError> {
            Ok(Vec::new())
        }
        fn nozzle_mm(&mut self, _: &ProjectState, _: &str) -> Result<f64, ToolError> {
            Ok(0.4)
        }
        fn others(
            &mut self,
            _: &ProjectState,
            _: &ProjectState,
            _: &str,
        ) -> Result<Vec<String>, ToolError> {
            Ok(self.moves.clone())
        }
        fn clashes(&mut self, _: &ProjectState, _: &ProjectState, _: &str) -> bool {
            false
        }
        fn walls(&mut self, _: &ProjectState, _: &str, _: f64) -> Result<CheckResult, ToolError> {
            Ok(serde_json::from_value(json!({ "check": "min_wall", "status": "pass" })).unwrap())
        }
        fn materials(&self) -> Vec<Material> {
            acw_rules::builtin().unwrap()
        }
    }

    /// A way to lie on `face`, with `contact_mm2` on the plate and `strength`
    /// points for how its layers run.
    fn way(face: &str, contact_mm2: f64, strength: f64, chosen: bool) -> Way {
        serde_json::from_value(json!({
            "face": face, "score": 80.0, "support_score": 100.0, "strength_score": strength,
            "surface_score": 100.0, "bed_score": 100.0, "overhang_deg": 0.0, "support_mm3": 0.0,
            "contact_mm2": contact_mm2, "size_mm": [10.0, 10.0, 10.0], "fits": true,
            "chosen": chosen
        }))
        .unwrap()
    }

    /// A project of the part `arm`, made for `material` on a P1S.
    fn made_of(material: &str) -> ProjectState {
        let catalog = acw_print::Catalog::builtin().unwrap();
        let mut state = ProjectState::default();
        let part = ChangeSet::default().set_part("arm", json!({}));
        state.apply(&part).unwrap();
        let input = json!({ "printer": "bambu-lab-p1s", "material": material });
        let input = serde_json::from_value(input).unwrap();
        let made = crate::target::set_target(&input, &state, &catalog).unwrap();
        state
            .apply(&serde_json::from_value(made.change.unwrap()).unwrap())
            .unwrap();
        state
    }

    fn run(shop: &mut Shop, state: ProjectState, cause: Cause) -> FailureSearch {
        let mut search = FailureSearch::new(state, "arm", cause);
        while search.is_searching() {
            search.step(shop);
        }
        search
    }

    fn of(search: &FailureSearch, remedy: Remedy) -> Option<&Cure> {
        search.cures().iter().find(|cure| cure.remedy == remedy)
    }

    #[test]
    fn a_wider_foot_is_a_quarter_wider_at_least_and_the_widest_comes_first() {
        let ways = vec![
            way("now", 100.0, 100.0, true),
            way("bit_more", 120.0, 100.0, false),
            way("more", 130.0, 100.0, false),
            way("most", 200.0, 100.0, false),
        ];
        let mut shop = Shop::new(ways.clone());
        let search = run(&mut shop, made_of("pla"), Cause::CameOff);
        let cure = of(&search, Remedy::WiderFoot).unwrap();
        assert_eq!(cure.fix.calls[0].input["face"], "most");
        assert!(cure.brings.is_none() && !cure.sources.is_empty());

        // One the checks refuse makes room for the next.
        let mut shop = Shop::new(ways).finds("most", "build_volume", "fail");
        let search = run(&mut shop, made_of("pla"), Cause::CameOff);
        let cure = of(&search, Remedy::WiderFoot).unwrap();
        assert_eq!(cure.fix.calls[0].input["face"], "more");

        // A little more is no reason to turn a part over.
        let mut shop = Shop::new(vec![
            way("now", 100.0, 100.0, true),
            way("bit_more", 120.0, 100.0, false),
        ]);
        let search = run(&mut shop, made_of("pla"), Cause::CameOff);
        assert!(search.cures().is_empty());
        assert!(search.stopped().is_none() && search.may_be_the_design());
    }

    #[test]
    fn a_turn_that_needs_supports_is_offered_only_where_no_other_one_works() {
        let ways = vec![
            way("now", 100.0, 0.0, true),
            way("strong", 100.0, 100.0, false),
            way("less_strong", 100.0, 60.0, false),
        ];
        let hangs = |shop: Shop| shop.finds("strong", "overhang", "warn");
        let mut shop = hangs(Shop::new(ways.clone()));
        let search = run(&mut shop, made_of("pla"), Cause::BrokeAlongLayer);
        let cure = of(&search, Remedy::AlongLayers).unwrap();
        assert_eq!(cure.fix.calls[0].input["face"], "less_strong");
        assert!(cure.brings.is_none());

        let mut shop = hangs(Shop::new(ways)).finds("less_strong", "min_wall", "warn");
        let search = run(&mut shop, made_of("pla"), Cause::BrokeAlongLayer);
        let cure = of(&search, Remedy::AlongLayers).unwrap();
        assert_eq!(cure.fix.calls[0].input["face"], "strong");
        assert_eq!(cure.brings.as_ref().unwrap().check, Check::Overhang);
        // The longest side stood in for the load.
        let load = search.load().unwrap();
        assert!(load.axis == Axis::Y && !load.named);
    }

    /// Supports are the price of stronger layers alone. A part that
    /// came off the plate is not helped by a turn that asks for them.
    #[test]
    fn a_wider_foot_brings_no_supports() {
        let ways = vec![
            way("now", 100.0, 100.0, true),
            way("wide", 200.0, 100.0, false),
        ];
        for cause in [Cause::CameOff, Cause::CornerLifted] {
            let mut shop = Shop::new(ways.clone()).finds("wide", "overhang", "warn");
            let search = run(&mut shop, made_of("pla"), cause);
            assert!(of(&search, Remedy::WiderFoot).is_none());
        }
    }

    #[test]
    fn another_material_names_what_it_changes_and_never_moves_other_parts() {
        let ways = vec![way("now", 100.0, 100.0, true)];
        let mut shop = Shop::new(ways.clone());
        let search = run(&mut shop, made_of("abs"), Cause::CornerLifted);
        let cure = of(&search, Remedy::LessWarp).unwrap();
        let FixAction::Material(other) = &cure.fix.action else {
            panic!("{:?}", cure.fix.action);
        };
        assert_eq!((other.was.as_str(), other.name.as_str()), ("ABS", "PETG"));
        assert!(other.heat_c < other.was_heat_c);
        assert_eq!(
            cure.fix.calls[0].input,
            json!({ "part": "arm", "material": "petg" })
        );

        let mut shop = Shop::new(ways);
        shop.moves = vec!["lid".into()];
        let search = run(&mut shop, made_of("abs"), Cause::CornerLifted);
        assert!(of(&search, Remedy::LessWarp).is_none());
        let moved = |left: &Left| matches!(left, Left::Moves { parts, .. } if parts == &["lid"]);
        assert!(search.left().iter().any(moved), "{:?}", search.left());
    }

    #[test]
    fn a_worker_that_died_ends_the_search_and_a_change_that_fails_does_not() {
        let ways = || {
            vec![
                way("now", 100.0, 100.0, true),
                way("most", 200.0, 100.0, false),
                way("more", 150.0, 100.0, false),
            ]
        };
        let mut shop = Shop::new(ways());
        shop.fails = Some(ToolError::new(ErrorCode::WorkerCrashed, "it died"));
        let search = run(&mut shop, made_of("pla"), Cause::CameOff);
        assert_eq!(search.stopped().unwrap().code, ErrorCode::WorkerCrashed);
        assert!(search.cures().is_empty() && !search.is_searching());

        let mut shop = Shop::new(ways());
        shop.fails = Some(ToolError::invalid("face", "it is not flat"));
        let search = run(&mut shop, made_of("pla"), Cause::CameOff);
        let cure = of(&search, Remedy::WiderFoot).unwrap();
        assert_eq!(cure.fix.calls[0].input["face"], "more");
    }

    #[test]
    fn strings_are_never_the_design() {
        let mut shop = Shop::new(vec![way("now", 100.0, 100.0, true)]);
        let search = run(&mut shop, made_of("pla"), Cause::Strings);
        assert!(!search.may_be_the_design() && search.cures().is_empty());
        let outside = not_the_design(Cause::Strings);
        assert!(outside.iter().any(|one| one.what == Outside::WetFilament));
        assert!(outside.iter().all(|one| !one.sources.is_empty()));
    }
}
