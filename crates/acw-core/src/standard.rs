//! Standard parts in a feature graph (F-401; Appendix B, 4.3): from a kind,
//! a style and a size's name to the numbers the geometry worker builds, and
//! the faces each part has.
//!
//! The numbers come from the rules engine's tables ([`acw_rules::standard`]),
//! never from a model and never from the worker (AD-04). They are the
//! part's nominal size.

use acw_rules::standard::{Head, NutStyle, builtin};
use serde_json::{Map, Value, json};

use crate::graph::{StandardKind, StandardStyle};
use crate::names::Role;

/// How far a screw's length may lie from one that is sold and still be it:
/// an expression carries rounding noise (NF-21).
const LENGTH_EPS_MM: f64 = 1e-6;

/// Why a standard part is refused, and at which of its fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub field: &'static str,
    pub message: String,
}

fn refused(field: &'static str, message: impl Into<String>) -> Refused {
    Refused {
        field,
        message: message.into(),
    }
}

/// The name of `kind` in a graph and in tool inputs.
pub fn kind_name(kind: StandardKind) -> &'static str {
    match kind {
        StandardKind::Screw => "screw",
        StandardKind::Nut => "nut",
        StandardKind::HeatInsert => "heat_insert",
        StandardKind::Bearing => "bearing",
        StandardKind::Shaft => "shaft",
    }
}

/// `kind` as a sentence names it, with its article.
fn a_kind(kind: StandardKind) -> &'static str {
    match kind {
        StandardKind::Screw => "a screw",
        StandardKind::Nut => "a nut",
        StandardKind::HeatInsert => "a heat insert",
        StandardKind::Bearing => "a bearing",
        StandardKind::Shaft => "a shaft",
    }
}

/// Whether the part's length is a choice. Every other kind has the one its
/// size gives.
fn takes_length(kind: StandardKind) -> bool {
    matches!(kind, StandardKind::Screw | StandardKind::Shaft)
}

/// Which screw or nut a style is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Screw(Head),
    Nut(NutStyle),
    /// The kind comes in one shape.
    Only,
}

fn shape(kind: StandardKind, style: Option<StandardStyle>) -> Result<Shape, Refused> {
    let wrong = |takes: &str| Err(refused("style", format!("{} {takes}", a_kind(kind))));
    match (kind, style) {
        (StandardKind::Screw, None | Some(StandardStyle::SocketHead)) => {
            Ok(Shape::Screw(Head::SocketHead))
        }
        (StandardKind::Screw, Some(StandardStyle::ButtonHead)) => {
            Ok(Shape::Screw(Head::ButtonHead))
        }
        (StandardKind::Screw, Some(StandardStyle::Countersunk)) => {
            Ok(Shape::Screw(Head::Countersunk))
        }
        (StandardKind::Screw, Some(_)) => {
            wrong("has the style socket_head, button_head or countersunk")
        }
        (StandardKind::Nut, None | Some(StandardStyle::Hex)) => Ok(Shape::Nut(NutStyle::Hex)),
        (StandardKind::Nut, Some(StandardStyle::Thin)) => Ok(Shape::Nut(NutStyle::Thin)),
        (StandardKind::Nut, Some(_)) => wrong("has the style hex or thin"),
        (_, None) => Ok(Shape::Only),
        (_, Some(_)) => wrong("comes in one style; leave style out"),
    }
}

/// A size as the tables hold it.
#[derive(Debug, Clone, PartialEq)]
pub struct Size {
    /// The name the tables give it: `M3x5.7` for a heat insert asked for as
    /// `M3`.
    pub name: String,
    /// The standard its numbers come from, such as `ISO 4762`, or a heat
    /// insert's maker. A bearing goes by its number and a shaft by its
    /// diameter.
    pub standard: Option<String>,
    /// The shape the worker builds a screw in.
    head: Option<Head>,
    /// The nominal dimensions, each under `<name>_mm`, but a length the
    /// feature chooses.
    nominal: Map<String, Value>,
    /// The lengths a screw is sold in, shortest first.
    lengths_mm: Vec<f64>,
    kind: StandardKind,
}

