//! A part's mass properties for its target (F-600): what `mass_properties@1`
//! answers, and what the window shows beside each part and in a change's
//! preview.
//!
//! The kernel measures each body of the part's rebuild for a density of 1
//! (architecture, "Worker API"). The weighing is the rules engine's
//! ([`acw_rules::mass`]); this module gathers its inputs, all from data,
//! never from the language model or the worker (AD-04):
//!
//! - **The bodies** are the rebuild's `bodies`. Standard parts are listed
//!   apart, under `standard_parts`, as references that are never printed,
//!   so they weigh nothing (F-401). A part without a body has no mass yet.
//! - **The density** is the material's that `targets.lock` pins for the
//!   part's target (AD-13). A material the user edited reaches a project
//!   once `set_target` takes the library's values again, and the answer's
//!   `material_source` then says the density was entered by the user.
//! - **The walls and the infill** are the print settings the pinned printer
//!   profile holds for the target's nozzle: the wall loops times the line
//!   width, and the sparse infill unless the call gives its own. A profile
//!   without them, such as an imported printer's or one pinned before
//!   profiles had them, uses the built-in printer it builds its fits with
//!   (`fit_printer`), for the same nozzle.
//!
//! Every answer is an estimate, and says what it assumed: the walls, the
//! line width and the infill. The slicer's weight is the measured one.

use acw_print::Target;
use acw_print::profile::PrintDefaults;
use acw_rules::mass::{self, BodyGeometry, MassProperties, Printed};
use serde::Serialize;
use serde_json::Value;

/// A part's mass properties and what the estimate assumed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Weight {
    /// The volume of the part's bodies as modeled, solid.
    pub volume_mm3: f64,
    /// The estimated mass of the printed part.
    pub mass_g: f64,
    pub centre_of_mass_mm: [f64; 3],
    /// Ixx, Iyy, Izz, Ixy, Ixz, Iyz about the centre of mass, along the
    /// model's axes, with the tensor's sign (Ixy = −∫xy dm).
    pub inertia_g_mm2: [f64; 6],
    /// The material's name, such as `PETG`.
    pub material: String,
    /// The density the estimate took, in g/cm³.
    pub density_g_per_cm3: f64,
    /// Where the density came from: `default:<material id>` for a
    /// published value, `edited:<material id>` for one the user entered.
    pub material_source: String,
    /// The perimeters of each wall the estimate assumed.
    pub wall_count: u32,
    /// The width of each perimeter, in mm.
    pub line_width_mm: f64,
    /// How much of the inside the infill fills, from 0 to 100.
    pub infill_pct: f64,
    /// How far a slicer's answer may lie from `mass_g`, to each side, in %
    /// (F-608).
    pub accuracy_pct: f64,
}

/// Why a part cannot be weighed.
#[derive(Debug, Clone, PartialEq)]
pub enum Unweighed {
    /// The rebuild holds no body: an empty part, or one of standard parts
    /// only.
    NoBody,
    /// A body lacks a measurement the estimate needs, or the rules engine
    /// refused the values: what is wrong.
    Refused(String),
}

impl std::fmt::Display for Unweighed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoBody => write!(f, "has no body yet, so it has no mass"),
            Self::Refused(why) => write!(f, "{why}"),
        }
    }
}

/// Why a part has no mass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Missing {
    /// Its rebuild is still to come.
    Waits,
    /// It does not rebuild.
    NotBuilt,
    /// It has no body yet, or bought parts only.
    Empty,
    /// It is made for no printer and material yet, or for some that cannot
    /// be used.
    NoTarget,
    /// Its target gives no walls to count with, or the numbers cannot be
    /// used.
    Refused,
}

impl From<&Unweighed> for Missing {
    fn from(why: &Unweighed) -> Self {
        match why {
            Unweighed::NoBody => Self::Empty,
            Unweighed::Refused(_) => Self::Refused,
        }
    }
}

/// What the kernel measured of each body in a rebuild result, in the
/// result's order. Standard parts are not bodies and are left out.
pub fn bodies_of(result: &Value) -> Result<Vec<BodyGeometry>, Unweighed> {
    let Some(bodies) = result.get("bodies").and_then(Value::as_object) else {
        return Err(Unweighed::NoBody);
    };
    if bodies.is_empty() {
        return Err(Unweighed::NoBody);
    }
    bodies
        .iter()
        .map(|(id, body)| {
            body_of(body).ok_or_else(|| {
                Unweighed::Refused(format!(
                    "the kernel did not give body {id} the measurements the mass estimate needs"
                ))
            })
        })
        .collect()
}

