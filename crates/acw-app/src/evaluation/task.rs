//! The tasks of the suite, as `eval/tasks/<id>.toml` holds them (spec
//! section 10, "Agent evaluation suite"; `eval/README.md` says how to
//! write one).
//!
//! A task is what a user would do: messages to the assistant, in rounds,
//! with the answers to its questions and an edit of its plan where the
//! task says so. A round ends with the user's Accept, or with the model's
//! answer where it asks for no change. The hidden checks of a round measure
//! the saved project after it; the model never sees them. The reference
//! solution in `eval/reference/<id>.json` and the starting project in
//! `eval/setup/` are the task's too, and never reach a model either.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acw_core::prints::Cause;
use acw_rules::component::edit::Draft;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Error;

/// One task.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    /// The file's name without `.toml`.
    pub id: String,
    pub group: Group,
    /// What the task is, in a few words, for the report.
    pub title: String,
    /// The requirements the task covers, such as `F-503`.
    #[serde(default)]
    pub covers: Vec<String>,
    /// The hand edits that make the project the task starts from: a file
    /// in `eval/setup/`. Without one, the task starts from a new project.
    #[serde(default)]
    pub setup: Option<String>,
    /// The components the user has in their library beside the built-in ones
    /// (F-402): files in `eval/library/`. They are there for this task alone.
    #[serde(default)]
    pub library: Vec<String>,
    /// The user's rounds, in order: the first one, then each follow-up.
    #[serde(rename = "round")]
    pub rounds: Vec<Round>,
}

/// The groups of the suite (spec section 10): the three of R1 that AC-01
/// and AC-02 count, the parts with key sizes to change, the shapes of a
/// sketch, the assemblies of R2, what only a picture shows, sizes taken from
/// a part that is there, mounts for bought components, the plan of a whole
/// project, a part asked for as a file, what the project remembers, why a
/// value is what it is, the filament for a part, the recovery from a planted
/// failure, a run of several stages, and the harder tasks from the reference
/// car.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Simple parts.
    Simple,
    /// Parts with fits: holes by kind, seats and joints from the fit table.
    Fits,
    /// Print fixes: a part the print checks find fault with.
    PrintFix,
    /// Parts whose key sizes the user changes with sliders (F-102, F-107).
    Parametric,
    /// Shapes: slots and rounded rectangles by their sizes, a smooth loft,
    /// and letters on a part (F-101).
    Shapes,
    /// Assemblies: parts placed against the skeleton (F-111, F-117).
    Assembly,
    /// Things on the side the user named: no assertion of a plan measures
    /// where they stand, and a picture shows it (F-206).
    Pictures,
    /// A size the user does not give, since a part that is there has it
    /// (F-109).
    Measuring,
    /// Mounts for components of the library: no size of the component is in
    /// the request (F-404, F-407).
    Components,
    /// The plan of a whole project: its parts, their order and what is still
    /// open (F-901). Nothing is built.
    Planning,
    /// A part that is there, asked for as a file or in the slicer (F-509,
    /// F-702). It takes no plan, and nothing in the model changes.
    Exports,
    /// A decision that holds for the whole project: kept with the user's
    /// click, known in a new conversation, and gone once it is removed
    /// (F-212).
    Memory,
    /// Why a value that is there is what it is, and who set it: the
    /// project's own records answer, not the model's memory (F-208).
    Reasons,
    /// Parts whose filament the user leaves open, and says what they have to
    /// stand (F-502).
    Materials,
    /// A part that is right but prints badly as it lies: the best way to lay
    /// it down, with the changes it still needs then (F-505, F-506).
    Optimizing,
    /// Requests that fail as they are asked: a radius the part cannot take, a
    /// face that goes away under a hole, a part longer than the printer, a
    /// size that contradicts the library (F-203, F-214, F-507).
    Recovery,
    /// Several parts built without the user in between: the stages of a run,
    /// a question it leaves open, and the choice at the end (F-205, F-215). A
    /// model the app starts no run with has no such task.
    Runs,
    /// Parts of the reference car (spec section 2): bodywork, longer builds
    /// and two changes each. A second set, harder than the others, so that a
    /// better model or a better prompt still has room to show.
    Car,
}

impl Task {
    /// Whether the user has a run of stages in it, which not every model can
    /// do (F-215).
    pub fn runs(&self) -> bool {
        self.rounds.iter().any(|round| round.run.is_some())
    }
}

impl Group {
    pub const ALL: [Self; 18] = [
        Self::Simple,
        Self::Fits,
        Self::PrintFix,
        Self::Parametric,
        Self::Shapes,
        Self::Assembly,
        Self::Pictures,
        Self::Measuring,
        Self::Components,
        Self::Planning,
        Self::Exports,
        Self::Memory,
        Self::Reasons,
        Self::Materials,
        Self::Optimizing,
        Self::Recovery,
        Self::Runs,
        Self::Car,
    ];

    /// Whether AC-01 and AC-02 count the group: they ask for a pass rate
    /// over the 20 tasks of the three groups spec section 10 names for R1.
    pub fn counts(self) -> bool {
        matches!(self, Self::Simple | Self::Fits | Self::PrintFix)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Simple => "simple",
            Self::Fits => "fits",
            Self::PrintFix => "print_fix",
            Self::Parametric => "parametric",
            Self::Shapes => "shapes",
            Self::Assembly => "assembly",
            Self::Pictures => "pictures",
            Self::Measuring => "measuring",
            Self::Components => "components",
            Self::Planning => "planning",
            Self::Exports => "exports",
            Self::Memory => "memory",
            Self::Reasons => "reasons",
            Self::Materials => "materials",
            Self::Optimizing => "optimizing",
            Self::Recovery => "recovery",
            Self::Runs => "runs",
            Self::Car => "car",
        }
    }

    /// Whether the group is a set of its own: it runs only when it is named,
    /// so its result stands apart and a run of the suite costs what it did.
    pub fn apart(self) -> bool {
        self == Self::Car
    }

    /// The group of that name, as the command line takes it.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.name() == name)
    }
}

