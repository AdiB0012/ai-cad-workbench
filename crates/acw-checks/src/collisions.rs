//! What two placed parts come to where they stand (F-112; architecture,
//! "Collisions between placed parts").
//!
//! The geometry worker compares two parts item by item: each body, and each
//! bought part in them. It says how much space two items share or how near
//! they come, and this module says what that means:
//!
//! - **An overlap** is a finding, however small, once it is more than a
//!   touch.
//! - **A bought part may sit in a printed one.** A thread cuts into its hole,
//!   a heat insert melts into it, and a bearing is pressed into its seat. The
//!   rules engine says how deep each of them may go ([`fits`], AD-04). What
//!   lies deeper is a finding, such as a screw that is longer than its hole.
//!   Two bought parts give way to each other nowhere.
//! - **A soft ring may sit on a round thing it is too small for**, such as a
//!   tyre on its rim. The worker says how far it is stretched there, and that
//!   the two share no more than that ([`Stretched`]). Whether the ring is soft
//!   enough is the caller's to say, who knows its material.
//! - **A keep-out zone** is room a component needs free, such as for its plug
//!   (F-404). A body or another component that lies in one is a finding, though
//!   the two do not touch.
//! - **A gap** is a finding when it is less than the clearance the user asks
//!   for. A bought part in a hole or a slot is that near by design, and so are
//!   the teeth of two gears (F-410), so there it is none.
//! - **Two items that touch** are no finding. A wheel stands on its axle and
//!   a motor on its mount. They are listed, for the user to look over.
//!
//! These are findings of the assembly. They hold no part's lifecycle status:
//! an edit elsewhere in the project leaves that alone (spec 4.9).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::Error;
use crate::spaces::{Free, Of};

/// How much of a bought part may lie past its fit in a printed part before
/// it counts (mm³), as where Verify looks at the mount of a component: the
/// kernel's numbers carry noise, and a corner that touches is no obstacle.
const PAST_FIT_MM3: f64 = 0.5;

/// How deep a printed part gives way to each standard part that the part of
/// `request` holds, as the worker takes it: by the feature that places it and
/// the role of the round face, in mm.
pub fn fits(request: &Value) -> Result<Map<String, Value>, Error> {
    let tables = acw_rules::standard::builtin().map_err(Error::Rules)?;
    let features = request.get("features").and_then(Value::as_array);
    let standard = features
        .into_iter()
        .flatten()
        .filter(|feature| feature["type"] == "standard_part");
    Ok(standard
        .filter_map(|feature| {
            let size = |name: &str| feature["nominal"][name].as_f64();
            let depths = match feature["kind"].as_str()? {
                "screw" => json!({ "shank": tables.thread_depth_mm(size("d_mm")?)? }),
                "heat_insert" => json!({
                    "outer": tables.melted_mm(size("d_mm")?, size("outer_d_mm")?, size("length_mm")?)?
                }),
                "bearing" => json!({
                    "outer": acw_rules::standard::PRESSED_MM,
                    "bore": acw_rules::standard::PRESSED_MM,
                }),
                "shaft" => json!({ "outer": acw_rules::standard::PRESSED_MM }),
                // A nut lies in its pocket.
                _ => return None,
            };
            Some((feature["id"].as_str()?.to_string(), depths))
        })
        .collect())
}

/// What the worker found between two items.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Met {
    /// The bought part of the first part, such as `screws[a]`; none for its
    /// body.
    pub a: Option<String>,
    /// The same of the second part.
    pub b: Option<String>,
    /// The body of each that it is, by its id, since a part may hold several;
    /// none for a bought part.
    #[serde(default)]
    pub a_body: Option<String>,
    #[serde(default)]
    pub b_body: Option<String>,
    #[serde(flatten)]
    pub how: How,
}

