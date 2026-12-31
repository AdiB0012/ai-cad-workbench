//! Supports under every place that the app's checks say needs them (F-504,
//! F-510).
//!
//! With supports turned on, a slicer still picks the places by itself. The
//! presets it ships leave some of them bare that the checks warn about: a
//! slope a little past the checks' limit, a narrow ledge, a bridge. So the
//! app's limit goes over the preset's, and what a preset says to leave out is
//! not left out.

use super::number;
use super::presets::Settings;

/// By how much the slicers raise their threshold angle, in degrees, so that a
/// slope of just that angle gets supports too.
const SLICERS_ADD_DEG: f64 = 1.0;

/// The threshold angle that has a slicer put supports under whatever leans
/// further than `overhang_max_deg` from the vertical, and not under what leans
/// less. A slicer counts it from the level, in whole degrees. The three
/// slicers take the same number.
pub fn support_angle_deg(overhang_max_deg: f64) -> u32 {
    let from_level = (90.0 - overhang_max_deg - SLICERS_ADD_DEG).ceil();
    // 0 would leave the choice to the slicer.
    (1..=90)
        .find(|deg| f64::from(*deg) >= from_level)
        .unwrap_or(90)
}

/// What the slicers of one family call the settings that say where supports
/// go.
pub(super) struct Names {
    angle: &'static str,
    /// Each leaves places without supports when it is on.
    leave_out: &'static [&'static str],
}

pub(super) const BAMBU: Names = Names {
    angle: "support_threshold_angle",
    leave_out: &[
        // On unless a preset says otherwise, and no preset they ship does.
        "support_remove_small_overhang",
        "support_on_build_plate_only",
        "support_critical_regions_only",
        "bridge_no_support",
    ],
};

pub(super) const PRUSA: Names = Names {
    angle: "support_material_threshold",
    leave_out: &["support_material_buildplate_only", "dont_support_bridges"],
};

impl Names {
    /// Has the slicer put supports from `least_deg` on, and leave nothing out.
    /// A preset that reaches further keeps its own angle. Says which one
    /// holds.
    pub(super) fn reach(&self, settings: &mut Settings, least_deg: u32) -> f64 {
        for key in self.leave_out {
            settings.insert((*key).into(), "0".into());
        }
        let least = f64::from(least_deg);
        match number(settings, self.angle) {
            Some(own) if own >= least => own,
            _ => {
                settings.insert(self.angle.into(), least_deg.to_string().into());
                least
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_angle_counts_from_the_level_and_leaves_out_what_prints_by_itself() {
        // The slicers add a degree: 44 props up what lies flatter than 45.
        assert_eq!(support_angle_deg(45.0), 44);
        assert_eq!(support_angle_deg(60.0), 29);
        // Rather a support too many than a place left bare.
        assert_eq!(support_angle_deg(45.5), 44);
        // Never 0, with which a slicer picks an angle of its own.
        assert_eq!(support_angle_deg(89.5), 1);
        assert_eq!(support_angle_deg(0.5), 89);
    }

    #[test]
    fn a_preset_that_reaches_further_keeps_its_angle() {
        for (own, holds) in [("30", 44.0), ("0", 44.0), ("60", 60.0), ("", 44.0)] {
            let mut settings = Settings::new();
            settings.insert(BAMBU.angle.into(), own.into());
            settings.insert("support_on_build_plate_only".into(), "1".into());
            assert_eq!(BAMBU.reach(&mut settings, 44), holds, "{own}");
            assert_eq!(settings[BAMBU.angle], holds.to_string());
            for key in BAMBU.leave_out {
                assert_eq!(settings[*key], "0", "{key}");
            }
        }
    }
}