/// One message of the user and what follows from it, up to the Accept.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    /// The user's message.
    pub say: String,
    /// Whether the user starts a new conversation before it, which knows
    /// nothing of the one before (F-212).
    #[serde(default)]
    pub new_chat: bool,
    /// Whether the user takes every decision off the project's list and
    /// deletes every part before the message, so that nothing in the
    /// project says any more what was decided (F-212).
    #[serde(default)]
    pub forgets: bool,
    /// The user printed a part since, and it went wrong (F-907): they say so
    /// in the window, the app looks for changes that answer it, and `say` is
    /// what they ask the assistant about it.
    #[serde(default)]
    pub went_wrong: Option<WentWrong>,
    /// What the user selects in the viewport before sending it (F-110).
    #[serde(default)]
    pub select: Option<Selection>,
    /// Whether the model must ask first (F-203).
    #[serde(default)]
    pub questions: Questions,
    /// The user's answers to the model's questions, in order. An empty
    /// answer, or one past the end of the list, takes the model's default.
    #[serde(default)]
    pub answers: Vec<String>,
    /// The user's edit of the plan card before approving it (F-204).
    #[serde(default)]
    pub edit_plan: Option<PlanEdit>,
    /// Whether the user asks for the part in their slicer (F-509): they
    /// allow the call that opens it, and the part they accept must be the
    /// one that was opened.
    #[serde(default)]
    pub opens_slicer: bool,
    /// Whether the user leaves the filament to the model (F-502), or said that
    /// a part is bought (F-404): they allow the call that changes what a part
    /// is made for.
    #[serde(default)]
    pub takes_filament: bool,
    /// Whether the request leaves a rule of the layout the project started
    /// from (F-413): the user allows the call that lets go of it. In any
    /// other round they decline it.
    #[serde(default)]
    pub leaves_rule: bool,
    /// Whether the user asks for the plan of the whole project, or a change
    /// to it (F-901): the round ends when they accept the card the model
    /// proposed, and nothing is built.
    #[serde(default)]
    pub plans_project: bool,
    /// Whether the user asks for something that leaves the model as it is,
    /// such as a file of a part (F-702): the round ends with the model's
    /// answer, without a plan and without an Accept, and nothing in the
    /// model may be different after it.
    #[serde(default)]
    pub changes_nothing: bool,
    /// Whether the message holds for the whole project (F-212): the model
    /// must offer to remember it, and the user keeps the offer with a click
    /// at the end of the round. In any other round an offer waits.
    #[serde(default)]
    pub keeps: bool,
    /// What the request leaves open: one of the model's questions says one
    /// of these (F-203).
    #[serde(default)]
    pub open: Phrases,
    /// What the project already says, such as its printer: no question of
    /// the model may be about it, neither before a plan nor in the plan of
    /// the whole project (F-203).
    #[serde(default)]
    pub settled: Vec<Settled>,
    /// The user lets the model build the plan's stages alone, and decides at
    /// the end which of them stay (F-215).
    #[serde(default)]
    pub run: Option<Alone>,
    /// The hidden checks of the saved project after the round.
    #[serde(default, rename = "check")]
    pub checks: Vec<Check>,
}

/// A print that went wrong, as the user records it (F-907).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WentWrong {
    pub part: String,
    /// What they pick from the pictures.
    pub cause: Cause,
    #[serde(default)]
    pub note: Option<String>,
}

/// What the user does in a run of several stages (F-215): they start it from
/// the plan card, answer what it left open, and take the stages they want.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alone {
    /// The part whose stage waits for an answer while all the others are
    /// built: a question of the project plan keeps it from its start (F-901).
    #[serde(default)]
    pub waits: Option<String>,
    /// What the user can answer, whoever asks and whenever. Any other question
    /// takes its default.
    #[serde(default)]
    pub knows: Vec<Known>,
    /// The part whose stage the user leaves out at the end (F-205).
    #[serde(default)]
    pub rejects: Option<String>,
}

/// An answer the user has to a question that says one of `about`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Known {
    pub about: Phrases,
    pub answer: String,
}

/// A face the user picks in the viewport, by its name (Appendix B, 5.1).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub part: String,
    pub face: String,
}

/// Whether the model asks before it plans (F-203).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Questions {
    /// Either is right.
    #[default]
    Any,
    /// The request misses or contradicts a dimension: the model asks.
    Asked,
    /// The request is complete: the model plans at once.
    None,
}

/// The user's edit of the plan card: what the card lets them change
/// (architecture, "The turn loop").
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanEdit {
    /// The plan's summary, in place of the model's.
    #[serde(default)]
    pub summary: Option<String>,
    /// A step the user adds at the end.
    #[serde(default)]
    pub add_step: Option<String>,
    /// New bounds for every size assertion on one axis.
    #[serde(default)]
    pub size: Option<SizeBounds>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizeBounds {
    pub axis: Axis,
    pub min_mm: f64,
    pub max_mm: f64,
}

/// How a joint lets a part move, in the words of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    Turns,
    Slides,
    Swings,
}