/// How two items meet. Every point is in the space of the first part.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum How {
    Overlap {
        /// How much the two share in all, which may be several pieces.
        volume_mm3: f64,
        /// The middle of the largest piece.
        at_mm: [f64; 3],
        /// Its length, width and height, the longest first, however it lies.
        size_mm: [f64; 3],
        /// How deep the one is in the other there.
        deep_mm: f64,
        /// The faces of each that lie in the other, the largest first.
        a_faces: Vec<String>,
        b_faces: Vec<String>,
        /// How much of a bought part lies deeper in a body than its fit.
        #[serde(default)]
        past_fit_mm3: Option<f64>,
        /// The shape of it, in the project's mesh cache.
        #[serde(default)]
        mesh: Option<String>,
        /// How much room a component has at a body it runs into (F-407).
        #[serde(default)]
        room: Option<Box<Free>>,
        /// One of two bodies is a ring too small for the other.
        #[serde(default)]
        stretched: Option<Stretched>,
    },
    /// One of them lies in the room the other, a component, keeps free.
    KeepOut {
        /// Which of the two keeps it free, and the zone by its place in the
        /// component's spec.
        of: Of,
        zone: usize,
        /// As for an overlap: what lies in the zone.
        volume_mm3: f64,
        at_mm: [f64; 3],
        size_mm: [f64; 3],
        deep_mm: f64,
        a_faces: Vec<String>,
        b_faces: Vec<String>,
        #[serde(default)]
        mesh: Option<String>,
    },
    Gap {
        /// 0 for two that touch, of which the worker says no more.
        gap_mm: f64,
        /// The two points that come nearest, and the faces these lie on.
        #[serde(default)]
        from_mm: Option<[f64; 3]>,
        #[serde(default)]
        to_mm: Option<[f64; 3]>,
        #[serde(default)]
        a_faces: Vec<String>,
        #[serde(default)]
        b_faces: Vec<String>,
        /// One of them is a bought part in a hole or a slot of the other.
        #[serde(default)]
        held: bool,
    },
}

/// A ring round something it is too small for, so that it only goes on when it
/// is stretched.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Stretched {
    /// Which of the two is the ring.
    pub of: Of,
    /// How wide its bore is where it is narrowest, and how much it has to widen
    /// for what is in it, to a side.
    pub round_mm: f64,
    pub tight_mm: f64,
    /// How much of what the two share lies deeper than that.
    past_mm3: f64,
    /// The two ends of the axis of its bore, in the space of the first.
    pub axis_mm: [[f64; 3]; 2],
}

/// What a meeting counts as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Counts {
    /// They run into each other.
    Overlap,
    /// One is in the room the other keeps free.
    KeepOut,
    /// They come nearer than the clearance.
    Close,
    /// They touch.
    Touch,
    /// It is as it should be: a screw in its hole.
    Meant,
}

impl Met {
    pub fn counts(&self) -> Counts {
        match &self.how {
            How::Overlap {
                past_fit_mm3: Some(past),
                ..
            } if *past <= PAST_FIT_MM3 => Counts::Meant,
            How::Overlap { .. } => Counts::Overlap,
            How::KeepOut { .. } => Counts::KeepOut,
            How::Gap { gap_mm: 0.0, .. } => Counts::Touch,
            How::Gap { held: true, .. } => Counts::Meant,
            How::Gap {
                a_faces, b_faces, ..
            } if of_teeth(a_faces) && of_teeth(b_faces) => Counts::Meant,
            How::Gap { .. } => Counts::Close,
        }
    }

    /// How far a ring is stretched, when the two share nothing but that: an
    /// overlap that is meant if the ring is soft.
    pub fn stretched(&self) -> Option<Stretched> {
        match &self.how {
            How::Overlap { stretched, .. } => stretched.filter(|s| s.past_mm3 <= PAST_FIT_MM3),
            _ => None,
        }
    }

