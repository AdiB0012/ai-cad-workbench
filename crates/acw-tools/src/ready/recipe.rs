//! The ready-made parts' files: what each asks and the calls that make it.
//!
//! A file is data, not code. It holds a short form (`fields`), the sizes
//! worked out from it (`sizes`) and the tool calls of the part in their
//! order (`steps`), as the user or the assistant would make them. So a new
//! ready-made part is a new file, and what it makes is an ordinary part.
//!
//! Text in braces stands for something else ([`crate::ready::fill`]):
//!
//! - `{part}` is the new part's id, `{name}` what it is called.
//! - `{wall}`, a field or a size, is the parameter that holds it. A field
//!   that takes one of a few words, such as `{screw}`, is that word.
//! - `{motor.length}` is a size of what the field `motor` names: a component
//!   of the library, a bearing, a thread, a part or a steering of the project.
//! - `{fit.loose}` is the clearance on each side of that fit, from the
//!   part's fit table (AD-04).
//!
//! A value that starts with `=` is an expression (F-102). `{ en, de }` is a
//! text in the two languages of the window.

use std::collections::BTreeMap;

use acw_core::Dimension;
use serde::Deserialize;
use serde_json::Value;

/// The version of the layout this build reads.
const SCHEMA_VERSION: u32 = 1;

/// A text in the languages of the window. A file may write one text for both:
/// `"Motor"` in place of `{ en = "Motor", de = "Motor" }`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(from = "Written")]
pub struct Words {
    pub en: String,
    pub de: String,
}

/// [`Words`] as a file writes them.
#[derive(Deserialize)]
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "a text takes a string, or one string each for en and de"
)]
enum Written {
    Both(String),
    Each { en: String, de: String },
}

impl From<Written> for Words {
    fn from(written: Written) -> Self {
        match written {
            Written::Both(text) => Self {
                en: text.clone(),
                de: text,
            },
            Written::Each { en, de } => Self { en, de },
        }
    }
}

/// One ready-made part.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    schema_version: u32,
    /// Lowercase words joined by `_`: also the id its part gets first.
    pub id: String,
    /// What it is, for the assistant's list.
    pub about: String,
    /// Whose design it is. Every one is the app's own.
    pub design: String,
    pub fields: Vec<Field>,
    #[serde(default)]
    pub sizes: Vec<Size>,
    pub steps: Vec<Step>,
}

/// One question of the form. The answer to a length, an angle or a count
/// becomes a parameter of the project, named after the part and the field.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub id: String,
    pub ask: Ask,
    /// Where the value comes from when something else has it already, such
    /// as `{motor.boss}`. The form then shows it and does not ask.
    #[serde(default)]
    pub given: Option<String>,
    /// Nothing in the app knows this size, and it has to be right: the user
    /// measures the real thing. The form starts with a likely one.
    #[serde(default)]
    pub measure: bool,
    /// The least a length can be once what it names is known, such as the
    /// component that has to go in. Its own least holds beside it.
    #[serde(default)]
    pub at_least: Option<String>,
    /// When the field counts at all ([`crate::ready::fill::Form::holds`]).
    #[serde(default)]
    pub when: Option<String>,
    /// When nothing of the part goes by it, a condition as `when` is: the
    /// form does not ask, and sizes that name it go by what it starts with.
    #[serde(default)]
    pub spare: Option<String>,
    /// What it is: the reason its parameter keeps.
    pub why: Words,
}

/// What a field takes.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Ask {
    /// A component of the library, of one of these categories. `sizes` are
    /// those it must have, each with the least and the most mm the part is
    /// made for. An optional one starts with none.
    Component {
        of: Vec<String>,
        sizes: BTreeMap<String, [f64; 2]>,
        #[serde(default)]
        default: Option<String>,
    },
    /// A part of the project that was made from this ready-made part, or
    /// none. `sizes` are its parameters that have to lie between a least and
    /// a most mm.
    Part {
        made_from: String,
        sizes: BTreeMap<String, [f64; 2]>,
    },
    /// A steering of the project, or none (F-412). `angles` are those of its
    /// wheels and king pins that have to lie between a least and a most
    /// number of degrees.
    Steering { angles: BTreeMap<String, [f64; 2]> },
    /// One of a few words, such as a thread or a bearing.
    Choice { any: Vec<String>, default: String },
    /// A length in mm.
    Length {
        min: Bound,
        max: Bound,
        default: Bound,
        step: f64,
    },
    /// An angle in degrees.
    Angle {
        min: Bound,
        max: Bound,
        default: Bound,
        step: f64,
    },
    /// A whole number.
    Count { min: u32, max: u32, default: u32 },
}

/// A bound of a length or an angle: a number of mm or degrees, or an
/// expression over the fields before it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Bound {
    Number(f64),
    Expr(String),
}

/// A size the part is built with that the form does not ask for. It is a
/// parameter too, so the user can change it afterwards.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub id: String,
    pub value: String,
    #[serde(default)]
    pub when: Option<String>,
    pub why: Words,
}

/// One tool call.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub tool: String,
    #[serde(default)]
    pub when: Option<String>,
    pub input: Value,
}

impl Recipe {
    /// Reads the file `label`.
    pub fn parse(label: &str, text: &str) -> Result<Self, String> {
        let recipe: Self = toml::from_str(text).map_err(|e| format!("{label}: {e}"))?;
        if recipe.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "{label}: layout {} is not {SCHEMA_VERSION}",
                recipe.schema_version
            ));
        }
        Ok(recipe)
    }

    /// The parameters every part made from this gets, without the part's
    /// name in front.
    pub fn parameters(&self) -> impl Iterator<Item = &str> {
        let asked = self
            .fields
            .iter()
            .filter(|field| field.is_parameter() && field.when.is_none())
            .map(|field| field.id.as_str());
        let sizes = self.sizes.iter().filter(|size| size.when.is_none());
        asked.chain(sizes.map(|size| size.id.as_str()))
    }
}

impl Field {
    /// What a length or an angle is, and how far one step of it goes.
    pub fn quantity(&self) -> Option<(Dimension, f64)> {
        match self.ask {
            Ask::Length { step, .. } => Some((Dimension::LENGTH, step)),
            Ask::Angle { step, .. } => Some((Dimension::ANGLE, step)),
            _ => None,
        }
    }

    /// Whether the answer is kept as a parameter.
    pub fn is_parameter(&self) -> bool {
        self.quantity().is_some() || matches!(self.ask, Ask::Count { .. })
    }
}
