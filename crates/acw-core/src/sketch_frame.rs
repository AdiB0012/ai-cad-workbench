//! Where a sketch on a base plane lies in its part (F-101; Appendix B, 4.2).
//!
//! A base plane may stand off the part's origin, and then turn about a line in
//! it, as a door does on its hinge: a section of a bent tube, or of a handle.
//! The core works out the turned plane, so nobody works out a sine by hand
//! (AD-04), and every computer gets the same numbers (NF-09).
//!
//! The same goes for the flat ends of an extrusion ([`Drawn::face`]): they lie
//! on the plane of its sketch, or as far off it as the extrusion is long. So
//! the core knows where a motor lies that is screwed to one before anything
//! is built. Where any other face lies, only the kernel knows.

use serde::Deserialize;
use serde_json::Value;

use crate::assembly::{Pose, about, dot, times};
use crate::graph::{BaseAxis, BasePlane, Direction, Operation, SketchOn, SketchPlane};
use crate::mirrored::IMAGE;
use crate::motion::cross;
use crate::params::Evaluation;
use crate::skeleton;
use crate::units::Dimension;

/// A sketch's origin and axes in the part, in mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SketchFrame {
    pub origin: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
    /// The way the plane faces: the first axis crossed with the second.
    pub normal: [f64; 3],
}

/// The two axes that lie in a base plane, in the order of its frame.
pub fn in_plane(plane: BasePlane) -> [BaseAxis; 2] {
    match plane {
        BasePlane::Xy => [BaseAxis::X, BaseAxis::Y],
        BasePlane::Xz => [BaseAxis::X, BaseAxis::Z],
        BasePlane::Yz => [BaseAxis::Y, BaseAxis::Z],
    }
}

impl SketchFrame {
    /// A base plane, `offset` mm along its normal.
    pub fn base(plane: BasePlane, offset: f64) -> Self {
        let [x, y, normal] = skeleton::axes(plane);
        Self {
            origin: normal.map(|c| c * offset + 0.0),
            x,
            y,
            normal,
        }
    }

    /// The base plane `plane` at `offset`, turned by `degrees` about the line
    /// along `axis` that crosses the other axis in the plane at `hinge`. The
    /// turn is right-handed about `axis`. `None` when `axis` is square to the
    /// plane.
    pub fn tilted(
        plane: BasePlane,
        offset: f64,
        axis: BaseAxis,
        degrees: f64,
        hinge: f64,
    ) -> Option<Self> {
        let flat = Self::base(plane, offset);
        let other = match in_plane(plane) {
            [first, _] if first == axis => flat.y,
            [_, second] if second == axis => flat.x,
            _ => return None,
        };
        let turn = about(axis as usize, degrees);
        let to = |digits: f64| move |c: f64| (c * digits).round() / digits + 0.0;
        let turned = |way| times(&turn, way).map(to(1e12));
        // The origin goes round the hinge with everything else.
        let back = times(&turn, other);
        let origin =
            std::array::from_fn(|i| flat.origin[i] + hinge * (other[i] - back[i])).map(to(1e9));
        Some(Self {
            origin,
            x: turned(flat.x),
            y: turned(flat.y),
            normal: turned(flat.normal),
        })
    }

    /// Where a sketch lies on `on`, with these `values` of the parameters.
    /// `None` on a face, which only the kernel knows, and where a number does
    /// not come out.
    pub fn of(on: &SketchOn, values: &Evaluation) -> Option<Self> {
        let SketchOn::Base(SketchPlane {
            plane,
            offset,
            tilt,
        }) = on
        else {
            return None;
        };
        let length = |source: &Option<String>| match source {
            Some(source) => values.resolve(source, Dimension::LENGTH).ok(),
            None => Some(0.0),
        };
        let offset = length(offset)?;
        let Some(tilt) = tilt else {
            return Some(Self::base(*plane, offset));
        };
        let degrees = values.resolve(&tilt.angle, Dimension::ANGLE).ok()?;
        Self::tilted(*plane, offset, tilt.about, degrees, length(&tilt.hinge)?)
    }