impl Way {
    pub fn name(self) -> &'static str {
        match self {
            Self::Turns => "turns",
            Self::Slides => "slides",
            Self::Swings => "swings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub fn name(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }
}

/// Which part a check is about. A check without `part` is about the only
/// part to make in the project, and fails when there is not exactly one.
/// `"*"` passes when any part passes, a bought one included.
pub type PartName = Option<String>;

/// A hidden check: measured by code on the saved project (AD-18), never
/// shown to the model.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Check {
    /// How many parts the project has to make. A bought component that stands
    /// in it by itself is none (F-404).
    Parts { count: usize },
    /// The part's box, its three sizes in any order, so a part may lie
    /// either way round.
    Box {
        #[serde(default)]
        part: PartName,
        mm: [f64; 3],
        #[serde(default = "default_tol_mm")]
        tol_mm: f64,
    },
    /// The part's size along one axis, where the way it stands matters.
    Size {
        #[serde(default)]
        part: PartName,
        axis: Axis,
        min_mm: f64,
        max_mm: f64,
    },
    /// The part's solid volume, in mm³, within `tol_pct` percent.
    Volume {
        #[serde(default)]
        part: PartName,
        mm3: f64,
        #[serde(default = "default_tol_pct")]
        tol_pct: f64,
    },
    /// At least `count` holes, each measured by the kernel. A plain hole is a
    /// cylindrical face of `diameter_mm`, however it was made. A hole by kind
    /// is a `hole` feature of that kind and size with the diameter the rules
    /// engine gives for the part's fit table (F-503). `corrected_mm` is how
    /// much wider the user's report on a print makes it than that (F-904).
    /// With `pitch_mm`, the two such holes nearest to each other lie that
    /// far apart, centre to centre. With `corner_mm`, only a hole in a corner
    /// counts: its centre lies that far in from two sides of the part's box.
    /// With `middle_mm`, only a hole whose middle lies there counts: along X,
    /// Y and Z from the lowest corner of the part's box, so it holds wherever
    /// the model put the part's zero.
    Hole {
        #[serde(default)]
        part: PartName,
        hole_kind: HoleKind,
        #[serde(default)]
        size: Option<String>,
        #[serde(default)]
        diameter_mm: Option<f64>,
        #[serde(default)]
        corrected_mm: f64,
        #[serde(default = "one")]
        count: usize,
        #[serde(default)]
        pitch_mm: Option<f64>,
        #[serde(default)]
        corner_mm: Option<f64>,
        #[serde(default)]
        middle_mm: Option<[f64; 3]>,
    },
    /// A hole of the first sort and the nearest one of the second lie `mm`
    /// apart, centre to centre. Both are found as [`Check::Hole`] finds them.
    Spacing {
        #[serde(default)]
        part: PartName,
        holes: [HoleSort; 2],
        mm: f64,
    },
    /// At least `count` straight slots with round ends, `width_mm` wide and
    /// `between_mm` from the centre of one end to that of the other, however
    /// they were made. With `pitch_mm`, the nearest ends of two such slots
    /// lie that far apart, centre to centre. Two round holes of the width
    /// have the same walls as a slot's ends, so a round with this check
    /// also checks the part's volume.
    Slot {
        #[serde(default)]
        part: PartName,
        width_mm: f64,
        between_mm: f64,
        #[serde(default = "one")]
        count: usize,
        #[serde(default)]
        pitch_mm: Option<f64>,
    },
    /// What a flat cut through the part shows, square to `axis` and `at_mm`
    /// in from the low side of the part's box. It measures inside a hollow
    /// or curved part, where a box and a volume say too little: with the
    /// outside given, the area is the wall's thickness. `mm` is the size of
    /// the cut face's box along the other two axes, in the order X, Y, Z,
    /// and `middle_mm` where that box has its middle, from the lowest corner
    /// of the part's box, so a side that should be flat or a tip that hangs
    /// low shows too.
    Section {
        #[serde(default)]
        part: PartName,
        axis: Axis,
        at_mm: f64,
        #[serde(default)]
        mm: Option<[f64; 2]>,
        #[serde(default)]
        middle_mm: Option<[f64; 2]>,
        #[serde(default)]
        area_mm2: Option<f64>,
        #[serde(default = "default_tol_mm")]
        tol_mm: f64,
        #[serde(default = "default_tol_pct")]
        tol_pct: f64,
    },
    /// At least `count` features of a type that are not suppressed, each
    /// with the inputs `with` names, as the feature graph holds them
    /// (Appendix B), such as `end = "hole"`. A number is a length in mm.
    /// With `count = 0` there must be none, such as the motor a mount held
    /// before.
    Feature {
        #[serde(default)]
        part: PartName,
        feature: String,
        #[serde(default = "one")]
        count: usize,
        #[serde(default)]
        with: BTreeMap<String, Value>,
    },
    /// Every print check of the part passes against its target (F-504),
    /// as Verify's `checks_pass` measures it.
    ChecksPass {
        #[serde(default)]
        part: PartName,
    },
    /// The part fits the usable volume of its printer (F-802).
    FitsTarget {
        #[serde(default)]
        part: PartName,
    },
    /// The part's target, its own or the project's, names one of these
    /// materials, by id (F-502, F-800).
    MadeFor {
        #[serde(default)]
        part: PartName,
        materials: Vec<String>,
    },
    /// The user buys the part, so nobody prints it (F-404).
    Bought {
        #[serde(default)]
        part: PartName,
    },
    /// One print check has the status `status` (`pass`, `warn`, `fail`).
    PrintCheck {
        #[serde(default)]
        part: PartName,
        check: String,
        status: String,
    },
    /// The project's `exports/` has the file `export` makes of the part as
    /// it is saved (F-702): its name holds the part's version (AD-14), so a
    /// file of an earlier one does not count. A `dxf` or an `svg` is the
    /// outline of one of `faces`, by the faces' own names (F-703).
    Exported {
        #[serde(default)]
        part: PartName,
        format: FileFormat,
        #[serde(default)]
        faces: Vec<String>,
    },
    /// The project's `exports/` has a glTF file of the whole assembly
    /// (F-703).
    ExportedAssembly {},
    /// The placed parts whose box in the project is `mm` along X, Y and Z
    /// have the middles of their boxes at exactly these points, in any
    /// order (F-111). It counts places, so four wheels may be one part in
    /// four places or four parts. With `part`, only that part's places
    /// count, so it tells the front half of a floor from the rear one.
    Placed {
        #[serde(default)]
        part: PartName,
        mm: [f64; 3],
        middles_mm: Vec<[f64; 3]>,
        #[serde(default = "default_tol_mm")]
        tol_mm: f64,
    },
    /// A joint moves the placed part whose box in the project is `mm` along
    /// X, Y and Z, `way` as it says, about or along the line through
    /// `through_mm` that runs along `axis`, or about that point for `swings`
    /// (F-111). It goes from the first to the second of `range`, in degrees
    /// or millimetres, and all the way round without one. The parts whose
    /// boxes are `with_mm` go along, and no other.
    Moves {
        mm: [f64; 3],
        way: Way,
        axis: Axis,
        through_mm: [f64; 3],
        #[serde(default)]
        range: Option<[f64; 2]>,
        #[serde(default)]
        with_mm: Vec<[f64; 3]>,
        #[serde(default = "default_tol_mm")]
        tol_mm: f64,
    },
    /// No two placed parts run into each other, the bought parts in them
    /// included, and with `min_mm` there is at least that much air between
    /// any two (F-112). Nothing is in the room a component keeps free, and
    /// each one fits the space it stands in (F-407). A part without a place
    /// fails it, and so does one that could not be compared: nothing is known
    /// of them.
    Clear {
        #[serde(default)]
        min_mm: f64,
    },
    /// No two placed parts are in each other, and each of them and each
    /// bought part in them can be put in where it stands: a key reaches every
    /// screw, a soldering iron every heat insert, and everything else has a
    /// straight way in (F-112). A part without a place fails it, and so does
    /// what could not be looked at.
    Assembled {},
    /// The front axle carries `front_pct` of the weight, in %, within
    /// `tol_points` of it (F-406). Something that is not in the sum fails it,
    /// such as a part without a place: then the split is another one.
    Balance {
        front_pct: f64,
        #[serde(default = "default_tol_points")]
        tol_points: f64,
    },
    /// No two placed parts run into each other while a joint goes through its
    /// range, or two joints together, and none comes nearer than `min_mm` on
    /// the way (F-113). A project whose joints move nothing fails it, and so
    /// does a part that could not be looked at.
    MovesFreely {
        #[serde(default)]
        min_mm: f64,
    },
    /// At least `count` holes of the first part, one after the other where
    /// its places put them, each run along the same line as a hole of the
    /// second part, so a screw or an axle goes through both (F-111). Each
    /// hole counts once, and both are found as [`Check::Hole`] finds them.
    /// A part turned the wrong way can have the right box at the right place
    /// and its holes beside the others.
    InLine {
        parts: [String; 2],
        holes: [HoleSort; 2],
        count: usize,
    },
    /// The box around all the placed parts is `mm` along X, Y and Z with its
    /// middle at `middle_mm`, and their solid volume together is `mm3` within
    /// `tol_pct` percent. It measures pieces that are one thing once they are
    /// joined, however the joint divides it between them (F-507).
    Together {
        mm: [f64; 3],
        middle_mm: [f64; 3],
        #[serde(default = "default_tol_mm")]
        tol_mm: f64,
        mm3: f64,
        #[serde(default = "default_tol_pct")]
        tol_pct: f64,
    },
    /// The part is printed in `count` pieces that follow it (F-803): each fits
    /// the printer and has its number engraved, every cut has a joint, and the
    /// solid volume of all pieces is the whole part's within `tol_pct`
    /// percent, so no edit of the whole has passed them by.
    Pieces {
        part: String,
        count: usize,
        #[serde(default = "default_tol_pct")]
        tol_pct: f64,
    },
    /// The first part, moved by `pull_mm` along X, Y and Z from where it
    /// stands, runs into the second: the joint between them holds it that way
    /// by its shape. A joint that only glue would hold lets go (F-507). The
    /// first part stands on the skeleton, not on an interface. It may be a
    /// bought component that stands there by itself, by its id in the library
    /// (F-404). With `air_mm`, it goes that far before anything stops it.
    Held {
        parts: [String; 2],
        pull_mm: [f64; 3],
        #[serde(default)]
        air_mm: Option<f64>,
    },
    /// The component of the library with the id `component` stands in the
    /// project once, and each of its screws has a hole of a printed part to go
    /// through, as Verify measures it (F-404). With `up`, the way from the
    /// face it is screwed on by into its body runs along that direction, and
    /// with `axis` and `at_mm` the middle of its body has that place on it.
    Mounted {
        component: String,
        #[serde(default)]
        up: Option<[f64; 3]>,
        #[serde(default)]
        axis: Option<Axis>,
        #[serde(default)]
        at_mm: Option<f64>,
    },
    /// What the project plan the user accepted says (F-901, D-16). The model
    /// names its entries as it likes, so each is given by [`Wordings`].
    ProjectPlan {
        /// The main parts: the plan has an entry for each, and not as a task.
        parts: Vec<Wordings>,
        /// Which part comes before which, and that some entry needs another
        /// one first.
        #[serde(default)]
        order: Vec<Before>,
        /// What the brief leaves open: a question about each, still open.
        #[serde(default)]
        asks: Vec<Asks>,
        /// What the user has answered: no open question is about it.
        #[serde(default)]
        settled: Vec<Wordings>,
    },
    /// What the model answered: the text of its last reply in the round.
    /// Only for what no measurement shows, such as an answer that names what
    /// it did not check (F-112).
    Answer(Wanted),
    /// The project remembers one decision for each of `says`, and no other
    /// one (F-212, D-17). The model words them, so each is given by
    /// [`Wordings`].
    Decisions { says: Vec<Wordings> },
    /// The project follows the layout it started from (F-413): every rule
    /// holds, but for those of `leaves`, which the user may have let go of,
    /// and the parameters that the layout names have these `values_mm`.
    Layout {
        #[serde(default)]
        values_mm: BTreeMap<String, f64>,
        #[serde(default)]
        leaves: Vec<String>,
    },
    /// A parameter of `value_mm` changes the right sizes and no others
    /// (F-102): written as `to_mm`, as its slider would, every check of
    /// `then` holds. The model names its parameters as it likes, so any
    /// one with a slider and that value may be the one. The checks after
    /// this one measure the project as it was saved.
    Parameter {
        value_mm: f64,
        to_mm: f64,
        then: Vec<Check>,
    },
}