/// The size `name` of `kind` in `style`. A name the tables lack is refused
/// with the names there are.
pub fn size(kind: StandardKind, style: Option<StandardStyle>, name: &str) -> Result<Size, Refused> {
    let shape = shape(kind, style)?;
    let at_size = |err: acw_rules::Error| refused("size", err.to_string());
    let tables = builtin().map_err(at_size)?;
    let mut lengths_mm = Vec::new();
    let mut head = None;
    let (name, standard, nominal) = match (kind, shape) {
        (_, Shape::Screw(h)) => {
            let (name, screw) = tables.screw(h, name).map_err(at_size)?;
            let (_, thread) = tables.thread(name).map_err(at_size)?;
            lengths_mm.clone_from(&screw.lengths_mm);
            head = Some(h);
            let nominal = json!({
                "d_mm": thread.d_mm, "head_d_mm": screw.head_d_mm, "head_h_mm": screw.head_h_mm,
                "hex_mm": screw.hex_mm, "hex_depth_mm": screw.hex_depth_mm,
            });
            (name.to_owned(), tables.screw_standard(h), nominal)
        }
        (_, Shape::Nut(style)) => {
            let (name, nut) = tables.nut(style, name).map_err(at_size)?;
            let (_, thread) = tables.thread(name).map_err(at_size)?;
            let nominal = json!({
                "d_mm": thread.d_mm, "flats_mm": nut.flats_mm, "height_mm": nut.height_mm,
            });
            (name.to_owned(), tables.nut_standard(style), nominal)
        }
        (StandardKind::HeatInsert, _) => {
            let (name, insert) = tables.insert(name).map_err(at_size)?;
            let (_, thread) = tables.thread(&insert.thread).map_err(at_size)?;
            let nominal = json!({
                "d_mm": thread.d_mm, "outer_d_mm": insert.outer_d_mm,
                "length_mm": insert.length_mm,
            });
            (name.to_owned(), Some(tables.insert_maker()), nominal)
        }
        (StandardKind::Bearing, _) => {
            let (name, bearing) = tables.bearing(name).map_err(at_size)?;
            let nominal = json!({
                "bore_d_mm": bearing.bore_d_mm, "outer_d_mm": bearing.outer_d_mm,
                "width_mm": bearing.width_mm, "chamfer_mm": bearing.chamfer_mm,
            });
            (name.to_owned(), None, nominal)
        }
        _ => {
            let d_mm = tables.shaft(name).map_err(at_size)?;
            (d_mm.to_string(), None, json!({ "d_mm": d_mm }))
        }
    };
    let Value::Object(nominal) = nominal else {
        return Err(refused("size", "its dimensions are not an object"));
    };
    Ok(Size {
        name,
        standard: standard.map(str::to_owned),
        head,
        nominal,
        lengths_mm,
        kind,
    })
}

impl Size {
    /// Every nominal dimension of the part, with `length_mm` where the
    /// feature chooses it. A screw comes in the lengths it is sold in; a
    /// shaft is cut to any length above zero.
    pub fn nominal(&self, length_mm: Option<f64>) -> Result<Map<String, Value>, Refused> {
        let mut nominal = self.nominal.clone();
        let length = match (takes_length(self.kind), length_mm) {
            (false, None) => return Ok(nominal),
            (false, Some(_)) => {
                return Err(refused(
                    "length",
                    format!(
                        "{} has the length its size gives; leave length out",
                        a_kind(self.kind)
                    ),
                ));
            }
            (true, None) => {
                return Err(refused(
                    "length",
                    format!("{} needs a length", a_kind(self.kind)),
                ));
            }
            (true, Some(length)) if self.kind == StandardKind::Shaft => length,
            (true, Some(length)) => {
                let sold = self
                    .lengths_mm
                    .iter()
                    .find(|l| (**l - length).abs() <= LENGTH_EPS_MM);
                *sold.ok_or_else(|| {
                    let known: Vec<String> = self.lengths_mm.iter().map(f64::to_string).collect();
                    refused(
                        "length",
                        format!(
                            "no {} {} screw is sold {length} mm long; the lengths are {} mm",
                            self.name,
                            self.head.unwrap_or(Head::SocketHead).name(),
                            known.join(", ")
                        ),
                    )
                })?
            }
        };
        nominal.insert("length_mm".into(), json!(length));
        Ok(nominal)
    }

    /// The name of the head the worker builds; a screw has one.
    pub fn head(&self) -> Option<&'static str> {
        self.head.map(Head::name)
    }
}

/// The faces a part of `kind` in `style` has (Appendix B, 4.3). A style the
/// kind does not have gives none: the size refuses it.
pub fn roles(kind: StandardKind, style: Option<StandardStyle>) -> &'static [Role] {
    match (kind, style) {
        // A countersunk head bears on its cone, so it has no flat under it.
        (StandardKind::Screw, Some(StandardStyle::Countersunk)) => &[
            Role::Top,
            Role::Socket,
            Role::Head,
            Role::Shank,
            Role::Bottom,
        ],
        (StandardKind::Screw, _) => &[
            Role::Top,
            Role::Socket,
            Role::Head,
            Role::Under,
            Role::Shank,
            Role::Bottom,
        ],
        (StandardKind::Nut, _) => &[Role::Top, Role::Bottom, Role::Flats, Role::Bore],
        (StandardKind::HeatInsert, _) => &[Role::Top, Role::Bottom, Role::Outer, Role::Bore],
        (StandardKind::Bearing, _) => &[
            Role::Top,
            Role::Bottom,
            Role::Outer,
            Role::Bore,
            Role::Chamfer,
        ],
        (StandardKind::Shaft, _) => &[Role::Top, Role::Bottom, Role::Outer],
    }
}

