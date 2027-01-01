//! Which filament suits a part (ACW-155): the materials of the library,
//! ranked by what the part has to stand, each with its reasons.
//!
//! The user or the assistant says what the part has to stand ([`Wanted`]).
//! The order comes from these rules and from published values, never from
//! the language model (AD-04):
//!
//! 1. Each need grades each material good, fair or poor, by the limits in
//!    `data/filament.toml`. Heat limit, strength and density are the
//!    material's own, so the user's edits count (F-502); stiffness, impact
//!    strength, wear and sun are the file's, for the material whose fit
//!    tables it builds with ([`Material::fit_key`]). A value nobody
//!    publishes is [`Grade::Unknown`], and is named instead of guessed.
//! 2. What the printer cannot print is left out: a filament that needs a
//!    hardened nozzle, a wider one or a closed chamber the target lacks
//!    ([`Machine`]).
//! 3. A material that is poor at nothing comes before one that is, and one
//!    whose values are known before one with an unknown value: only a
//!    material known to stand every need is recommended. Then the better
//!    grades decide, then what prints with less care, then the values
//!    themselves, and at last the library's order. Between materials that
//!    are poor at something the values come before the care, so where none
//!    stands it all, the first one comes closest. The same question gives
//!    the same order every time (NF-09).
//!
//! A part nobody said should flex is taken for a rigid one: a filament that
//! flexes like rubber then counts as poor at one thing more.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::material::Material;
use crate::source::{Source, check_citations};

/// The version of the file layout this crate reads.
pub const SCHEMA_VERSION: u32 = 1;

/// The file, as it ships.
const TEXT: &str = include_str!("../data/filament.toml");
const LABEL: &str = "filament.toml";

/// The hottest a part can be said to get, in °C. No printed plastic of the
/// library stands more; the bound catches a typing error.
pub const MAX_TEMPERATURE_C: f64 = 400.0;

/// How far a soft ring may be stretched to sit on something, as a share of
/// its own width, as for an O-ring: "between 1%-5% with 2% as the ideal", and
/// more than 5 % "will cause accelerated aging and cross section reduction"
/// (Apple Rubber, "Seal Design Guide",
/// <https://applerubber.com/seal-design-guide/oring-basics/dimensional-considerations>,
/// read 2027-01-01). Nobody was found who publishes it for a printed tyre.
pub const STRETCHED: f64 = 0.05;

/// What a part has to stand. The order is the one reasons are given in and
/// values are compared in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    /// Heat, such as beside a motor.
    Heat,
    /// Knocks and crashes.
    Knocks,
    /// Weight and pull.
    Load,
    /// It must not bend.
    Stiff,
    /// It has to bend, such as a tyre.
    Flexible,
    /// Rubbing and sliding.
    Rubbing,
    /// Sunlight, outdoors.
    Sun,
    /// It has to be light itself.
    Lightweight,
}

impl Need {
    pub const ALL: [Self; 8] = [
        Self::Heat,
        Self::Knocks,
        Self::Load,
        Self::Stiff,
        Self::Flexible,
        Self::Rubbing,
        Self::Sun,
        Self::Lightweight,
    ];
}

/// How well a material stands one need.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grade {
    Good,
    Fair,
    Poor,
    /// No maker publishes the value.
    Unknown,
}

impl Grade {
    /// `value` graded where more is better.
    fn at_least(value: f64, good: f64, fair: f64) -> Self {
        if value >= good {
            Self::Good
        } else if value >= fair {
            Self::Fair
        } else {
            Self::Poor
        }
    }

    /// `value` graded where less is better.
    fn at_most(value: f64, good: f64, fair: f64) -> Self {
        Self::at_least(-value, -good, -fair)
    }

    /// One grade lower.
    fn lower(self) -> Self {
        match self {
            Self::Good => Self::Fair,
            Self::Fair | Self::Poor => Self::Poor,
            Self::Unknown => Self::Unknown,
        }
    }