fn body_of(body: &Value) -> Option<BodyGeometry> {
    let number = |key: &str| body.get(key)?.as_f64();
    Some(BodyGeometry {
        volume_mm3: number("volume_mm3")?,
        centre_mm: numbers(body.get("centre_mm")?)?,
        inertia_mm5: numbers(body.get("inertia_mm5")?)?,
        area_mm2: number("area_mm2")?,
        area_centre_mm: numbers(body.get("area_centre_mm")?)?,
        area_inertia_mm4: numbers(body.get("area_inertia_mm4")?)?,
    })
}

fn numbers<const N: usize>(value: &Value) -> Option<[f64; N]> {
    let list = value.as_array()?;
    if list.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (slot, n) in out.iter_mut().zip(list) {
        *slot = n.as_f64()?;
    }
    Some(out)
}

/// The print settings the estimate takes for `target`: the pinned
/// printer's for its nozzle, else the built-in printer's it builds its
/// fits with. `None` when neither has settings for the nozzle.
pub fn print_settings(target: &Target) -> Option<PrintDefaults> {
    if let Some(own) = target.print_defaults() {
        return Some(own.clone());
    }
    let builtin = acw_print::builtin_profile(target.printer.fit_key()).ok()??;
    builtin.print_defaults(target.nozzle.diameter_mm).cloned()
}

/// Where the material's density came from (F-502): a published value
/// cites its source, and one the user entered cites none.
pub fn material_source(target: &Target) -> String {
    let material = &target.material;
    let kind = if material.density.cite.is_empty() {
        "edited"
    } else {
        "default"
    };
    format!("{kind}:{}", material.id)
}

/// The mass properties of the bodies of `result`, printed as `target`
/// prints them, with `infill_pct` in place of the target's infill when
/// given.
pub fn weigh(
    result: &Value,
    target: &Target,
    infill_pct: Option<f64>,
) -> Result<Weight, Unweighed> {
    weigh_bodies(&bodies_of(result)?, target, infill_pct)
}

/// [`weigh`] for bodies already read from a rebuild result
/// ([`bodies_of`]).
pub fn weigh_bodies(
    bodies: &[BodyGeometry],
    target: &Target,
    infill_pct: Option<f64>,
) -> Result<Weight, Unweighed> {
    if bodies.is_empty() {
        return Err(Unweighed::NoBody);
    }
    let settings = print_settings(target).ok_or_else(|| {
        Unweighed::Refused(format!(
            "the printer {} has no print settings for its {} mm nozzle, so the walls are not known",
            // NF-12: an imported printer's name came from a slicer's file.
            target.printer.label(),
            target.nozzle.diameter_mm
        ))
    })?;
    let infill_pct = infill_pct.unwrap_or(settings.sparse_infill_pct);
    let printed = Printed {
        density_g_per_cm3: target.material.density.g_per_cm3,
        shell_mm: f64::from(settings.wall_loops) * settings.line_width_mm,
        infill_pct,
    };
    let MassProperties {
        volume_mm3,
        mass_g,
        centre_of_mass_mm,
        inertia_g_mm2,
    } = mass::estimate(bodies, &printed).map_err(|e| Unweighed::Refused(e.to_string()))?;
    Ok(Weight {
        volume_mm3,
        mass_g,
        centre_of_mass_mm,
        inertia_g_mm2,
        material: target.material.name.clone(),
        density_g_per_cm3: printed.density_g_per_cm3,
        material_source: material_source(target),
        wall_count: settings.wall_loops,
        line_width_mm: settings.line_width_mm,
        infill_pct,
        accuracy_pct: accuracy(&settings),
    })
}

