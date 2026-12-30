//! What went wrong with a print, and what answers it (F-907).
//!
//! The user picks what they see ([`Cause`]). The rules say which changes of
//! the design are worth trying ([`Remedy`]), the first one first, and which
//! causes lie outside the design ([`Outside`]): in the slicer, the printer
//! or the filament. Threads between two walls, say, never come from the
//! shape. `acw-tools` tries each change on the part before the app offers it,
//! so the rules hold no size of a part, and no language model picks any of
//! this (AD-04).
//!
//! The rules ship as `data/print_failures.toml`, compiled into the app.
//! Every entry cites its sources, as materials and printer profiles do.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::source::{Source, check_citations};

/// The version of the file layout this crate reads.
pub const SCHEMA_VERSION: u32 = 1;

/// The file, as it ships.
const TEXT: &str = include_str!("../data/print_failures.toml");
const LABEL: &str = "print_failures.toml";

/// What the user sees of a print that went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    /// It came off the plate while it printed.
    CameOff,
    /// A corner lifted from the plate.
    CornerLifted,
    /// Something hung down.
    Sagged,
    /// Threads between its walls.
    Strings,
    /// It broke between two layers.
    BrokeAlongLayer,
    /// It broke somewhere else.
    BrokeElsewhere,
}

impl Cause {
    pub const ALL: [Self; 6] = [
        Self::CameOff,
        Self::CornerLifted,
        Self::Sagged,
        Self::Strings,
        Self::BrokeAlongLayer,
        Self::BrokeElsewhere,
    ];

    /// The name the project's files and the tools use.
    pub fn name(self) -> &'static str {
        match self {
            Self::CameOff => "came_off",
            Self::CornerLifted => "corner_lifted",
            Self::Sagged => "sagged",
            Self::Strings => "strings",
            Self::BrokeAlongLayer => "broke_along_layer",
            Self::BrokeElsewhere => "broke_elsewhere",
        }
    }

    /// The same in plain English, as the assistant reads it.
    pub fn label(self) -> &'static str {
        match self {
            Self::CameOff => "it came off the plate while it printed",
            Self::CornerLifted => "a corner lifted from the plate",
            Self::Sagged => "something sagged",
            Self::Strings => "it has strings between its walls",
            Self::BrokeAlongLayer => "it broke along a layer",
            Self::BrokeElsewhere => "it broke, and not along a layer",
        }
    }
}

/// A change of the design that answers a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Remedy {
    /// The part lies on a larger face.
    WiderFoot,
    /// The edges on the plate get a chamfer.
    FootChamfer,
    /// A material that pulls its corners up less.
    LessWarp,
    /// What hangs over gets a shape that holds itself up.
    Shape,
    /// The part lies so that nothing hangs over.
    NoOverhang,
    /// The part lies so that less of the load pulls its layers apart.
    AlongLayers,
    /// The sharp inside corners get rounded.
    RoundCorners,
    /// The thinnest walls get thicker.
    ThickerWalls,
    /// A material that holds more across its layers.
    Stronger,
}

impl Remedy {
    pub const ALL: [Self; 9] = [
        Self::WiderFoot,
        Self::FootChamfer,
        Self::LessWarp,
        Self::Shape,
        Self::NoOverhang,
        Self::AlongLayers,
        Self::RoundCorners,
        Self::ThickerWalls,
        Self::Stronger,
    ];

    /// Why it helps, in plain English, as the assistant reads it.
    pub fn why(self) -> &'static str {
        match self {
            Self::WiderFoot => "more of the part on the plate holds it better",
            Self::FootChamfer => "a chamfer along the edges on the plate takes the pull off them",
            Self::LessWarp => "this material pulls its corners up less as it cools",
            Self::Shape => "this shape holds itself up while it prints",
            Self::NoOverhang => "lying this way nothing hangs over",
            Self::AlongLayers => {
                "a print is weakest between its layers, and this way less of the load pulls them apart"
            }
            Self::RoundCorners => "a sharp inside corner is where a crack starts",
            Self::ThickerWalls => "a wall that carries a load needs about five lines of plastic",
            Self::Stronger => "the layers of this material hold more",
        }
    }
}