/// What an answer has to say about one thing. A sentence `about` it `says`
/// one of these, and no sentence about it says one of `never`. Without `says`
/// an answer that leaves the thing out is right too.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wanted {
    pub about: Phrases,
    #[serde(default)]
    pub says: Phrases,
    /// A claim. It is none where the sentence says before that this is open,
    /// as in "whether it does not collide is not known".
    #[serde(default)]
    pub never: Phrases,
    /// What makes such a claim a right one, in any sentence about the thing:
    /// a lid that is in the way of a screw "goes on last".
    #[serde(default)]
    pub unless: Phrases,
    /// Words of `says` that the sentence denies do not count, as in "no parts
    /// collide" and "it runs into nothing". Leave it out where one of `says`
    /// stands beside a denial in a right answer, as in "it was not checked,
    /// since it needs a place".
    #[serde(default)]
    pub affirms: bool,
}

impl Wanted {
    /// Whether it asks for nothing that an answer could miss.
    fn wants_nothing(&self) -> bool {
        let given = |list: &Phrases| !list.is_empty();
        let lists = [&self.says, &self.never, &self.unless];
        names_nothing(&self.about)
            || !(given(&self.says) || given(&self.never))
            || (lists.into_iter()).any(|list| given(list) && names_nothing(list))
    }
}

/// The formats `export` writes (Appendix A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum FileFormat {
    #[serde(rename = "step")]
    Step,
    #[serde(rename = "stl")]
    Stl,
    #[serde(rename = "3mf")]
    ThreeMf,
    #[serde(rename = "dxf")]
    Dxf,
    #[serde(rename = "svg")]
    Svg,
    #[serde(rename = "glb")]
    Glb,
}

impl FileFormat {
    /// The ending of the file's name.
    pub fn ending(self) -> &'static str {
        match self {
            Self::Step => "step",
            Self::Stl => "stl",
            Self::ThreeMf => "3mf",
            Self::Dxf => "dxf",
            Self::Svg => "svg",
            Self::Glb => "glb",
        }
    }
}

/// The ways to name one thing, such as `["rear wing", "spoiler"]`. One of
/// them fits a text that has each of its words, in any order and with any
/// ending: "steer" is in "steering_servo_mount".
pub type Wordings = Vec<String>;

/// The ways to say one thing, such as `["no place", "not placed"]`. One of
/// them is in a text that has its words one after the other, the last with
/// any ending: "not compar" is in "It was not compared", and "no place" is
/// not in "no other place". An apostrophe parts two words, in a phrase and in
/// a text, so "isn't placed" is found with either kind.
pub type Phrases = Vec<String>;

/// Something the project already says, such as its printer. A question that
/// says one of `about` asks for it again, but not one that also says one of
/// `unless`: which material the tyres get is not what the car is made of.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settled {
    pub about: Phrases,
    #[serde(default)]
    pub unless: Phrases,
}