    fn points(self) -> u32 {
        match self {
            Self::Good => 2,
            Self::Fair => 1,
            Self::Poor | Self::Unknown => 0,
        }
    }
}

/// What the part has to stand, checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    needs: BTreeSet<Need>,
    temperature_c: Option<f64>,
}

impl Wanted {
    /// `temperature_c` is how hot the part gets, when that is known; it
    /// makes heat one of the needs. An error names the field it is about,
    /// `needs` or `temperature_c`.
    pub fn new(
        needs: impl IntoIterator<Item = Need>,
        temperature_c: Option<f64>,
    ) -> Result<Self, (&'static str, String)> {
        let mut needs: BTreeSet<Need> = needs.into_iter().collect();
        if let Some(t) = temperature_c {
            if !(t.is_finite() && t > 0.0 && t <= MAX_TEMPERATURE_C) {
                return Err((
                    "temperature_c",
                    format!("{t} °C must be above 0 and at most {MAX_TEMPERATURE_C}"),
                ));
            }
            needs.insert(Need::Heat);
        }
        if needs.is_empty() {
            return Err(("needs", "say what the part has to stand".into()));
        }
        if needs.contains(&Need::Stiff) && needs.contains(&Need::Flexible) {
            return Err((
                "needs",
                "a part is either stiff or flexible: name one of the two".into(),
            ));
        }
        Ok(Self {
            needs,
            temperature_c,
        })
    }
}

/// What decides which filaments the target prints.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Machine {
    pub nozzle_mm: Option<f64>,
    /// Whether the nozzle is hardened steel or harder; `None` when its
    /// material is not known.
    pub hard_nozzle: Option<bool>,
    /// Whether the printer has a closed chamber; `None` when that is not
    /// known.
    pub closed_chamber: Option<bool>,
}

/// Something to see to before a filament prints well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Care {
    /// It prints in a closed chamber.
    ClosedChamber,
    /// It has to be dried first.
    Dry,
    /// It wears a soft nozzle down.
    HardNozzle,
}

/// Why the target cannot print a filament.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Obstacle {
    /// The nozzle is too soft.
    HardNozzle,
    /// The nozzle is too narrow.
    WiderNozzle,
    /// The printer is open.
    ClosedChamber,
}

/// Why a material stands a need as it does.
#[derive(Debug, Clone, PartialEq)]
pub struct Reason {
    pub need: Need,
    pub grade: Grade,
    /// The value the grade rests on: °C for heat, kJ/m² for knocks, MPa for
    /// load, stiff and flexible, g/cm³ for light. `None` where it is not
    /// known, and for rubbing and sun, which no maker measures.
    pub value: Option<f64>,
    /// The same value once the plastic has taken up water, where that costs
    /// it a grade.
    pub wet: Option<f64>,
}

/// A material that the target prints, and how it suits the part.
#[derive(Debug, Clone, PartialEq)]
pub struct Suited<'m> {
    pub material: &'m Material,
    /// One for each need, in the order of [`Need::ALL`].
    pub reasons: Vec<Reason>,
    /// It flexes like rubber, and nobody asked for that.
    pub flexes: bool,
    pub care: Vec<Care>,
}