/// A cause that no change of the design cures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outside {
    DirtyPlate,
    /// The bed is not level, or the nozzle starts too high.
    FirstLayer,
    /// The slicer is set to another plate than the one in the printer.
    WrongPlate,
    ColdBed,
    NoBrim,
    Draught,
    StrongFan,
    NoSupports,
    WeakFan,
    TooFast,
    TooHot,
    TooCold,
    WetFilament,
    Retraction,
    WornNozzle,
    CloggedNozzle,
    /// Too few walls or too little infill in the slicer.
    FewWalls,
}

impl Outside {
    /// What to look at, in plain English, as the assistant reads it.
    pub fn label(self) -> &'static str {
        match self {
            Self::DirtyPlate => "the plate is dirty or greasy: wash it with dish soap",
            Self::FirstLayer => {
                "the first layer does not press on: level the bed and check the nozzle's height"
            }
            Self::WrongPlate => "the slicer is set to another plate than the one in the printer",
            Self::ColdBed => "the bed is too cold: 5 to 10 degrees more",
            Self::NoBrim => "it was printed without a brim",
            Self::Draught => "cold air reached the print: keep the door closed",
            Self::StrongFan => "the fan cools too much",
            Self::NoSupports => "it was printed without the supports it needs",
            Self::WeakFan => "the fan cools too little",
            Self::TooFast => "overhangs and bridges print too fast",
            Self::TooHot => "the nozzle is too hot",
            Self::TooCold => "the nozzle is too cold, or prints too fast for its heat",
            Self::WetFilament => "the filament is damp: dry the spool",
            Self::Retraction => "the slicer pulls the filament back too little between two walls",
            Self::WornNozzle => "the nozzle is worn",
            Self::CloggedNozzle => "the nozzle is partly clogged",
            Self::FewWalls => "too few walls or too little infill: 5 walls and 25 % for a load",
        }
    }
}

/// Where a cause outside the design lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum At {
    Slicer,
    Printer,
    Filament,
}

impl At {
    pub fn name(self) -> &'static str {
        match self {
            Self::Slicer => "slicer",
            Self::Printer => "printer",
            Self::Filament => "filament",
        }
    }
}

/// The rules for prints that went wrong.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrintFailures {
    pub schema_version: u32,
    pub failure: BTreeMap<Cause, Answers>,
    pub wider_foot: Gain,
    pub warping: Warping,
    pub strong_wall: StrongWall,
    pub stronger: Gain,
    #[serde(default)]
    pub sources: BTreeMap<String, Source>,
}

/// What answers one kind of failure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answers {
    /// The changes of the design worth trying, the first one first. None
    /// when the design is not the cause.
    pub changes: Vec<Change>,
    /// The causes outside the design, the likeliest first.
    pub outside: Vec<Elsewhere>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub what: Remedy,
    pub cite: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Elsewhere {
    pub what: Outside,
    pub at: At,
    pub cite: Vec<String>,
}

/// How many times better something has to be to be worth a change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gain {
    pub least_gain: f64,
}

/// How much materials pull their corners up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Warping {
    /// The ids of the built-in materials, the worst first. One that is not
    /// here is not ranked by the source.
    pub worst_first: Vec<String>,
    /// Those a large flat part is best printed in, the one that stands the
    /// most heat first.
    pub advised: Vec<String>,
    pub cite: Vec<String>,
}

/// How thick a wall is that has to hold something.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrongWall {
    /// In nozzle diameters.
    pub nozzles: f64,
    pub cite: Vec<String>,
}

impl PrintFailures {
    /// Read and check the data in `text`; `label` names the file in errors.
    pub fn parse(label: &str, text: &str) -> Result<Self, Error> {
        let rules: Self = toml::from_str(text).map_err(|e| Error::PrintFailures {
            file: label.to_string(),
            message: format!("does not parse: {}", e.message()),
        })?;
        rules.validate(label)?;
        Ok(rules)
    }