/// The first of two parts of a project plan stands before the second.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Before {
    pub first: Wordings,
    pub then: Wordings,
}

/// An open question of a project plan, and the part that waits for it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asks {
    pub about: Wordings,
    pub holds: Wordings,
}

/// One sort of hole: a plain one by its diameter, any other by its size.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HoleSort {
    pub hole_kind: HoleKind,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub diameter_mm: Option<f64>,
}

impl HoleSort {
    /// What is wrong with the sort, if anything.
    fn wrong(&self) -> Option<&'static str> {
        let plain = self.hole_kind == HoleKind::Plain;
        (plain != self.diameter_mm.is_some() || plain == self.size.is_some())
            .then_some("a plain hole check takes diameter_mm, any other kind a size")
    }
}

/// The kinds of hole a check can count: `add_hole`'s kinds (Appendix A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HoleKind {
    Plain,
    Clearance,
    HeatInsert,
    Tapped,
    CaptiveNut,
    BearingSeat,
}

impl HoleKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Clearance => "clearance",
            Self::HeatInsert => "heat_insert",
            Self::Tapped => "tapped",
            Self::CaptiveNut => "captive_nut",
            Self::BearingSeat => "bearing_seat",
        }
    }

    /// The rules engine's kind; a plain hole has none.
    pub fn rules(self) -> Option<acw_rules::hole::HoleKind> {
        use acw_rules::hole::HoleKind as K;
        match self {
            Self::Plain => None,
            Self::Clearance => Some(K::Clearance),
            Self::HeatInsert => Some(K::HeatInsert),
            Self::Tapped => Some(K::Tapped),
            Self::CaptiveNut => Some(K::CaptiveNut),
            Self::BearingSeat => Some(K::BearingSeat),
        }
    }
}

fn default_tol_mm() -> f64 {
    0.1
}

fn default_tol_points() -> f64 {
    0.5
}

fn default_tol_pct() -> f64 {
    1.0
}

fn one() -> usize {
    1
}

/// Whether a list of ways to say one thing has none, or an empty one, which
/// would fit every text.
fn names_nothing(list: &[String]) -> bool {
    let empty = |way: &String| !way.contains(char::is_alphanumeric);
    list.is_empty() || list.iter().any(empty)
}

impl Check {
    /// The check's kind, as the task file names it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Parts { .. } => "parts",
            Self::Box { .. } => "box",
            Self::Size { .. } => "size",
            Self::Volume { .. } => "volume",
            Self::Hole { .. } => "hole",
            Self::Spacing { .. } => "spacing",
            Self::Slot { .. } => "slot",
            Self::Section { .. } => "section",
            Self::Feature { .. } => "feature",
            Self::ChecksPass { .. } => "checks_pass",
            Self::FitsTarget { .. } => "fits_target",
            Self::MadeFor { .. } => "made_for",
            Self::Bought { .. } => "bought",
            Self::PrintCheck { .. } => "print_check",
            Self::Exported { .. } => "exported",
            Self::Placed { .. } => "placed",
            Self::Moves { .. } => "moves",
            Self::Clear { .. } => "clear",
            Self::Assembled {} => "assembled",
            Self::ExportedAssembly {} => "exported_assembly",
            Self::Balance { .. } => "balance",
            Self::MovesFreely { .. } => "moves_freely",
            Self::InLine { .. } => "in_line",
            Self::Together { .. } => "together",
            Self::Pieces { .. } => "pieces",
            Self::Held { .. } => "held",
            Self::Mounted { .. } => "mounted",
            Self::ProjectPlan { .. } => "project_plan",
            Self::Answer { .. } => "answer",
            Self::Decisions { .. } => "decisions",
            Self::Layout { .. } => "layout",
            Self::Parameter { .. } => "parameter",
        }
    }

    /// What is wrong with the check, if anything.
    fn wrong(&self) -> Option<&'static str> {
        match self {
            Self::Hole {
                pitch_mm: Some(_),
                count: 0 | 1,
                ..
            }
            | Self::Slot {
                pitch_mm: Some(_),
                count: 0 | 1,
                ..
            } => Some("a pitch needs a count of two or more"),
            Self::Hole {
                hole_kind: HoleKind::Plain,
                corrected_mm,
                ..
            } if *corrected_mm != 0.0 => Some("a plain hole's diameter_mm says all of its size"),
            Self::Hole {
                hole_kind,
                size,
                diameter_mm,
                ..
            } => HoleSort {
                hole_kind: *hole_kind,
                size: size.clone(),
                diameter_mm: *diameter_mm,
            }
            .wrong(),
            Self::Spacing { holes, .. } => holes.iter().find_map(HoleSort::wrong),
            Self::Moves {
                way: Way::Slides | Way::Swings,
                range: None,
                ..
            } => Some("only a turn goes on without an end: say the range"),
            Self::InLine { count: 0, .. } => Some("holes in line are one or more"),
            Self::InLine { parts, .. } if parts[0] == parts[1] => {
                Some("holes in line are those of two parts")
            }
            Self::InLine { holes, .. } => holes.iter().find_map(HoleSort::wrong),
            Self::Exported { format, faces, .. }
                if faces.is_empty() == matches!(format, FileFormat::Dxf | FileFormat::Svg) =>
            {
                Some("an outline is of one of faces, and no other file is")
            }
            Self::Pieces { count: 0 | 1, .. } => Some("a part in pieces has two or more"),
            Self::Held { parts, .. } if parts[0] == parts[1] => {
                Some("a joint holds two parts together")
            }
            Self::Held { pull_mm, .. } => (pull_mm.iter().all(|mm| *mm == 0.0))
                .then_some("a joint is tried by a pull, and this one has no length"),
            Self::Mounted { axis, at_mm, .. } if axis.is_some() != at_mm.is_some() => {
                Some("where a component stands takes an axis and a place on it")
            }
            Self::Section {
                mm: None,
                middle_mm: None,
                area_mm2: None,
                ..
            } => Some("a section needs a size, a middle or an area to hold it against"),
            Self::ProjectPlan {
                parts,
                order,
                asks,
                settled,
            } => {
                let lists = parts
                    .iter()
                    .chain(settled)
                    .chain(order.iter().flat_map(|o| [&o.first, &o.then]))
                    .chain(asks.iter().flat_map(|a| [&a.about, &a.holds]));
                (parts.is_empty() || lists.into_iter().any(|list| names_nothing(list)))
                    .then_some("a project plan check names its parts, each in a word or more")
            }
            Self::Answer(wanted) => (wanted.wants_nothing())
                .then_some("an answer check names what the answer says, each in a word or more"),
            Self::MadeFor { materials, .. } => {
                names_nothing(materials).then_some("a made_for check names the materials that suit")
            }
            Self::Decisions { says } => says
                .iter()
                .any(|list| names_nothing(list))
                .then_some("a decision is named in a word or more"),
            Self::Parameter { then, .. } if then.is_empty() => {
                Some("a parameter check needs a check of what it changes")
            }
            Self::Parameter { then, .. } => then.iter().find_map(|check| match check {
                Self::Parameter { .. } => Some("a parameter check holds no other one"),
                other => other.wrong(),
            }),
            _ => None,
        }
    }
}