impl Suited<'_> {
    /// How many needs it does not stand.
    fn poor(&self) -> usize {
        let poor = self.reasons.iter().filter(|r| r.grade == Grade::Poor);
        poor.count() + usize::from(self.flexes)
    }

    /// For how many needs nobody says how it stands them.
    fn unknown(&self) -> usize {
        let unknown = self.reasons.iter().filter(|r| r.grade == Grade::Unknown);
        unknown.count()
    }

    fn points(&self) -> u32 {
        self.reasons.iter().map(|r| r.grade.points()).sum()
    }

    /// Whether to recommend it, as the best one: it is known to stand every
    /// need.
    pub fn suits(&self) -> bool {
        self.poor() == 0 && self.unknown() == 0
    }

    /// The better one first; materials that are equal in all of it keep the
    /// library's order.
    fn order(&self, other: &Self) -> Ordering {
        let care = self.care.len().cmp(&other.care.len());
        let merits = self.reasons.iter().zip(&other.reasons);
        let values = merits.fold(Ordering::Equal, |so_far, (a, b)| {
            so_far.then_with(|| merit(b).total_cmp(&merit(a)))
        });
        let key = |s: &Self| (s.poor(), s.unknown(), Reverse(s.points()));
        key(self).cmp(&key(other)).then(if self.poor() == 0 {
            care.then(values)
        } else {
            values.then(care)
        })
    }
}

/// The value of a reason, larger where it is better. One that is not known
/// is behind every other.
fn merit(reason: &Reason) -> f64 {
    let sign = match reason.need {
        Need::Flexible | Need::Lightweight => -1.0,
        _ => 1.0,
    };
    reason.value.map_or(f64::NEG_INFINITY, |v| sign * v)
}

/// A material the target cannot print.
#[derive(Debug, Clone, PartialEq)]
pub struct LeftOut<'m> {
    pub material: &'m Material,
    pub why: Vec<Obstacle>,
    /// The narrowest nozzle it prints from, where this one is narrower.
    pub least_nozzle_mm: Option<f64>,
}

/// The materials of the library, the best one first.
#[derive(Debug, Clone, PartialEq)]
pub struct Ranking<'m> {
    pub suited: Vec<Suited<'m>>,
    /// In the library's order.
    pub left_out: Vec<LeftOut<'m>>,
}

/// The data in `data/filament.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilamentRules {
    pub schema_version: u32,
    pub limits: Limits,
    /// By the material id whose fit tables a material builds with.
    pub filament: BTreeMap<String, Filament>,
    pub sources: BTreeMap<String, Source>,
}

/// Where a value starts to be good, and where fair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub heat: HeatLimits,
    pub knocks: ImpactLimits,
    pub load: StressLimits,
    pub stiff: StressLimits,
    /// At most these.
    pub flexible: StressLimits,
    /// At most these.
    pub light: DensityLimits,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatLimits {
    pub good_c: f64,
    pub fair_c: f64,
    /// How far above a temperature the user names good starts.
    pub margin_c: f64,
    pub cite: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImpactLimits {
    pub good_kj_per_m2: f64,
    pub fair_kj_per_m2: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StressLimits {
    pub good_mpa: f64,
    pub fair_mpa: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DensityLimits {
    pub good_g_per_cm3: f64,
    pub fair_g_per_cm3: f64,
}

/// What a built-in material stands besides the values it carries itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filament {
    pub stiffness: Stiffness,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impact: Option<Impact>,
    /// The strength of bars that took up water, where the maker tests them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wet_strength: Option<WetStrength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rubbing: Option<Stated>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun: Option<Stated>,
    pub printing: Printing,
}

/// The modulus of printed test bars along the layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stiffness {
    pub mpa: f64,
    /// Of bars that took up water, where the maker tests them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wet_mpa: Option<f64>,
    pub cite: Vec<String>,
}

/// The Charpy impact strength of bars without a notch, along the layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Impact {
    pub kj_per_m2: f64,
    pub cite: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WetStrength {
    /// Across the layers.
    pub tensile_z_mpa: f64,
    pub cite: Vec<String>,
}

/// What a source says in words, as a grade.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stated {
    pub grade: Grade,
    pub cite: Vec<String>,
}

/// What a filament asks of the printer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Printing {
    pub closed_chamber: bool,
    /// Whether it has to be dried before a print.
    pub dry: bool,
    pub nozzle: NozzleWish,
    /// The narrowest nozzle, where the maker names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_nozzle_mm: Option<f64>,
    pub cite: Vec<String>,
}