/// What the names of a part of `kind` in `style` are, for an error.
pub fn names(kind: StandardKind, style: Option<StandardStyle>) -> String {
    let words: Vec<String> = roles(kind, style)
        .iter()
        .map(|role| format!(".{}", role.word()))
        .collect();
    format!("{} makes [<point id>] {}", a_kind(kind), words.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(result: Result<Size, Refused>) -> (&'static str, String) {
        let err = result.unwrap_err();
        (err.field, err.message)
    }

    #[test]
    fn a_size_brings_the_tables_numbers_and_its_standard() {
        let screw = size(StandardKind::Screw, None, "m3").unwrap();
        assert_eq!(screw.name, "M3");
        assert_eq!(screw.standard.as_deref(), Some("ISO 4762"));
        assert_eq!(screw.head(), Some("socket_head"));
        assert_eq!(
            Value::Object(screw.nominal(Some(10.0)).unwrap()),
            json!({ "d_mm": 3.0, "head_d_mm": 5.5, "head_h_mm": 3.0, "hex_mm": 2.5,
                    "hex_depth_mm": 1.3, "length_mm": 10.0 })
        );
        let nut = size(StandardKind::Nut, Some(StandardStyle::Thin), "M3").unwrap();
        assert_eq!(nut.standard.as_deref(), Some("ISO 4035"));
        assert_eq!(nut.head(), None);
        let insert = size(StandardKind::HeatInsert, None, "M3").unwrap();
        assert_eq!(insert.name, "M3x5.7");
        assert_eq!(insert.standard.as_deref(), Some("CNC Kitchen"));
        let bearing = size(StandardKind::Bearing, None, "608ZZ").unwrap();
        assert_eq!((bearing.name.as_str(), &bearing.standard), ("608", &None));
        assert_eq!(
            Value::Object(bearing.nominal(None).unwrap()),
            json!({ "bore_d_mm": 8.0, "outer_d_mm": 22.0, "width_mm": 7.0, "chamfer_mm": 0.3 })
        );
        let shaft = size(StandardKind::Shaft, None, "8.0").unwrap();
        assert_eq!(shaft.name, "8");
        assert_eq!(
            Value::Object(shaft.nominal(Some(41.5)).unwrap()),
            json!({ "d_mm": 8.0, "length_mm": 41.5 })
        );
    }

    #[test]
    fn a_style_belongs_to_its_kind() {
        for (kind, style, says) in [
            (StandardKind::Screw, StandardStyle::Hex, "countersunk"),
            (StandardKind::Nut, StandardStyle::ButtonHead, "hex or thin"),
            (StandardKind::Bearing, StandardStyle::Thin, "one style"),
        ] {
            let (field, message) = at(size(kind, Some(style), "M3"));
            assert_eq!(field, "style");
            assert!(message.contains(says), "{message}");
        }
    }

    #[test]
    fn a_size_or_length_the_tables_lack_lists_what_there_is() {
        let (field, message) = at(size(StandardKind::Nut, None, "M7"));
        assert_eq!(field, "size");
        assert!(
            message.contains("M2") && message.contains("M8"),
            "{message}"
        );

        let screw = size(StandardKind::Screw, None, "M3").unwrap();
        let err = screw.nominal(Some(11.0)).unwrap_err();
        assert_eq!(err.field, "length");
        assert!(err.message.contains("10, 12"), "{}", err.message);
        // Rounding noise of an expression is not another length.
        assert_eq!(
            screw.nominal(Some(0.1 + 0.2 + 9.7)).unwrap()["length_mm"],
            json!(10.0)
        );
    }

    #[test]
    fn only_a_screw_and_a_shaft_take_a_length() {
        for (kind, name) in [
            (StandardKind::Nut, "M3"),
            (StandardKind::HeatInsert, "M3"),
            (StandardKind::Bearing, "608"),
        ] {
            let size = size(kind, None, name).unwrap();
            assert!(size.nominal(None).is_ok());
            assert_eq!(size.nominal(Some(5.0)).unwrap_err().field, "length");
        }
        for (kind, name) in [(StandardKind::Screw, "M3"), (StandardKind::Shaft, "8")] {
            let size = size(kind, None, name).unwrap();
            let err = size.nominal(None).unwrap_err();
            assert!(err.message.contains("needs a length"), "{}", err.message);
        }
    }

    #[test]
    fn every_kind_names_the_faces_it_has() {
        assert_eq!(
            names(StandardKind::Bearing, None),
            "a bearing makes [<point id>] .top, .bottom, .outer, .bore, .chamfer"
        );
        let countersunk = roles(StandardKind::Screw, Some(StandardStyle::Countersunk));
        assert!(!countersunk.contains(&Role::Under));
        assert!(roles(StandardKind::Screw, None).contains(&Role::Under));
    }
}