    fn sound(&self) -> bool {
        let length = |n: &f64| n.is_finite() && *n >= 0.0;
        let place = |at: &[f64; 3]| at.iter().all(|c| c.is_finite());
        match &self.how {
            How::Overlap {
                volume_mm3,
                at_mm,
                size_mm,
                deep_mm,
                past_fit_mm3,
                room,
                stretched,
                ..
            } => {
                let sizes = size_mm.iter().chain([volume_mm3, deep_mm]);
                let of_ring = |s: &Stretched| [s.round_mm, s.tight_mm, s.past_mm3];
                place(at_mm)
                    && sizes.chain(past_fit_mm3).all(length)
                    && room.iter().all(|room| room.sound())
                    && stretched.iter().flat_map(of_ring).all(|n| length(&n))
                    && stretched.iter().flat_map(|s| &s.axis_mm).all(place)
            }
            How::KeepOut {
                volume_mm3,
                at_mm,
                size_mm,
                deep_mm,
                ..
            } => place(at_mm) && size_mm.iter().chain([volume_mm3, deep_mm]).all(length),
            How::Gap {
                gap_mm,
                from_mm,
                to_mm,
                ..
            } => {
                length(gap_mm)
                    && from_mm.iter().chain(to_mm).all(place)
                    // One that is apart says where.
                    && (*gap_mm == 0.0 || (from_mm.is_some() && to_mm.is_some()))
            }
        }
    }
}

/// Whether the nearest faces of one of two items are the teeth of a gear,
/// which no other feature has (Appendix B, 4.3).
fn of_teeth(faces: &[String]) -> bool {
    !faces.is_empty() && faces.iter().all(|name| name.ends_with(".teeth"))
}

/// Two items the kernel could not compare.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NotCompared {
    pub a: Option<String>,
    pub b: Option<String>,
    pub message: String,
}

/// What came of one pair of parts, or of the bought parts in one part.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Compared {
    pub found: Vec<Met>,
    #[serde(default)]
    pub failed: Vec<NotCompared>,
}