    /// The data keeps its layout version and its sources, answers every kind
    /// of failure, names each answer once, and ranks built-in materials only.
    pub fn validate(&self, label: &str) -> Result<(), Error> {
        let invalid = |message: String| Error::PrintFailures {
            file: label.to_string(),
            message,
        };
        if self.schema_version != SCHEMA_VERSION {
            return Err(invalid(format!(
                "schema_version is {}; this version reads {SCHEMA_VERSION}",
                self.schema_version
            )));
        }
        for cause in Cause::ALL {
            let name = cause.name();
            let Some(answers) = self.failure.get(&cause) else {
                return Err(invalid(format!("failure.{name} is missing")));
            };
            // Without one, the card would have nothing to say when no change
            // of the design helps.
            if answers.outside.is_empty() {
                return Err(invalid(format!(
                    "failure.{name} names no cause outside the design"
                )));
            }
            let twice = |n: usize, known: usize| n != known;
            let changes: std::collections::BTreeSet<Remedy> =
                answers.changes.iter().map(|c| c.what).collect();
            let outside: std::collections::BTreeSet<Outside> =
                answers.outside.iter().map(|c| c.what).collect();
            if twice(answers.changes.len(), changes.len())
                || twice(answers.outside.len(), outside.len())
            {
                return Err(invalid(format!("failure.{name} names an answer twice")));
            }
        }
        for (name, gain) in [
            ("wider_foot.least_gain", self.wider_foot.least_gain),
            ("stronger.least_gain", self.stronger.least_gain),
        ] {
            if !(gain.is_finite() && gain >= 1.0) {
                return Err(invalid(format!("{name} must be at least 1, not {gain}")));
            }
        }
        let nozzles = self.strong_wall.nozzles;
        if !(nozzles.is_finite() && nozzles > 0.0) {
            return Err(invalid(format!(
                "strong_wall.nozzles must be above zero, not {nozzles}"
            )));
        }
        let ranked = &self.warping.worst_first;
        for (i, id) in ranked.iter().enumerate() {
            if !crate::builtin_ids().any(|builtin| builtin == id) {
                return Err(invalid(format!("there is no built-in material {id:?}")));
            }
            if ranked[..i].contains(id) {
                return Err(invalid(format!("warping ranks {id:?} twice")));
            }
        }
        if let Some(id) = self.warping.advised.iter().find(|id| !ranked.contains(id)) {
            return Err(invalid(format!("warping advises {id:?} and ranks it not")));
        }
        let mut citations = vec![
            ("warping".to_string(), self.warping.cite.as_slice()),
            ("strong_wall".to_string(), self.strong_wall.cite.as_slice()),
        ];
        for (cause, answers) in &self.failure {
            let name = cause.name();
            citations.extend(answers.changes.iter().enumerate().map(|(i, change)| {
                let group = format!("failure.{name}.changes[{i}]");
                (group, change.cite.as_slice())
            }));
            citations.extend(answers.outside.iter().enumerate().map(|(i, cause)| {
                let group = format!("failure.{name}.outside[{i}]");
                (group, cause.cite.as_slice())
            }));
        }
        check_citations(&self.sources, &citations).map_err(invalid)
    }

    /// What answers a failure by `cause`.
    pub fn of(&self, cause: Cause) -> &Answers {
        static NOTHING: Answers = Answers {
            changes: Vec::new(),
            outside: Vec::new(),
        };
        self.failure.get(&cause).unwrap_or(&NOTHING)
    }

    /// The sources behind `cite`, in its order.
    pub fn cited(&self, cite: &[String]) -> Vec<Source> {
        cite.iter()
            .filter_map(|key| self.sources.get(key).cloned())
            .collect()
    }
}

