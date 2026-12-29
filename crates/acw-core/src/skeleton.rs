//! The project's skeleton: named planes, axes, points and spaces the parts
//! are placed against (F-117; architecture, "Skeleton and placed parts").
//!
//! An element's values are expressions of the project's parameters, so the
//! front axle of a car can stand at `wheelbase / 2`. Elements never refer
//! to each other: what two of them share is a parameter. That keeps the
//! skeleton free of loops, and a change of a parameter reaches every
//! element that uses it.
//!
//! A plane keeps the frame Appendix B, section 4.2 gives its base plane:
//! `XY` faces +Z, `XZ` faces −Y and `YZ` faces +X, and `offset` moves it
//! along that way. An axis runs the positive way of X, Y or Z.
//!
//! A space is a box that a component which stands on it has to stay in, such
//! as the room for the battery between two bulkheads (F-407). Parts stand on
//! the middle of its floor.
//!
//! [`Element`] is an element as `skeleton.json` holds it, and [`Frame`] is
//! what it comes to: a point and a direction, in millimetres.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::graph::{BaseAxis, BasePlane, Quantity};
use crate::params::Evaluation;
use crate::units::Dimension;
use crate::why::Why;

/// The schema version of `skeleton.json` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// A point of the project: three lengths.
pub type Point3 = [Quantity; 3];

/// One element of the skeleton, with its values as written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Element {
    /// A plane level with a base plane.
    Plane {
        plane: BasePlane,
        /// How far it is moved along the way it faces.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        offset: Option<Quantity>,
    },
    /// An axis along X, Y or Z.
    Axis {
        axis: BaseAxis,
        /// A point on it.
        through: Point3,
    },
    Point {
        at: Point3,
    },
    /// The room between two corners.
    Space {
        /// The corner with the smallest x, y and z.
        from: Point3,
        /// The one opposite to it.
        to: Point3,
    },
}

/// The room of a space: its least and its greatest corner in the project, in
/// millimetres.
pub type Room = [[f64; 3]; 2];

/// What a [`Frame`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameKind {
    Plane,
    Axis,
    Point,
    Space,
}

/// A plane, an axis or a point as numbers: of the project, in millimetres,
/// for an element, and of a part for the place it is held at.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub kind: FrameKind,
    /// The middle of its floor, for a space.
    pub point: [f64; 3],
    /// The way a plane faces or an axis runs, a unit vector. A point and a
    /// space have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<[f64; 3]>,
    /// How long a space is along X, Y and Z, for whoever draws it. Nothing
    /// else has a size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 3]>,
}

/// The unit vector of a base axis.
pub(crate) fn along(axis: BaseAxis) -> [f64; 3] {
    match axis {
        BaseAxis::X => [1.0, 0.0, 0.0],
        BaseAxis::Y => [0.0, 1.0, 0.0],
        BaseAxis::Z => [0.0, 0.0, 1.0],
    }
}

/// The way a base plane faces (Appendix B, 4.2).
pub(crate) fn facing(plane: BasePlane) -> [f64; 3] {
    match plane {
        BasePlane::Xy => [0.0, 0.0, 1.0],
        BasePlane::Xz => [0.0, -1.0, 0.0],
        BasePlane::Yz => [1.0, 0.0, 0.0],
    }
}

/// The axes of a base plane's own frame, the first, the second and the way
/// it faces (Appendix B, 4.2).
pub(crate) fn axes(plane: BasePlane) -> [[f64; 3]; 3] {
    let (x, y) = match plane {
        BasePlane::Xy => (BaseAxis::X, BaseAxis::Y),
        BasePlane::Xz => (BaseAxis::X, BaseAxis::Z),
        BasePlane::Yz => (BaseAxis::Y, BaseAxis::Z),
    };
    [along(x), along(y), facing(plane)]
}

impl Element {
    /// The element's word in messages: `plane`, `axis`, `point` or `space`.
    pub fn kind(&self) -> FrameKind {
        match self {
            Self::Plane { .. } => FrameKind::Plane,
            Self::Axis { .. } => FrameKind::Axis,
            Self::Point { .. } => FrameKind::Point,
            Self::Space { .. } => FrameKind::Space,
        }
    }

    /// Whether it is a line or a point, which has a place of its own.
    pub fn is_axis_or_point(&self) -> bool {
        matches!(self, Self::Axis { .. } | Self::Point { .. })
    }