    /// Where something lies in the part that lies as it is modeled in this
    /// frame: with its X and Y along the two axes.
    pub(crate) fn pose(&self) -> Pose {
        let axes = [self.x, self.y, self.normal];
        Pose {
            rotation: std::array::from_fn(|i| axes.map(|axis| axis[i])),
            move_mm: self.origin,
        }
    }

    /// The frame of a flat face that looks out along `normal`, a unit vector,
    /// and has `on` in its plane (Appendix B, 4.2): its origin is the point
    /// of the plane that is nearest to the part's, and its first axis the
    /// part's X, or Y where the face looks along X.
    fn on_face(normal: [f64; 3], on: [f64; 3]) -> Self {
        let level = |way: [f64; 3]| {
            let along = dot(way, normal);
            let level: [f64; 3] = std::array::from_fn(|i| way[i] - along * normal[i]);
            (level, dot(level, level).sqrt())
        };
        let (x, long) = match level([1.0, 0.0, 0.0]) {
            (_, long) if long < 1e-9 => level([0.0, 1.0, 0.0]),
            x => x,
        };
        let x = x.map(|c| c / long + 0.0);
        let away = dot(on, normal);
        Self {
            origin: normal.map(|c| c * away + 0.0),
            x,
            y: cross(normal, x).map(|c| c + 0.0),
            normal,
        }
    }

    /// A point of the sketch in the part.
    pub fn point(&self, [a, b]: [f64; 2]) -> [f64; 3] {
        std::array::from_fn(|i| self.origin[i] + a * self.x[i] + b * self.y[i])
    }
}

/// The features of a part as they are written down, for what can be told of
/// their faces without a rebuild.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Drawn<'s> {
    features: &'s [Value],
    /// The part's other names for its faces (Appendix B, 5.1).
    aliases: Option<&'s Value>,
    values: &'s Evaluation,
}

impl<'s> Drawn<'s> {
    /// Those of the feature graph `graph`. Where the whole part was mirrored,
    /// every face from before that lies elsewhere now, so it is left out.
    pub fn new(graph: &'s Value, values: &'s Evaluation) -> Self {
        let features = graph.get("features").and_then(Value::as_array);
        let features = features.map_or(&[][..], Vec::as_slice);
        let image = features.iter().rposition(|one| one["type"] == IMAGE);
        Self {
            features: &features[image.map_or(0, |at| at + 1)..],
            aliases: graph.get("aliases"),
            values,
        }
    }

    /// Those that the feature `id` finds there: the ones before it.
    pub fn until(&self, id: &str) -> Self {
        let at = self.features.iter().position(|one| one["id"] == id);
        self.before(at.unwrap_or(0))
    }

    /// The frame of the face `name`, when it is a flat end of an extrusion
    /// whose sketch lies on a base plane or on another such end (Appendix B,
    /// 4.3). `None` for any other face.
    pub fn face(&self, name: &str) -> Option<SketchFrame> {
        let alias = self.aliases.and_then(|all| all.get(name)?.as_str());
        let (feature, end) = alias.unwrap_or(name).rsplit_once('.')?;
        let (at, extrude) = self.feature(feature, "extrude")?;
        let (_, sketch) = self
            .before(at)
            .feature(extrude["profile"].as_str()?, "sketch")?;
        let on = SketchOn::deserialize(&sketch["on"]).ok()?;
        let plane = match &on {
            SketchOn::Base(_) => SketchFrame::of(&on, self.values)?,
            // A sketch comes before the extrusion of it, and what it lies on
            // before the sketch, so this ends.
            SketchOn::Face(on) => self.before(at).face(&on.face)?,
        };
        let direction = match &extrude["direction"] {
            Value::Null => Direction::default(),
            direction => Direction::deserialize(direction).ok()?,
        };
        let far = || match extrude["distance"].as_str()? {
            // A cut through the body ends outside it.
            "through" => None,
            long => self.values.resolve(long, Dimension::LENGTH).ok(),
        };
        // From the sketch's plane, along the way it faces.
        let (start, end_at) = match direction {
            Direction::Normal => (Some(0.0), far()),
            Direction::Reverse => (Some(0.0), far().map(|mm| -mm)),
            Direction::Symmetric => (far().map(|mm| -mm / 2.0), far().map(|mm| mm / 2.0)),
        };
        let along = if direction == Direction::Reverse {
            -1.0
        } else {
            1.0
        };
        let (off, out) = match end {
            "start" => (start?, -along),
            "end" => (end_at?, along),
            _ => return None,
        };
        // What a cut leaves looks into the room it made.
        let cut = Operation::deserialize(&extrude["operation"]).ok()? == Operation::Cut;
        let out = if cut { -out } else { out };
        let on = std::array::from_fn(|i| plane.origin[i] + off * plane.normal[i]);
        Some(SketchFrame::on_face(
            plane.normal.map(|c| c * out + 0.0),
            on,
        ))
    }