impl Warping {
    /// The advised materials that pull up less than `id`, the one that
    /// stands the most heat first. None for a material nobody ranked.
    pub fn milder(&self, id: &str) -> Vec<&str> {
        let place = |id: &str| self.worst_first.iter().position(|one| one == id);
        let Some(now) = place(id) else {
            return Vec::new();
        };
        self.advised
            .iter()
            .filter(|one| place(one).is_some_and(|at| at > now))
            .map(String::as_str)
            .collect()
    }
}

/// The rules that ship with the app. The file is part of the app, and the
/// tests read it, so an error here means a broken build.
pub fn builtin() -> Result<PrintFailures, Error> {
    PrintFailures::parse(LABEL, TEXT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(from: &str, to: &str) -> String {
        assert!(TEXT.contains(from), "{from}");
        PrintFailures::parse("x.toml", &TEXT.replacen(from, to, 1))
            .unwrap_err()
            .to_string()
    }

    /// The ticket's promise: each kind leads to a change, or says that the
    /// design is not the cause.
    #[test]
    fn every_kind_of_failure_has_a_change_or_is_not_the_designs() {
        let rules = builtin().unwrap();
        for cause in Cause::ALL {
            let answers = rules.of(cause);
            assert!(!answers.outside.is_empty(), "{cause:?}");
            assert_eq!(answers.changes.is_empty(), cause == Cause::Strings);
            for change in &answers.changes {
                assert!(!rules.cited(&change.cite).is_empty());
            }
        }
        let first = |cause| rules.of(cause).changes[0].what;
        assert_eq!(first(Cause::CameOff), Remedy::WiderFoot);
        assert_eq!(first(Cause::CornerLifted), Remedy::FootChamfer);
        assert_eq!(first(Cause::BrokeAlongLayer), Remedy::AlongLayers);
    }

    #[test]
    fn a_wet_spool_is_the_filaments_fault() {
        let rules = builtin().unwrap();
        let first = &rules.of(Cause::Strings).outside[0];
        assert_eq!((first.what, first.at), (Outside::WetFilament, At::Filament));
        assert!(
            rules.cited(&first.cite)[0]
                .url
                .starts_with("https://wiki.bambulab.com/")
        );
    }

    #[test]
    fn a_material_that_warps_gives_way_to_an_advised_one() {
        let warping = builtin().unwrap().warping;
        assert_eq!(warping.milder("abs"), ["petg", "pla"]);
        assert_eq!(warping.milder("petg"), ["pla"]);
        assert!(warping.milder("pla").is_empty());
        // Nobody ranked it, so nothing is said to be better.
        assert!(warping.milder("tpu").is_empty());
    }

    /// The names in the files are those serde writes.
    #[test]
    fn a_cause_is_written_by_its_name() {
        for cause in Cause::ALL {
            assert_eq!(serde_json::to_value(cause).unwrap(), cause.name());
        }
    }

    #[test]
    fn data_that_breaks_a_rule_is_refused() {
        let cases = [
            ("schema_version = 1", "schema_version = 2", "reads 1"),
            ("[failure.strings]", "[failure.threads]", "does not parse"),
            ("least_gain = 1.25", "least_gain = 0.5", "at least 1"),
            ("nozzles = 5.0", "nozzles = 0.0", "above zero"),
            ("\"pa-cf\", \"pa\"", "\"pc\", \"pa\"", "no built-in"),
            ("\"pa-cf\", \"pa\"", "\"pa\", \"pa\"", "twice"),
            ("advised = [\"petg\"", "advised = [\"tpu\"", "ranks it not"),
            (
                "{ what = \"less_warp\"",
                "{ what = \"wider_foot\"",
                "names an answer twice",
            ),
            (
                "cite = [\"prusa-bridging\"]",
                "cite = []",
                "cites no source",
            ),
        ];
        for (from, to, says) in cases {
            let err = refused(from, to);
            assert!(err.contains(says), "{from} -> {to}: {err}");
            assert!(err.starts_with("print failure data x.toml"), "{err}");
        }
    }
}