    /// The room of a space as numbers; None for every other element.
    pub fn room(&self, name: &str, values: &Evaluation) -> Result<Option<Room>, Error> {
        let Self::Space { from, to } = self else {
            return Ok(None);
        };
        let from = numbers(name, "from", from, values)?;
        let to = numbers(name, "to", to, values)?;
        if let Some(axis) = (0..3).find(|&axis| to[axis] <= from[axis]) {
            return Err(Error::Skeleton {
                name: name.to_string(),
                field: format!("to[{axis}]"),
                message: format!(
                    "a space runs from its smallest corner to its largest, and {} mm is not above \
                     {} mm along {}",
                    to[axis],
                    from[axis],
                    ["X", "Y", "Z"][axis]
                ),
                why: None,
            });
        }
        Ok(Some([from, to]))
    }

    /// Every expression of the element, with the field it stands in.
    pub fn quantities(&self) -> Vec<(String, &str)> {
        match self {
            Self::Plane { offset, .. } => offset
                .iter()
                .map(|offset| ("offset".to_string(), offset.as_str()))
                .collect(),
            Self::Axis { through, .. } => point_fields("through", through),
            Self::Point { at } => point_fields("at", at),
            Self::Space { from, to } => {
                let mut all = point_fields("from", from);
                all.extend(point_fields("to", to));
                all
            }
        }
    }

    /// The same expressions, to be written anew, as when a parameter gets
    /// another name.
    pub fn quantities_mut(&mut self) -> Vec<&mut Quantity> {
        match self {
            Self::Plane { offset, .. } => offset.iter_mut().collect(),
            Self::Axis { through: point, .. } | Self::Point { at: point } => {
                point.iter_mut().collect()
            }
            Self::Space { from, to } => from.iter_mut().chain(to).collect(),
        }
    }

    /// The element as numbers. `name` is what the error calls it.
    pub fn resolve(&self, name: &str, values: &Evaluation) -> Result<Frame, Error> {
        Ok(match self {
            Self::Plane { plane, offset } => {
                let away = match offset {
                    Some(offset) => length(name, "offset".into(), offset, values)?,
                    None => 0.0,
                };
                let facing = facing(*plane);
                Frame {
                    kind: FrameKind::Plane,
                    // Adding zero turns a negative zero into a plain one.
                    point: facing.map(|c| c * away + 0.0),
                    direction: Some(facing),
                    size: None,
                }
            }
            Self::Axis { axis, through } => Frame {
                kind: FrameKind::Axis,
                point: numbers(name, "through", through, values)?,
                direction: Some(along(*axis)),
                size: None,
            },
            Self::Point { at } => Frame {
                kind: FrameKind::Point,
                point: numbers(name, "at", at, values)?,
                direction: None,
                size: None,
            },
            Self::Space { .. } => {
                let [from, to] = self.room(name, values)?.unwrap_or_default();
                Frame {
                    kind: FrameKind::Space,
                    point: [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0, from[2]],
                    direction: None,
                    size: Some(std::array::from_fn(|i| to[i] - from[i])),
                }
            }
        })
    }
}

/// The length `source`, which the element `name` holds as `field`.
fn length(name: &str, field: String, source: &str, values: &Evaluation) -> Result<f64, Error> {
    values
        .resolve(source, Dimension::LENGTH)
        .map_err(|err| Error::Skeleton {
            name: name.to_string(),
            field,
            message: err.to_string(),
            why: Why::of(&err).map(Box::new),
        })
}

fn numbers(name: &str, field: &str, at: &Point3, values: &Evaluation) -> Result<[f64; 3], Error> {
    let mut out = [0.0; 3];
    for (slot, (field, source)) in out.iter_mut().zip(point_fields(field, at)) {
        *slot = length(name, field, source, values)?;
    }
    Ok(out)
}

