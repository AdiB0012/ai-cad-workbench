//! `add_alignment_pin@1`: alignment pins and their sockets (F-503). As
//! `add_pin@1`, with a dowel pin's diameter (ISO 8734) and a chamfer at
//! the pin's tip and the socket's mouth, both from the rules engine, so the
//! parts find each other as they go together.

use serde_json::json;

use crate::registry::{Example, Tool};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::tools::add_pin::{AddPinInput, PinMeasure};

pub struct AddAlignmentPin;

impl Tool for AddAlignmentPin {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_alignment_pin",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Rules, Runs::Worker],
        fit_critical: true,
        summary: "Alignment pin and socket pair by size and fit class (F-503). Each end is a call on its own part, with the same diameter, length and fit: end pin builds the pins, end hole the sockets. The diameter is a dowel pin size (ISO 8734); the rules engine adds its chamfer at the pin's tip and the socket's mouth, and makes the socket wider and deeper by the fit from the part's fit table in targets.lock (AD-04, AD-13).",
        requirements: &["F-503", "F-501", "F-101"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddPinInput;
    type Measure = PinMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "cover_pins",
                "intent": "Alignment pins that line up the battery cover",
                "on": { "face": "floor.end" },
                "at": [
                    { "id": "rear", "at_mm": [-100, 0] },
                    { "id": "front", "at_mm": [20, 0] }
                ],
                "end": "pin",
                "diameter_mm": 4,
                "length_mm": 5,
                "fit": "sliding"
            }),
            measure: json!({
                "volume_mm3": 61971.2,
                "volume_change_mm3": 121.2,
                "bbox_mm": {
                    "min": [-120.0, -50.0, 0.0],
                    "max": [120.0, 50.0, 8.0],
                    "size": [240.0, 100.0, 8.0]
                },
                "faces_made": [
                    "cover_pins[rear].outer", "cover_pins[rear].chamfer", "cover_pins[rear].top",
                    "cover_pins[front].outer", "cover_pins[front].chamfer",
                    "cover_pins[front].top"
                ],
                "d_mm": 4.0,
                "length_mm": 5.0,
                "chamfer_mm": 0.63,
                "fit_source": "input",
                "pins": ["rear", "front"]
            }),
            warnings: vec![],
        }
    }
}