/// How hard the nozzle has to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NozzleWish {
    Any,
    /// A soft one prints it, and wears.
    HardAdvised,
    HardNeeded,
}

impl Filament {
    fn citations(&self, id: &str) -> Vec<(String, &[String])> {
        let mut all = vec![
            ("stiffness", &self.stiffness.cite),
            ("printing", &self.printing.cite),
        ];
        all.extend(self.impact.iter().map(|v| ("impact", &v.cite)));
        all.extend(self.wet_strength.iter().map(|v| ("wet_strength", &v.cite)));
        all.extend(self.rubbing.iter().map(|v| ("rubbing", &v.cite)));
        all.extend(self.sun.iter().map(|v| ("sun", &v.cite)));
        all.into_iter()
            .map(|(group, cite)| (format!("filament.{id}.{group}"), cite.as_slice()))
            .collect()
    }

    fn numbers(&self) -> Vec<(&'static str, f64)> {
        let mut all = vec![("stiffness.mpa", self.stiffness.mpa)];
        all.extend(self.stiffness.wet_mpa.map(|v| ("stiffness.wet_mpa", v)));
        all.extend(
            self.impact
                .as_ref()
                .map(|v| ("impact.kj_per_m2", v.kj_per_m2)),
        );
        all.extend(
            self.wet_strength
                .as_ref()
                .map(|v| ("wet_strength.tensile_z_mpa", v.tensile_z_mpa)),
        );
        all.extend(
            self.printing
                .min_nozzle_mm
                .map(|v| ("printing.min_nozzle_mm", v)),
        );
        all
    }
}

impl FilamentRules {
    /// The rules the app ships.
    pub fn builtin() -> Result<Self, Error> {
        Self::parse(LABEL, TEXT)
    }

    /// Read and check the data in `text`; `label` names the file in errors.
    pub fn parse(label: &str, text: &str) -> Result<Self, Error> {
        let rules: Self = toml::from_str(text).map_err(|e| Error::Filament {
            file: label.to_string(),
            message: format!("does not parse: {}", e.message()),
        })?;
        rules.validate(label)?;
        Ok(rules)
    }

    /// The data keeps its layout version and its sources, every built-in
    /// material and no other has an entry, every number is above zero, good
    /// is better than fair, and what a source says is a grade.
    pub fn validate(&self, label: &str) -> Result<(), Error> {
        let invalid = |message: String| Error::Filament {
            file: label.to_string(),
            message,
        };
        if self.schema_version != SCHEMA_VERSION {
            return Err(invalid(format!(
                "schema_version is {}; this version reads {SCHEMA_VERSION}",
                self.schema_version
            )));
        }
        let l = &self.limits;
        // More is better, and then less is.
        let pairs = [
            ("heat", l.heat.good_c, l.heat.fair_c),
            ("knocks", l.knocks.good_kj_per_m2, l.knocks.fair_kj_per_m2),
            ("load", l.load.good_mpa, l.load.fair_mpa),
            ("stiff", l.stiff.good_mpa, l.stiff.fair_mpa),
            ("flexible", l.flexible.fair_mpa, l.flexible.good_mpa),
            ("light", l.light.fair_g_per_cm3, l.light.good_g_per_cm3),
        ];
        for (name, high, low) in pairs {
            if !(high.is_finite() && low > 0.0 && high > low) {
                return Err(invalid(format!(
                    "limits.{name} must be above zero, and good better than fair"
                )));
            }
        }
        if !(l.heat.margin_c.is_finite() && l.heat.margin_c >= 0.0) {
            return Err(invalid("limits.heat.margin_c must not be below 0".into()));
        }
        if let Some(id) = crate::builtin_ids().find(|id| !self.filament.contains_key(*id)) {
            return Err(invalid(format!("material {id:?} has no entry")));
        }
        for (id, filament) in &self.filament {
            if !crate::builtin_ids().any(|builtin| builtin == id) {
                return Err(invalid(format!("there is no built-in material {id:?}")));
            }
            for (name, value) in filament.numbers() {
                if !(value.is_finite() && value > 0.0) {
                    return Err(invalid(format!(
                        "filament.{id}.{name} must be above zero, not {value}"
                    )));
                }
            }
            let stated = [&filament.rubbing, &filament.sun];
            if stated
                .into_iter()
                .flatten()
                .any(|s| s.grade == Grade::Unknown)
            {
                return Err(invalid(format!(
                    "filament.{id}: what no source says is left out, not unknown"
                )));
            }
        }
        let mut citations = vec![("limits.heat".to_string(), l.heat.cite.as_slice())];
        citations.extend(self.filament.iter().flat_map(|(id, f)| f.citations(id)));
        check_citations(&self.sources, &citations).map_err(invalid)
    }