/// The worker's answer about `pairs` pairs, in their order.
pub fn read(answer: &Value, pairs: usize) -> Result<Vec<Compared>, Error> {
    let compared = Vec::<Compared>::deserialize(&answer["pairs"])
        .map_err(|err| Error::Answer(format!("does not say what the parts come to: {err}")))?;
    if compared.len() != pairs || !compared.iter().flat_map(|c| &c.found).all(Met::sound) {
        return Err(Error::Answer(
            "leaves out a pair of parts or what was measured of it".into(),
        ));
    }
    Ok(compared)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standard(id: &str, kind: &str, nominal: Value) -> Value {
        json!({ "id": id, "type": "standard_part", "kind": kind, "nominal": nominal })
    }

    #[test]
    fn a_part_gives_way_to_what_goes_into_it_by_the_tables() {
        let request = json!({ "part": "hub", "features": [
            { "id": "base", "type": "extrude" },
            standard("s", "screw", json!({ "d_mm": 3.0, "length_mm": 10.0 })),
            standard("i", "heat_insert", json!({ "d_mm": 3.0, "outer_d_mm": 4.6, "length_mm": 5.7 })),
            standard("b", "bearing", json!({ "bore_d_mm": 8.0, "outer_d_mm": 22.0 })),
            standard("a", "shaft", json!({ "d_mm": 8.0, "length_mm": 40.0 })),
            standard("n", "nut", json!({ "d_mm": 3.0, "flats_mm": 5.5, "height_mm": 2.4 })),
            // A size the tables do not have gives way nowhere.
            standard("x", "screw", json!({ "d_mm": 3.3, "length_mm": 10.0 })),
        ] });
        let fits = Value::Object(fits(&request).unwrap());
        // M3 has a pitch of 0.5 mm.
        let thread = fits["s"]["shank"].as_f64().unwrap();
        assert!((thread - 0.306_715).abs() < 1e-9, "{thread}");
        let melted = fits["i"]["outer"].as_f64().unwrap();
        assert!(melted > 0.2 && melted < 0.4, "{melted}");
        assert_eq!(fits["b"], json!({ "outer": 0.1, "bore": 0.1 }));
        assert_eq!(fits["a"], json!({ "outer": 0.1 }));
        assert_eq!(fits.as_object().unwrap().len(), 4);
    }

    fn one(what: Value) -> Result<Vec<Compared>, Error> {
        read(&json!({ "pairs": [{ "found": [what] }] }), 1)
    }

    fn overlap(past_fit_mm3: Value) -> Value {
        json!({ "a": null, "b": "s[a]", "kind": "overlap", "volume_mm3": 12.0,
                "at_mm": [0, 0, 3], "size_mm": [5, 3, 3], "deep_mm": 3,
                "a_faces": ["h.wall"], "b_faces": ["s[a].shank"], "past_fit_mm3": past_fit_mm3 })
    }

    fn gap(gap_mm: f64, held: bool) -> Value {
        json!({ "a": null, "b": null, "kind": "gap", "gap_mm": gap_mm, "from_mm": [0, 0, 0],
                "to_mm": [gap_mm, 0, 0], "a_faces": [], "b_faces": ["rim"], "held": held })
    }

    #[test]
    fn what_was_found_counts_by_what_it_is() {
        // Two gears in mesh leave the backlash between their teeth, and one
        // beside a wall is as near to it as any part (F-410).
        let teeth = |other: &str| {
            let mut near = gap(0.1, false);
            near["a_faces"] = json!(["spur.teeth"]);
            near["b_faces"] = json!([other]);
            near
        };
        for (what, counts) in [
            (overlap(Value::Null), Counts::Overlap),
            (overlap(json!(3.0)), Counts::Overlap),
            (overlap(json!(0.0)), Counts::Meant),
            (
                json!({ "a": null, "b": "motor", "a_body": "main", "kind": "keep_out", "of": "b",
                        "zone": 0, "volume_mm3": 40.0, "at_mm": [0, 0, 3], "size_mm": [5, 4, 2],
                        "deep_mm": 2, "a_faces": ["rib.end"], "b_faces": [] }),
                Counts::KeepOut,
            ),
            (gap(0.3, false), Counts::Close),
            (gap(0.3, true), Counts::Meant),
            (teeth("pinion.teeth"), Counts::Meant),
            (teeth("mount.wall"), Counts::Close),
            (
                json!({ "a": null, "b": null, "kind": "gap", "gap_mm": 0.0 }),
                Counts::Touch,
            ),
        ] {
            let read = one(what.clone()).unwrap();
            assert_eq!(read[0].found[0].counts(), counts, "{what}");
            assert!(read[0].failed.is_empty());
        }
    }

    #[test]
    fn a_ring_is_stretched_when_the_two_share_no_more_than_that() {
        let on = |past_mm3: f64| {
            let mut on = overlap(Value::Null);
            on["stretched"] = json!({ "of": "b", "round_mm": 55.0, "tight_mm": 0.5,
                "past_mm3": past_mm3, "axis_mm": [[0, 0, 4], [0, 0, 22]] });
            on
        };
        let read = |what: Value| one(what).unwrap()[0].found[0].stretched();
        let stretched = read(on(0.5)).unwrap();
        assert_eq!((stretched.of, stretched.tight_mm), (Of::B, 0.5));
        assert_eq!(read(on(0.6)), None);
        assert_eq!(read(overlap(Value::Null)), None);
        assert_eq!(read(gap(0.3, false)), None);
        // It stays an overlap for who does not ask what the ring is made of.
        assert_eq!(one(on(0.0)).unwrap()[0].found[0].counts(), Counts::Overlap);
        assert!(one(on(-1.0)).is_err());
        let mut no_axis = on(0.0);
        no_axis["stretched"]["axis_mm"] = json!([[0, 0, 4]]);
        assert!(one(no_axis).is_err());
    }

    #[test]
    fn an_answer_that_does_not_say_enough_is_refused() {
        let mut no_volume = overlap(Value::Null);
        no_volume["volume_mm3"] = json!(-1.0);
        let mut no_place = gap(0.3, false);
        no_place["to_mm"] = Value::Null;
        for wrong in [
            no_volume,
            no_place,
            json!({ "a": null, "b": null, "kind": "near" }),
        ] {
            assert!(one(wrong.clone()).is_err(), "{wrong}");
        }
        assert!(read(&json!({ "pairs": [] }), 1).is_err());
        assert!(read(&json!({}), 0).is_err());
        let failed = json!({ "pairs": [{ "found": [], "failed": [
            { "a": "motor", "b": null, "message": "no common solid" }
        ] }] });
        assert_eq!(
            read(&failed, 1).unwrap()[0].failed[0].message,
            "no common solid"
        );
    }
}