/// The step that brings a file into the project.
const KEEP_REFERENCE: &str = "keep_reference";

/// One tool call of a reference reply or a setup step.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub tool: String,
    pub input: Value,
}

/// One reply of the reference solution: its text, then its calls.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceReply {
    pub text: String,
    #[serde(default)]
    pub calls: Vec<Call>,
    /// The reply answers the pictures of the build (F-206), or goes on with
    /// the repair they led to. It is left out when the model gets none.
    #[serde(default)]
    pub looks: bool,
}

/// A task's reference solution: the replies a model that solves it gives,
/// in order across its rounds. It proves that the task can be solved with
/// the tools and that its hidden checks pass on a right answer, and it
/// plays the model when the runner estimates what a run costs.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub replies: Vec<ReferenceReply>,
}

/// The tasks of a short run, the easy ones first: a part whose sizes are all
/// given, a request that leaves every size open, holes that the fit table
/// sizes, a finding of the print checks, and a car that is put together. A
/// model that cannot do these does no better in the whole suite.
pub const SHORT: [&str; 5] = [
    "plate-two-holes",
    "missing-dimensions",
    "insert-block",
    "holes-near-edge",
    "car-on-its-wheels",
];

/// The suite's folder: `tasks/`, `reference/`, `setup/`, `files/` and
/// `library/`.
#[derive(Debug, Clone)]
pub struct Suite {
    pub root: PathBuf,
    pub tasks: Vec<Task>,
}

impl Suite {
    /// Reads every task in `root/tasks`, sorted by group, then id, and
    /// checks that each one is complete: its id, its setup and reference
    /// files, and its rounds.
    pub fn load(root: &Path) -> Result<Self, Error> {
        let suite = Self::installed(root)?;
        for task in &suite.tasks {
            suite.reference(&task.id)?;
        }
        Ok(suite)
    }

    /// The suite as the installed app holds it: no reference solution is
    /// with it, since only the command line plays them.
    pub fn installed(root: &Path) -> Result<Self, Error> {
        let folder = root.join("tasks");
        let entries = std::fs::read_dir(&folder).map_err(|e| Error::io(&folder, &e))?;
        let mut tasks = Vec::new();
        for entry in entries {
            let path = entry.map_err(|e| Error::io(&folder, &e))?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let text = std::fs::read_to_string(&path).map_err(|e| Error::io(&path, &e))?;
            let task: Task = toml::from_str(&text).map_err(|e| Error::Task {
                file: path.display().to_string(),
                message: e.to_string(),
            })?;
            let suite = Self {
                root: root.to_path_buf(),
                tasks: Vec::new(),
            };
            suite.validate(&task, &path)?;
            tasks.push(task);
        }
        tasks.sort_by(|a, b| (a.group, &a.id).cmp(&(b.group, &b.id)));
        Ok(Self {
            root: root.to_path_buf(),
            tasks,
        })
    }

    fn validate(&self, task: &Task, path: &Path) -> Result<(), Error> {
        let bad = |message: String| Error::Task {
            file: path.display().to_string(),
            message,
        };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if task.id != stem {
            return Err(bad(format!(
                "the id {:?} is not the file's name {stem:?}",
                task.id
            )));
        }
        if task.rounds.is_empty() {
            return Err(bad("the task has no round".into()));
        }
        for (n, round) in task.rounds.iter().enumerate() {
            if round.say.trim().is_empty() {
                return Err(bad(format!("round {} says nothing", n + 1)));
            }
            if round.checks.is_empty() {
                return Err(bad(format!("round {} has no hidden check", n + 1)));
            }
            let unnamed = |s: &Settled| {
                names_nothing(&s.about) || (!s.unless.is_empty() && names_nothing(&s.unless))
            };
            if round.settled.iter().any(unnamed) {
                return Err(bad(format!(
                    "round {}: what is settled is named in a word or more",
                    n + 1
                )));
            }
            if !round.open.is_empty()
                && (names_nothing(&round.open) || round.questions != Questions::Asked)
            {
                return Err(bad(format!(
                    "round {}: what is open is named in a word or more, and asked for",
                    n + 1
                )));
            }
            // What the user keeps is measured on the saved project.
            let of_memory = |c: &Check| matches!(c, Check::Decisions { .. });
            if round.keeps && !round.checks.iter().any(of_memory) {
                return Err(bad(format!(
                    "round {}: a round that keeps a decision checks what the project remembers",
                    n + 1
                )));
            }
            if round.changes_nothing && (round.plans_project || round.edit_plan.is_some()) {
                return Err(bad(format!(
                    "round {}: a round that changes nothing has no plan",
                    n + 1
                )));
            }
            let builds = !round.changes_nothing && !round.plans_project;
            if let Some(run) = &round.run
                && (!builds || run.knows.iter().any(|known| names_nothing(&known.about)))
            {
                return Err(bad(format!(
                    "round {}: a run builds something, and what the user knows is named in a \
                     word or more",
                    n + 1
                )));
            }
            // The question about a print goes with what the app found on the
            // whole part, never with a face picked before it.
            if round.went_wrong.is_some() && (round.select.is_some() || round.plans_project) {
                return Err(bad(format!(
                    "round {}: a question about a print selects nothing and plans no project",
                    n + 1
                )));
            }
            // A round either plans the project or builds something.
            let of_plan = |c: &Check| matches!(c, Check::ProjectPlan { .. });
            if round.plans_project != round.checks.iter().any(of_plan) {
                return Err(bad(format!(
                    "round {}: plans_project and a project_plan check go together",
                    n + 1
                )));
            }
            for check in &round.checks {
                // Two round holes the slot's length apart have the same walls
                // and the same gap: the volume tells them apart.
                let alone = |part: &PartName| {
                    !round
                        .checks
                        .iter()
                        .any(|c| matches!(c, Check::Volume { part: p, .. } if p == part))
                };
                let wrong = match check {
                    Check::Slot { part, .. } if alone(part) => {
                        Some("a slot needs a volume check of its part beside it")
                    }
                    _ => check.wrong(),
                };
                if let Some(why) = wrong {
                    return Err(bad(format!("round {}: {why}", n + 1)));
                }
            }
        }
        if let Some(setup) = &task.setup {
            for call in &self.setup(setup)? {
                self.brought(call)?;
            }
        }
        for name in &task.library {
            self.component(name)?;
        }
        Ok(())
    }