    /// What `material` holds across its layers, in MPa: the less of dry test
    /// bars and of those that took up water, where the maker tests both.
    pub fn least_z_mpa(&self, material: &Material) -> f64 {
        let filament = self.filament.get(material.fit_key());
        let wet = filament.and_then(|f| f.wet_strength.as_ref());
        let dry = material.strength.tensile_z_mpa;
        wet.map_or(dry, |wet| wet.tensile_z_mpa.min(dry))
    }

    /// Whether a part of `material` bends, such as one of TPU.
    pub fn is_flexible(&self, material: &Material) -> bool {
        let filament = self.filament.get(material.fit_key());
        filament.is_some_and(|f| f.stiffness.mpa <= self.limits.flexible.good_mpa)
    }

    /// Whether a ring of `material` holds on something it is too small for by
    /// being stretched, such as a tyre on its rim: its bore is `round_mm` wide,
    /// and `tight_mm` smaller to a side than what is in it.
    pub fn holds_stretched(&self, material: &Material, round_mm: f64, tight_mm: f64) -> bool {
        self.is_flexible(material) && 2.0 * tight_mm <= STRETCHED * round_mm
    }

    /// `materials`, ranked by how well they stand what is `wanted`, without
    /// those `machine` cannot print.
    pub fn rank<'m>(
        &self,
        materials: &'m [Material],
        wanted: &Wanted,
        machine: &Machine,
    ) -> Ranking<'m> {
        let mut ranking = Ranking {
            suited: Vec::new(),
            left_out: Vec::new(),
        };
        for material in materials {
            let filament = self.filament.get(material.fit_key());
            let printing = filament.map(|f| &f.printing);
            let out = printing.and_then(|p| left_out(material, p, machine));
            if let Some(out) = out {
                ranking.left_out.push(out);
                continue;
            }
            ranking.suited.push(Suited {
                material,
                reasons: wanted
                    .needs
                    .iter()
                    .map(|need| self.reason(*need, material, filament, wanted.temperature_c))
                    .collect(),
                flexes: !wanted.needs.contains(&Need::Flexible)
                    && !wanted.needs.contains(&Need::Stiff)
                    && filament.is_some_and(|f| f.stiffness.mpa <= self.limits.flexible.good_mpa),
                care: printing.map_or_else(Vec::new, |p| care(p, machine)),
            });
        }
        // Stable, so materials that are equal keep the library's order.
        ranking.suited.sort_by(Suited::order);
        ranking
    }

    fn reason(
        &self,
        need: Need,
        material: &Material,
        filament: Option<&Filament>,
        temperature_c: Option<f64>,
    ) -> Reason {
        let l = &self.limits;
        let stiffness = filament.map(|f| &f.stiffness);
        let stated = |of: Option<&Stated>| (None, None, of.map(|s| s.grade));
        let (value, wet, grade) = match need {
            Need::Heat => {
                let (good, fair) = temperature_c
                    .map_or((l.heat.good_c, l.heat.fair_c), |t| (t + l.heat.margin_c, t));
                // A limit measured under the higher load of ISO 75 is on the
                // safe side.
                let softens = material.heat_limit.as_ref().map(|h| h.hdt_c);
                let grade = softens.map(|c| Grade::at_least(c, good, fair));
                (softens, None, grade)
            }
            Need::Knocks => {
                let takes = filament.and_then(|f| f.impact.as_ref());
                let takes = takes.map(|i| i.kj_per_m2);
                let (good, fair) = (l.knocks.good_kj_per_m2, l.knocks.fair_kj_per_m2);
                let grade = takes.map(|v| Grade::at_least(v, good, fair));
                (takes, None, grade)
            }
            Need::Load => {
                let wet = filament.and_then(|f| f.wet_strength.as_ref());
                let dry = material.strength.tensile_z_mpa;
                let (grade, wet) = wetted(dry, wet.map(|w| w.tensile_z_mpa), &l.load);
                (Some(dry), wet, Some(grade))
            }
            Need::Stiff => {
                let (grade, wet) = stiffness
                    .map(|s| wetted(s.mpa, s.wet_mpa, &l.stiff))
                    .unzip();
                (stiffness.map(|s| s.mpa), wet.flatten(), grade)
            }
            Need::Flexible => {
                let mpa = stiffness.map(|s| s.mpa);
                let grade =
                    mpa.map(|v| Grade::at_most(v, l.flexible.good_mpa, l.flexible.fair_mpa));
                (mpa, None, grade)
            }
            Need::Rubbing => stated(filament.and_then(|f| f.rubbing.as_ref())),
            Need::Sun => stated(filament.and_then(|f| f.sun.as_ref())),
            Need::Lightweight => {
                let density = material.density.g_per_cm3;
                let (good, fair) = (l.light.good_g_per_cm3, l.light.fair_g_per_cm3);
                (
                    Some(density),
                    None,
                    Some(Grade::at_most(density, good, fair)),
                )
            }
        };
        Reason {
            need,
            grade: grade.unwrap_or(Grade::Unknown),
            value,
            wet,
        }
    }
}