/// The coordinates of a point, each with its field, such as `through[1]`.
pub(crate) fn point_fields<'q>(field: &str, point: &'q Point3) -> Vec<(String, &'q str)> {
    point
        .iter()
        .enumerate()
        .map(|(i, quantity)| (format!("{field}[{i}]"), quantity.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::params::ParameterSet;
    use serde_json::{Value, json};

    fn values() -> Arc<Evaluation> {
        let mut params = ParameterSet::default();
        params.set("wheelbase", "430 mm").unwrap();
        params.set("axle_h", "30 mm").unwrap();
        params.set("lean", "3 deg").unwrap();
        params.set("broken", "nothing * 2").unwrap();
        params.evaluate()
    }

    fn element(value: Value) -> Element {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn each_kind_resolves_to_a_point_and_a_direction() {
        for (written, point, direction) in [
            (
                json!({"kind": "plane", "plane": "XY"}),
                [0.0, 0.0, 0.0],
                Some([0.0, 0.0, 1.0]),
            ),
            (
                json!({"kind": "plane", "plane": "XZ", "offset": "10 mm"}),
                [0.0, -10.0, 0.0],
                Some([0.0, -1.0, 0.0]),
            ),
            (
                json!({"kind": "plane", "plane": "YZ", "offset": "wheelbase / 2"}),
                [215.0, 0.0, 0.0],
                Some([1.0, 0.0, 0.0]),
            ),
            (
                json!({"kind": "axis", "axis": "Y", "through": ["-wheelbase / 2", "0 mm", "axle_h"]}),
                [-215.0, 0.0, 30.0],
                Some([0.0, 1.0, 0.0]),
            ),
            (
                json!({"kind": "point", "at": ["1 mm", "2 mm", "axle_h"]}),
                [1.0, 2.0, 30.0],
                None,
            ),
            // Things stand on the middle of a space's floor.
            (
                json!({"kind": "space", "from": ["-70 mm", "-20 mm", "axle_h"],
                       "to": ["wheelbase / 10", "30 mm", "axle_h + 25 mm"]}),
                [-13.5, 5.0, 30.0],
                None,
            ),
        ] {
            let element = element(written.clone());
            let frame = element.resolve("e", &values()).unwrap();
            assert_eq!(frame.point, point, "{written}");
            assert_eq!(frame.direction, direction, "{written}");
            assert_eq!(frame.kind, element.kind(), "{written}");
            // The file gets back what was written.
            assert_eq!(serde_json::to_value(&element).unwrap(), written);
        }
    }

    #[test]
    fn a_space_has_a_room_and_nothing_else_does() {
        let space = element(
            json!({"kind": "space", "from": ["-70 mm", "0 mm", "axle_h"],
                                   "to": ["70 mm", "50 mm", "2 * axle_h"]}),
        );
        let room = space.room("bay", &values()).unwrap();
        assert_eq!(room, Some([[-70.0, 0.0, 30.0], [70.0, 50.0, 60.0]]));
        let plane = element(json!({"kind": "plane", "plane": "XY"}));
        assert_eq!(plane.room("deck", &values()).unwrap(), None);
    }

    #[test]
    fn a_plane_that_is_not_moved_has_no_negative_zeros() {
        let plane = element(json!({"kind": "plane", "plane": "XZ"}));
        let frame = plane.resolve("e", &values()).unwrap();
        assert!(frame.point.iter().all(|c| c.is_sign_positive()));
    }

    #[test]
    fn an_error_names_the_element_and_the_field() {
        for (written, field, says) in [
            (
                json!({"kind": "plane", "plane": "XY", "offset": "track"}),
                "offset",
                "no parameter named \"track\"",
            ),
            (
                json!({"kind": "axis", "axis": "X", "through": ["0 mm", "lean", "0 mm"]}),
                "through[1]",
                "needs",
            ),
            (
                json!({"kind": "point", "at": ["0 mm", "0 mm", "broken"]}),
                "at[2]",
                "which has an error",
            ),
            (
                json!({"kind": "point", "at": ["0 mm", "0 mm", "12"]}),
                "at[2]",
                "needs",
            ),
            (
                json!({"kind": "space", "from": ["0 mm", "0 mm", "0 mm"],
                       "to": ["10 mm", "-5 mm", "10 mm"]}),
                "to[1]",
                "-5 mm is not above 0 mm along Y",
            ),
        ] {
            let err = element(written).resolve("deck", &values()).unwrap_err();
            let Error::Skeleton {
                name,
                field: at,
                message,
                ..
            } = &err
            else {
                panic!("{err:?}");
            };
            assert_eq!((name.as_str(), at.as_str()), ("deck", field));
            assert!(message.contains(says), "{message}");
        }
    }

    #[test]
    fn a_file_with_a_field_this_app_does_not_know_is_refused() {
        for written in [
            json!({"kind": "plane", "plane": "XY", "tilt": "3 deg"}),
            json!({"kind": "axis", "axis": "Y"}),
            json!({"kind": "curve"}),
            json!({"plane": "XY"}),
        ] {
            assert!(
                serde_json::from_value::<Element>(written.clone()).is_err(),
                "{written}"
            );
        }
    }
}