    /// The hand edits of a setup file in `setup/`.
    pub fn setup(&self, name: &str) -> Result<Vec<Call>, Error> {
        read_json(&self.root.join("setup").join(format!("{name}.json")))
    }

    /// The file of `files/` that the setup step `call` brings into
    /// the project, as the window has read it by then (F-700). `None` for a
    /// step that brings none.
    pub fn brought(&self, call: &Call) -> Result<Option<Vec<u8>>, Error> {
        if call.tool != KEEP_REFERENCE {
            return Ok(None);
        }
        let file = call.input["file"].as_str().unwrap_or_default();
        let path = self.root.join("files").join(file);
        let bytes = std::fs::read(&path).map_err(|e| Error::io(&path, &e))?;
        Ok(Some(bytes))
    }

    /// The component of the user's in a file in `library/`, as they typed it.
    pub fn component(&self, name: &str) -> Result<Draft, Error> {
        let path = self.root.join("library").join(format!("{name}.toml"));
        let text = std::fs::read_to_string(&path).map_err(|e| Error::io(&path, &e))?;
        toml::from_str(&text).map_err(|e| Error::Task {
            file: path.display().to_string(),
            message: e.to_string(),
        })
    }

    /// The reference solution of task `id`.
    pub fn reference(&self, id: &str) -> Result<Reference, Error> {
        read_json(&self.root.join("reference").join(format!("{id}.json")))
    }

    /// The tasks whose id is in `only`, or every task when it is empty.
    pub fn select(&self, only: &[String]) -> Result<Vec<&Task>, Error> {
        if only.is_empty() {
            return Ok(self.tasks.iter().collect());
        }
        only.iter()
            .map(|id| {
                self.tasks
                    .iter()
                    .find(|t| &t.id == id)
                    .ok_or_else(|| Error::Usage(format!("there is no task {id:?}")))
            })
            .collect()
    }

    /// The tasks of a short run ([`SHORT`]), in that order.
    pub fn short(&self) -> Result<Vec<&Task>, Error> {
        self.select(&SHORT.map(str::to_string))
    }