/// The grade of a value of dry bars, one lower where the wet ones do worse:
/// a part in use lies between the two. The wet value comes back where it
/// counted.
fn wetted(dry: f64, wet: Option<f64>, limits: &StressLimits) -> (Grade, Option<f64>) {
    let grade = |v| Grade::at_least(v, limits.good_mpa, limits.fair_mpa);
    let wet = wet.filter(|wet| grade(*wet).points() < grade(dry).points());
    match wet {
        Some(_) => (grade(dry).lower(), wet),
        None => (grade(dry), None),
    }
}

fn left_out<'m>(
    material: &'m Material,
    printing: &Printing,
    machine: &Machine,
) -> Option<LeftOut<'m>> {
    let narrow = printing
        .min_nozzle_mm
        .filter(|least| machine.nozzle_mm.is_some_and(|mm| mm < *least));
    let mut why = Vec::new();
    if printing.nozzle == NozzleWish::HardNeeded && machine.hard_nozzle == Some(false) {
        why.push(Obstacle::HardNozzle);
    }
    if narrow.is_some() {
        why.push(Obstacle::WiderNozzle);
    }
    if printing.closed_chamber && machine.closed_chamber == Some(false) {
        why.push(Obstacle::ClosedChamber);
    }
    (!why.is_empty()).then_some(LeftOut {
        material,
        why,
        least_nozzle_mm: narrow,
    })
}

fn care(printing: &Printing, machine: &Machine) -> Vec<Care> {
    let hard = printing.nozzle != NozzleWish::Any && machine.hard_nozzle != Some(true);
    [
        (printing.closed_chamber, Care::ClosedChamber),
        (printing.dry, Care::Dry),
        (hard, Care::HardNozzle),
    ]
    .into_iter()
    .filter_map(|(asked, care)| asked.then_some(care))
    .collect()
}

#[cfg(test)]
mod tests;