/// How exact the estimate is with `settings`: their top and bottom skins
/// against their walls ([`mass::accuracy_pct`]).
fn accuracy(settings: &PrintDefaults) -> f64 {
    let walls = f64::from(settings.wall_loops) * settings.line_width_mm;
    let layers = f64::from(settings.top_shell_layers + settings.bottom_shell_layers);
    mass::accuracy_pct(walls, layers * settings.layer_height_mm / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A solid box of these sides from the origin, as the worker measures
    /// it.
    fn body(a: f64, b: f64, c: f64) -> Value {
        let v = a * b * c;
        let centre = [a / 2.0, b / 2.0, c / 2.0];
        json!({
            "volume_mm3": v,
            "area_mm2": 2.0 * (a * b + a * c + b * c),
            "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [a, b, c] },
            "centre_mm": centre,
            "inertia_mm5": [v * (b * b + c * c) / 12.0, v * (a * a + c * c) / 12.0,
                            v * (a * a + b * b) / 12.0, 0.0, 0.0, 0.0],
            "area_centre_mm": centre,
            "area_inertia_mm4": [1.0, 1.0, 1.0, 0.0, 0.0, 0.0],
        })
    }

    fn p1s_petg() -> Target {
        let catalog = acw_print::Catalog::builtin().unwrap();
        let mut selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        selection.material = "petg".into();
        assert_eq!(selection.nozzle.diameter_mm, 0.4);
        catalog.resolve(&selection).unwrap()
    }

    #[test]
    fn a_part_weighs_with_its_targets_material_walls_and_infill() {
        let target = p1s_petg();
        let result = json!({ "bodies": { "main": body(40.0, 20.0, 6.0) } });
        let weight = weigh(&result, &target, None).unwrap();
        // Bambu Studio's 0.4 mm defaults: two walls of 0.42 mm, 15 %.
        assert_eq!(weight.wall_count, 2);
        assert_eq!(weight.line_width_mm, 0.42);
        assert_eq!(weight.infill_pct, 15.0);
        assert_eq!(weight.material, "PETG");
        assert_eq!(weight.material_source, "default:petg");
        // Its skins of 0.8 mm are about as thick as its walls (F-608).
        assert_eq!(weight.accuracy_pct, 15.0);
        let rho = target.material.density.g_per_cm3 * 1e-3;
        let want = rho * (0.15 * 4800.0 + 0.85 * 0.84 * 2320.0);
        assert!((weight.mass_g - want).abs() < 1e-9, "{}", weight.mass_g);
        for (got, want) in weight.centre_of_mass_mm.iter().zip([20.0, 10.0, 3.0]) {
            assert!((got - want).abs() < 1e-9, "{:?}", weight.centre_of_mass_mm);
        }
        // The call's own infill wins.
        let solid = weigh(&result, &target, Some(100.0)).unwrap();
        assert!((solid.mass_g - rho * 4800.0).abs() < 1e-9);
        assert_eq!(solid.infill_pct, 100.0);
    }

    #[test]
    fn standard_parts_weigh_nothing_and_a_part_of_them_alone_has_no_mass() {
        let target = p1s_petg();
        let screw = json!({ "volume_mm3": 120.0 });
        let with = json!({
            "bodies": { "main": body(10.0, 10.0, 10.0) },
            "standard_parts": { "screw": screw },
        });
        let without = json!({ "bodies": { "main": body(10.0, 10.0, 10.0) } });
        assert_eq!(
            weigh(&with, &target, None).unwrap(),
            weigh(&without, &target, None).unwrap()
        );
        let only = json!({ "bodies": {}, "standard_parts": { "screw": screw } });
        assert_eq!(weigh(&only, &target, None), Err(Unweighed::NoBody));
        assert_eq!(weigh(&json!({}), &target, None), Err(Unweighed::NoBody));
    }

    #[test]
    fn a_density_the_user_entered_says_so() {
        let mut target = p1s_petg();
        target.material.density.g_per_cm3 = 1.30;
        target.material.density.cite.clear();
        let result = json!({ "bodies": { "main": body(10.0, 10.0, 10.0) } });
        let weight = weigh(&result, &target, Some(100.0)).unwrap();
        assert_eq!(weight.material_source, "edited:petg");
        assert!((weight.mass_g - 1.3).abs() < 1e-9);
    }

    #[test]
    fn a_printer_without_print_settings_uses_the_builtin_one_it_names() {
        let mut target = p1s_petg();
        target.printer.print_defaults.clear();
        let result = json!({ "bodies": { "main": body(10.0, 10.0, 10.0) } });
        let weight = weigh(&result, &target, None).unwrap();
        assert_eq!((weight.wall_count, weight.line_width_mm), (2, 0.42));
        // A printer that names no built-in one with settings: the walls
        // are not known, and the answer says so.
        target.printer.id = "user-elsewhere".into();
        target.printer.fit_printer = Some("user-elsewhere".into());
        let err = weigh(&result, &target, None).unwrap_err();
        assert!(err.to_string().contains("no print settings"), "{err}");
    }

    #[test]
    fn a_body_without_the_measurements_is_refused_by_name() {
        let target = p1s_petg();
        let result = json!({ "bodies": { "main": { "volume_mm3": 1000.0 } } });
        let err = weigh(&result, &target, None).unwrap_err();
        assert!(err.to_string().contains("body main"), "{err}");
    }
}