    /// The features before the one at `at`.
    fn before(&self, at: usize) -> Self {
        Self {
            features: &self.features[..at],
            ..*self
        }
    }

    /// The feature `id` and where it is, when it is of the type `kind` and
    /// not put away.
    fn feature(&self, id: &str, kind: &str) -> Option<(usize, &'s Value)> {
        let at = self.features.iter().position(|one| one["id"] == id)?;
        let one = &self.features[at];
        (one["type"] == kind && one["suppressed"] != true).then_some((at, one))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::units::Quantity;

    const XY: BasePlane = BasePlane::Xy;
    const XZ: BasePlane = BasePlane::Xz;
    const YZ: BasePlane = BasePlane::Yz;

    fn near(a: [f64; 3], b: [f64; 3]) {
        let off = a.iter().zip(b).map(|(a, b)| (a - b).abs());
        assert!(off.fold(0.0, f64::max) < 1e-9, "{a:?} is not {b:?}");
    }

    fn tilted(plane: BasePlane, offset: f64, axis: BaseAxis, deg: f64, hinge: f64) -> SketchFrame {
        SketchFrame::tilted(plane, offset, axis, deg, hinge).unwrap()
    }

    #[test]
    fn a_base_plane_stands_off_along_its_normal() {
        assert_eq!(
            SketchFrame::base(XY, 4.0).point([1.0, 2.0]),
            [1.0, 2.0, 4.0]
        );
        assert_eq!(
            SketchFrame::base(XZ, 4.0).point([1.0, 2.0]),
            [1.0, -4.0, 2.0]
        );
        assert_eq!(
            SketchFrame::base(YZ, 4.0).point([1.0, 2.0]),
            [4.0, 1.0, 2.0]
        );
    }

    /// Right-handed, as a place's turn in the assembly.
    #[test]
    fn a_plane_leans_the_way_the_right_hand_turns() {
        let (sin, cos) = 30f64.to_radians().sin_cos();
        near(
            tilted(XY, 0.0, BaseAxis::Y, 30.0, 0.0).normal,
            [sin, 0.0, cos],
        );
        near(
            tilted(XY, 0.0, BaseAxis::X, 30.0, 0.0).normal,
            [0.0, -sin, cos],
        );
        near(
            tilted(XZ, 0.0, BaseAxis::X, 30.0, 0.0).normal,
            [0.0, -cos, -sin],
        );
        near(
            tilted(XZ, 0.0, BaseAxis::Z, 30.0, 0.0).normal,
            [sin, -cos, 0.0],
        );
        near(
            tilted(YZ, 0.0, BaseAxis::Y, 30.0, 0.0).normal,
            [cos, 0.0, -sin],
        );
        near(
            tilted(YZ, 0.0, BaseAxis::Z, 30.0, 0.0).normal,
            [cos, sin, 0.0],
        );
    }

    #[test]
    fn what_lies_on_the_hinge_stays() {
        for (plane, axis, on_hinge) in [
            (XY, BaseAxis::Y, [12.0, 5.0]),
            (XY, BaseAxis::X, [5.0, 12.0]),
            (XZ, BaseAxis::Z, [12.0, 5.0]),
            (XZ, BaseAxis::X, [5.0, 12.0]),
            (YZ, BaseAxis::Z, [12.0, 5.0]),
            (YZ, BaseAxis::Y, [5.0, 12.0]),
        ] {
            let flat = SketchFrame::base(plane, 40.0);
            let leaning = tilted(plane, 40.0, axis, 37.0, 12.0);
            near(leaning.point(on_hinge), flat.point(on_hinge));
            // Everything else goes round it, as far away as it was.
            let (a, b) = (leaning.point([0.0, 0.0]), flat.point([0.0, 0.0]));
            let gone = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
            assert!((gone - 2.0 * 12.0 * 18.5f64.to_radians().sin()).abs() < 1e-8);
        }
    }

    #[test]
    fn the_sections_of_a_bend_lie_on_its_arc() {
        // The middle of the bend stands 50 mm along X, 20 mm up.
        for deg in [0.0, 22.5, 45.0, 90.0, 180.0] {
            let at = tilted(XY, 20.0, BaseAxis::Y, deg, 50.0).point([0.0, 0.0]);
            let (sin, cos) = f64::to_radians(deg).sin_cos();
            near(at, [50.0 - 50.0 * cos, 0.0, 20.0 + 50.0 * sin]);
        }
    }

    #[test]
    fn a_quarter_turn_is_exact() {
        let upright = tilted(XY, 0.0, BaseAxis::X, 90.0, 0.0);
        assert_eq!(upright.x, [1.0, 0.0, 0.0]);
        assert_eq!(upright.y, [0.0, 0.0, 1.0]);
        assert_eq!(upright.normal, [0.0, -1.0, 0.0]);
        assert_eq!(upright, SketchFrame::base(XZ, 0.0));
    }

    #[test]
    fn a_plane_does_not_turn_about_its_normal() {
        for (plane, axis) in [(XY, BaseAxis::Z), (XZ, BaseAxis::Y), (YZ, BaseAxis::X)] {
            assert_eq!(SketchFrame::tilted(plane, 0.0, axis, 30.0, 0.0), None);
        }
    }

    /// The faces of a part whose features are `features`, some under another
    /// name.
    fn frames(features: Value, names: &[&str]) -> Vec<Option<[[f64; 3]; 3]>> {
        let graph = json!({ "features": features, "aliases": { "front": "wall.start" } });
        let mut values = Evaluation::default();
        let thick = Quantity::new(4.0, Dimension::LENGTH);
        values.values.insert("thick".into(), thick);
        let drawn = Drawn::new(&graph, &values);
        let faces = names.iter().map(|name| {
            let SketchFrame {
                origin,
                x,
                y,
                normal,
            } = drawn.face(name)?;
            // Right-handed, whichever way it looks.
            near(cross(x, y), normal);
            Some([origin, x, normal])
        });
        faces.collect()
    }

    fn sketch(id: &str, on: Value) -> Value {
        json!({ "id": id, "type": "sketch", "on": on })
    }

    fn extrude(id: &str, profile: &str, distance: &str, direction: &str, how: &str) -> Value {
        json!({ "id": id, "type": "extrude", "profile": profile, "distance": distance,
                "direction": direction, "operation": how })
    }

    const X: [f64; 3] = [1.0, 0.0, 0.0];
    const DOWN: [f64; 3] = [0.0, 0.0, -1.0];
    const UP: [f64; 3] = [0.0, 0.0, 1.0];

    /// Both ends of an extrusion, whichever way it runs, look out of the
    /// material (Appendix B, 4.3).
    #[test]
    fn the_ends_of_an_extrusion_lie_where_its_numbers_put_them() {
        let base = sketch("s", json!({ "plane": "XY", "offset": "10 mm" }));
        let ends = |direction: &str| {
            let block = extrude("e", "s", "2 * thick", direction, "new");
            frames(json!([base, block]), &["e.start", "e.end"])
        };
        let at = |z: f64, way: [f64; 3]| Some([[0.0, 0.0, z], X, way]);
        assert_eq!(ends("normal"), [at(10.0, DOWN), at(18.0, UP)]);
        assert_eq!(ends("reverse"), [at(10.0, UP), at(2.0, DOWN)]);
        assert_eq!(ends("symmetric"), [at(6.0, DOWN), at(14.0, UP)]);
        // Without a direction it runs the way its sketch faces.
        let mut block = extrude("e", "s", "8 mm", "normal", "add");
        block.as_object_mut().unwrap().remove("direction");
        let plain = frames(json!([base, block]), &["e.start", "e.end"]);
        assert_eq!(plain, ends("normal"));
        // On a plane that looks along X the first axis is Y.
        let side = sketch("s", json!({ "plane": "YZ" }));
        let block = extrude("e", "s", "thick", "normal", "new");
        assert_eq!(
            frames(json!([side, block]), &["e.end"]),
            [Some([[4.0, 0.0, 0.0], [0.0, 1.0, 0.0], X])]
        );
        // A leaning one: the origin is the nearest point of the plane.
        let tilt = json!({ "about": "X", "angle": "90 deg", "hinge": "5 mm" });
        let leans = sketch("s", json!({ "plane": "XY", "tilt": tilt }));
        let block = extrude("e", "s", "thick", "normal", "new");
        let [Some([origin, x, way])] = frames(json!([leans, block]), &["e.end"])[..] else {
            panic!("it has an end");
        };
        near(origin, [0.0, 1.0, 0.0]);
        near(x, X);
        near(way, [0.0, -1.0, 0.0]);
    }

    /// The wall of a motor mount, by its own name and another one, a boss on
    /// it and a pocket in it.
    #[test]
    fn what_stands_on_an_end_lies_where_that_does() {
        let wall = [
            sketch("s", json!({ "plane": "XZ" })),
            extrude("wall", "s", "thick", "reverse", "new"),
        ];
        let on = |id: &str, more: Value| {
            let mut all = wall.to_vec();
            all.push(sketch("t", json!({ "face": "front" })));
            all.push(more);
            frames(json!(all), &[&format!("{id}.start"), &format!("{id}.end")])
        };
        let front = |y: f64, way: f64| Some([[0.0, y, 0.0], X, [0.0, way, 0.0]]);
        assert_eq!(
            frames(json!(wall), &["front", "wall.start", "wall.end"]),
            [front(0.0, -1.0), front(0.0, -1.0), front(4.0, 1.0)]
        );
        let boss = extrude("boss", "t", "6 mm", "normal", "add");
        assert_eq!(on("boss", boss), [front(0.0, 1.0), front(-6.0, -1.0)]);
        // The floor of a pocket looks out of it.
        let pocket = extrude("pocket", "t", "1 mm", "reverse", "cut");
        assert_eq!(on("pocket", pocket), [front(0.0, 1.0), front(1.0, -1.0)]);
        let through = extrude("hole", "t", "through", "reverse", "cut");
        assert_eq!(on("hole", through), [front(0.0, 1.0), None]);
        let both = extrude("hole", "t", "through", "symmetric", "cut");
        assert_eq!(on("hole", both), [None, None]);
    }

    /// Where any other face lies, only the kernel knows.
    #[test]
    fn a_face_that_is_no_end_is_left_to_the_kernel() {
        let base = sketch("s", json!({ "plane": "XY" }));
        let block = extrude("e", "s", "thick", "normal", "new");
        let one = |features: Value, name: &str| frames(features, &[name]).remove(0);
        for name in [
            "e.side[r.north]",
            "e[1]/e.end",
            "e",
            "gone.end",
            "s.end",
            "front",
        ] {
            assert_eq!(one(json!([base, block]), name), None, "{name}");
        }
        let with = |field: &str, value: Value| {
            let mut other = block.clone();
            other[field] = value;
            one(json!([base, other]), "e.end")
        };
        assert!(with("distance", json!("thick")).is_some());
        assert_eq!(with("type", json!("revolve")), None);
        assert_eq!(with("suppressed", json!(true)), None);
        assert_eq!(with("distance", json!("nobody")), None);
        assert_eq!(with("profile", json!("nobody")), None);
        // A sketch on a side, and one that comes after what is made of it.
        let aside = sketch("s", json!({ "face": "e.side[r.north]" }));
        assert_eq!(one(json!([aside, block]), "e.end"), None);
        assert_eq!(one(json!([block, base]), "e.end"), None);
        let round = sketch("s", json!({ "face": "e.end" }));
        assert_eq!(one(json!([round, block]), "e.end"), None);
        // Once the whole part is mirrored, only what comes after it counts.
        let image = json!({ "id": "image", "type": "mirror_image", "plane": "XY" });
        assert_eq!(one(json!([base, block, image]), "e.end"), None);
        assert!(one(json!([image, base, block]), "e.end").is_some());
    }
}
