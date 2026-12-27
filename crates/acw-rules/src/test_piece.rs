//! How large the block of a test piece is: what is cut out of a part round
//! one hole, seat or joint, to try the fit before the whole part is printed
//! (F-513).
//!
//! The block has to print like the part does there, and to print in minutes.
//! What decides a fit on an FDM printer is the hole's own wall: its loops,
//! and what lies behind them. So the block keeps enough material beside the
//! hole that its wall is printed as in the part, and no more.

use serde::Serialize;

/// What of the part lies beside the hole or joint, in mm. The loops round the
/// hole and those of the block's own side never meet: even five of each, 0.45
/// mm wide, leave infill between them, as in the part.
pub const SIDE_MM: f64 = 5.0;

/// What of the part lies below it, in mm. The bottom layers of the block and
/// the closed layers under the hole's floor are a millimetre each at a
/// slicer's usual settings, with infill between.
pub const UNDER_MM: f64 = 3.0;

/// How much of a deep hole or of a joint's run a block takes, in mm. Along
/// it the cross-section stays the same, and twenty millimetres guide a pin
/// or a rail well enough to tell tight from loose. The worker leaves a pin
/// whole all the same, with the foot it stands on.
pub const MOST_MM: f64 = 20.0;

/// The numbers of a block, as the geometry worker takes them (AD-04).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Cut {
    pub side_mm: f64,
    pub under_mm: f64,
    /// `None` for what is tried whole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub most_mm: Option<f64>,
}

/// The block round a feature of the type `feature`, as the feature graph
/// writes it. The arm of a snap fit bends over all its length, so it is
/// never cut short.
pub fn cut(feature: &str) -> Cut {
    Cut {
        side_mm: SIDE_MM,
        under_mm: UNDER_MM,
        most_mm: (feature != "snap_fit").then_some(MOST_MM),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_snap_fit_keeps_its_length_and_a_dovetail_does_not() {
        assert_eq!(
            serde_json::to_value(cut("dovetail")).unwrap(),
            json!({ "side_mm": 5.0, "under_mm": 3.0, "most_mm": 20.0 })
        );
        assert_eq!(
            serde_json::to_value(cut("snap_fit")).unwrap(),
            json!({ "side_mm": 5.0, "under_mm": 3.0 })
        );
    }

    /// The walls of the block and those of the hole keep apart.
    #[test]
    fn five_loops_on_each_side_leave_room_between_them() {
        const LOOP_MM: f64 = 0.45;
        const { assert!(SIDE_MM > 2.0 * 5.0 * LOOP_MM) };
    }
}