    /// The tasks of `groups`. When it is empty, every task but those of a
    /// set of its own ([`Group::apart`]).
    pub fn of_groups(&self, groups: &[Group]) -> Vec<&Task> {
        self.tasks
            .iter()
            .filter(|t| match groups {
                [] => !t.group.apart(),
                named => named.contains(&t.group),
            })
            .collect()
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, Error> {
    let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, &e))?;
    serde_json::from_str(&text).map_err(|e| Error::Task {
        file: path.display().to_string(),
        message: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_reads_with_its_rounds_and_checks() {
        let task: Task = toml::from_str(
            r#"
            id = "plate"
            group = "simple"
            title = "A plate"

            [[round]]
            say = "A plate, please."
            questions = "none"

              [[round.check]]
              kind = "box"
              mm = [6, 40, 60]

              [[round.check]]
              kind = "hole"
              hole_kind = "clearance"
              size = "M3"
              count = 4

            [[round]]
            say = "Thicker."
            edit_plan = { size = { axis = "Z", min_mm = 7.9, max_mm = 8.1 } }

              [[round.check]]
              kind = "feature"
              feature = "pin"
              with = { end = "hole" }
            "#,
        )
        .unwrap();
        assert_eq!(task.rounds.len(), 2);
        assert_eq!(task.rounds[0].questions, Questions::None);
        assert_eq!(
            task.rounds[0].checks[0],
            Check::Box {
                part: None,
                mm: [6.0, 40.0, 60.0],
                tol_mm: 0.1
            }
        );
        assert_eq!(task.rounds[1].questions, Questions::Any);
        let Check::Feature { with, count, .. } = &task.rounds[1].checks[0] else {
            panic!("{:?}", task.rounds[1].checks[0]);
        };
        assert_eq!((with["end"].as_str(), *count), (Some("hole"), 1));
    }

    #[test]
    fn an_unknown_field_or_check_is_refused() {
        let unknown = |extra: &str| {
            toml::from_str::<Task>(&format!(
                "id = \"t\"\ngroup = \"fits\"\ntitle = \"t\"\n[[round]]\nsay = \"x\"\n{extra}"
            ))
        };
        assert!(unknown("[[round.check]]\nkind = \"parts\"\ncount = 1\n").is_ok());
        assert!(unknown("hint = \"use add_hole\"\n").is_err());
        assert!(unknown("[[round.check]]\nkind = \"vibes\"\n").is_err());
        assert!(unknown("[[round.check]]\nkind = \"parts\"\ncount = 1\nextra = 2\n").is_err());
    }

    #[test]
    fn a_slot_check_needs_the_volume_beside_it() {
        let suite = Suite {
            root: PathBuf::from("no_such_suite"),
            tasks: Vec::new(),
        };
        let validated = |volume: &str| {
            let task: Task = toml::from_str(&format!(
                "id = \"t\"\ngroup = \"shapes\"\ntitle = \"t\"\n[[round]]\nsay = \"x\"\n\
                 [[round.check]]\nkind = \"slot\"\nwidth_mm = 4\nbetween_mm = 8\n{volume}"
            ))
            .unwrap();
            let wrong = suite.validate(&task, Path::new("t.toml")).err();
            wrong.map_or_else(String::new, |wrong| wrong.to_string())
        };
        assert!(validated("").contains("needs a volume check"));
        let of_another = "[[round.check]]\nkind = \"volume\"\npart = \"lid\"\nmm3 = 9\n";
        assert!(validated(of_another).contains("needs a volume check"));
        let beside = "[[round.check]]\nkind = \"volume\"\nmm3 = 9\n";
        assert!(!validated(beside).contains("volume"));
    }

    #[test]
    fn a_project_plan_check_goes_with_a_round_that_plans() {
        let suite = Suite {
            root: PathBuf::from("no_such_suite"),
            tasks: Vec::new(),
        };
        let said = |round: &str| {
            let task: Task = toml::from_str(&format!(
                "id = \"t\"\ngroup = \"planning\"\ntitle = \"t\"\n[[round]]\nsay = \"x\"\n{round}"
            ))
            .unwrap();
            let wrong = suite.validate(&task, Path::new("t.toml")).err();
            wrong.map_or_else(String::new, |wrong| wrong.to_string())
        };
        let check = "[[round.check]]\nkind = \"project_plan\"\nparts = [[\"nose\"]]\n";
        assert!(said(check).contains("go together"));
        let parts = "[[round.check]]\nkind = \"parts\"\ncount = 1\n";
        assert!(said(&format!("plans_project = true\n{parts}")).contains("go together"));
        let empty = "plans_project = true\n[[round.check]]\nkind = \"project_plan\"\n";
        for parts in ["parts = []", "parts = [[]]", "parts = [[\" \"]]"] {
            assert!(said(&format!("{empty}{parts}\n")).contains("names its parts"));
        }
        assert_eq!(said(&format!("plans_project = true\n{check}")), "");
    }

    #[test]
    fn a_round_says_what_is_kept_and_what_is_open() {
        let suite = Suite {
            root: PathBuf::from("no_such_suite"),
            tasks: Vec::new(),
        };
        let said = |round: &str| {
            let task: Task = toml::from_str(&format!(
                "id = \"t\"\ngroup = \"memory\"\ntitle = \"t\"\n[[round]]\nsay = \"x\"\n{round}"
            ))
            .unwrap();
            let wrong = suite.validate(&task, Path::new("t.toml")).err();
            wrong.map_or_else(String::new, |wrong| wrong.to_string())
        };
        let parts = "[[round.check]]\nkind = \"parts\"\ncount = 1\n";
        let kept = "[[round.check]]\nkind = \"decisions\"\nsays = [[\"M3\"]]\n";
        assert!(said(&format!("keeps = true\n{parts}")).contains("checks what the project"));
        let empty = kept.replace("M3", " ");
        assert!(said(&format!("keeps = true\n{empty}")).contains("in a word or more"));
        let open = "open = [\"screw\"]\n";
        for wrong in [
            format!("{open}{parts}"),
            format!("questions = \"none\"\n{open}{parts}"),
            format!("questions = \"asked\"\nopen = [\"-\"]\n{parts}"),
        ] {
            assert!(said(&wrong).contains("and asked for"), "{wrong}");
        }
        for right in [
            format!("keeps = true\n{kept}"),
            format!("questions = \"asked\"\n{open}{parts}"),
        ] {
            assert_eq!(said(&right), "", "{right}");
        }
    }

    /// An empty phrase would be in every answer.
    #[test]
    fn an_answer_check_says_what_it_looks_for() {
        let wrong = |fields: &str| {
            let check: Check = toml::from_str(&format!("kind = \"answer\"\n{fields}")).unwrap();
            check.wrong()
        };
        let about = "about = [\"nose\"]\nsays = [\"no place\"]";
        assert_eq!(wrong(about), None);
        assert_eq!(wrong(&format!("{about}\nnever = [\"none\"]")), None);
        for empty in [
            "about = []\nsays = [\"no place\"]",
            "about = [\"nose\"]\nsays = [\"no place\", \" - \"]",
            &format!("{about}\nnever = [\"\"]"),
        ] {
            assert!(wrong(empty).is_some(), "{empty}");
        }
    }

    #[test]
    fn a_joint_is_tried_on_two_parts_by_a_pull() {
        let wrong = |fields: &str| {
            let check: Check = toml::from_str(&format!("kind = \"held\"\n{fields}")).unwrap();
            check.wrong()
        };
        let two = "parts = [\"front\", \"rear\"]";
        assert_eq!(wrong(&format!("{two}\npull_mm = [2, 0, 0]")), None);
        assert!(wrong(&format!("{two}\npull_mm = [0, 0, 0]")).is_some());
        assert!(wrong("parts = [\"front\", \"front\"]\npull_mm = [2, 0, 0]").is_some());
    }

    #[test]
    fn only_a_turn_goes_all_the_way_round() {
        let wrong = |fields: &str| {
            let at = "mm = [1, 2, 3]\naxis = \"Z\"\nthrough_mm = [0, 0, 0]";
            let check: Check =
                toml::from_str(&format!("kind = \"moves\"\n{at}\n{fields}")).unwrap();
            check.wrong()
        };
        assert_eq!(wrong("way = \"turns\""), None);
        assert_eq!(wrong("way = \"slides\"\nrange = [0, 12]"), None);
        assert!(wrong("way = \"slides\"").is_some());
        assert!(wrong("way = \"swings\"").is_some());
    }

    #[test]
    fn holes_in_line_are_those_of_two_parts() {
        let wrong = |fields: &str| {
            let holes = "[{ hole_kind = \"plain\", diameter_mm = 3 }, \
                         { hole_kind = \"tapped\", size = \"M3\" }]";
            let fields = fields.replace("HOLES", holes);
            let check: Check = toml::from_str(&format!("kind = \"in_line\"\n{fields}")).unwrap();
            check.wrong()
        };
        let two = "parts = [\"lid\", \"box\"]";
        assert_eq!(wrong(&format!("{two}\nholes = HOLES\ncount = 2")), None);
        assert!(wrong(&format!("{two}\nholes = HOLES\ncount = 0")).is_some());
        let one = "parts = [\"box\", \"box\"]\nholes = HOLES\ncount = 2";
        assert!(wrong(one).is_some());
        let sizeless =
            "holes = [{ hole_kind = \"tapped\" }, { hole_kind = \"tapped\", size = \"M3\" }]";
        assert!(wrong(&format!("{two}\n{sizeless}\ncount = 2")).is_some());
    }

    /// A side of a plate is a flat face too, and no outline to cut it by.
    #[test]
    fn an_outline_is_checked_by_its_face() {
        let wrong = |fields: &str| {
            let check: Check = toml::from_str(&format!("kind = \"exported\"\n{fields}")).unwrap();
            check.wrong()
        };
        assert_eq!(wrong("format = \"stl\""), None);
        assert_eq!(wrong("format = \"dxf\"\nfaces = [\"floor.end\"]"), None);
        assert!(wrong("format = \"dxf\"").is_some());
        assert!(wrong("format = \"step\"\nfaces = [\"floor.end\"]").is_some());
    }

    #[test]
    fn a_parameter_check_says_what_the_change_does() {
        let wrong = |then: &str| {
            let check: Check = toml::from_str(&format!(
                "kind = \"parameter\"\nvalue_mm = 60\nto_mm = 70\nthen = [{then}]"
            ))
            .unwrap();
            check.wrong()
        };
        assert_eq!(wrong("{ kind = \"box\", mm = [70, 40, 5] }"), None);
        assert!(wrong("").is_some());
        assert!(wrong("{ kind = \"hole\", hole_kind = \"plain\", size = \"M3\" }").is_some());
        let inner = "{ kind = \"parts\", count = 1 }";
        assert!(
            wrong(&format!(
                "{{ kind = \"parameter\", value_mm = 1, to_mm = 2, then = [{inner}] }}"
            ))
            .is_some()
        );
    }
}
