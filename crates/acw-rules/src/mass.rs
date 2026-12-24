//! Mass properties of a printed part (F-600): volume, mass, centre of mass
//! and inertia, as an estimate.
//!
//! The geometry worker measures each body for a density of 1: the volume
//! with its centre and inertia, and the surface with its centre and
//! inertia (architecture, "Worker API"). This module weighs them with the
//! material's density and the print settings, so the numbers come from
//! the rules engine and its data, never from the worker or the model
//! (AD-04).
//!
//! A printed part is not solid. The estimate takes it as a solid skin under
//! every face, as thick as the walls (wall loops times line width), and
//! the infill's share of the rest:
//!
//! - mass = density × (infill × volume + (1 − infill) × shell × area);
//! - the skin sits at the surface's centre and has its inertia, the infill
//!   the volume's;
//! - a body whose skin would fill it, shell × area ≥ volume, is solid.
//!
//! Top and bottom skins count as walls: Bambu Studio's defaults make them
//! about as thick (0.84 mm of walls against 1.0 mm on top and 0.6 mm below
//! for a 0.4 mm nozzle). Corners count their skin twice and thin ribs may
//! count more skin than they hold, so the result is an estimate, and every
//! answer says so.
//!
//! How far off the estimate may be was measured against a slicer
//! ([`accuracy_pct`], F-608).
//!
//! Inertia is the tensor about the centre of mass, along the model's axes:
//! Ixx, Iyy, Izz, then Ixy, Ixz, Iyz with the tensor's sign, Ixy = −∫xy dm.

use crate::error::Error;

/// Grams per cubic millimetre in one gram per cubic centimetre.
const G_PER_MM3: f64 = 1e-3;

/// What the kernel measured of one body, for a density of 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyGeometry {
    pub volume_mm3: f64,
    /// The centre of the volume.
    pub centre_mm: [f64; 3],
    /// The volume's inertia tensor about `centre_mm`.
    pub inertia_mm5: [f64; 6],
    pub area_mm2: f64,
    /// The centre of the surface.
    pub area_centre_mm: [f64; 3],
    /// The surface's inertia tensor about `area_centre_mm`, for an area
    /// density of 1.
    pub area_inertia_mm4: [f64; 6],
}

/// How the part is printed: what the estimate assumes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Printed {
    /// The material's density, for a solid printed part.
    pub density_g_per_cm3: f64,
    /// How thick the solid skin under every face is: the wall loops times
    /// the line width.
    pub shell_mm: f64,
    /// How much of the inside the infill fills, from 0 to 100.
    pub infill_pct: f64,
}

/// A part's mass properties.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MassProperties {
    pub volume_mm3: f64,
    pub mass_g: f64,
    pub centre_of_mass_mm: [f64; 3],
    /// Ixx, Iyy, Izz, Ixy, Ixz, Iyz about the centre of mass.
    pub inertia_g_mm2: [f64; 6],
}

/// A mass with its centre and its own inertia about that centre.
#[derive(Debug, Clone, Copy)]
struct Lump {
    mass: f64,
    centre: [f64; 3],
    inertia: [f64; 6],
}

impl Lump {
    fn scaled(by: f64, centre: [f64; 3], inertia: [f64; 6], amount: f64) -> Self {
        Self {
            mass: by * amount,
            centre,
            inertia: inertia.map(|i| i * by),
        }
    }
}

/// The mass properties of the bodies `bodies` as `printed` prints them.
/// The error says which value cannot be used: a part with no body, a
/// density, shell or infill out of range, or a measurement that is not a
/// number.
pub fn estimate(bodies: &[BodyGeometry], printed: &Printed) -> Result<MassProperties, Error> {
    let invalid = |message: String| Error::Mass { message };
    if bodies.is_empty() {
        return Err(invalid("the part has no body".into()));
    }
    let Printed {
        density_g_per_cm3: density,
        shell_mm,
        infill_pct,
    } = *printed;
    if !(density.is_finite() && density > 0.0) {
        return Err(invalid(format!(
            "the density must be a number above zero, not {density} g/cm³"
        )));
    }
    if !(shell_mm.is_finite() && shell_mm > 0.0) {
        return Err(invalid(format!(
            "the walls must be thicker than zero, not {shell_mm} mm"
        )));
    }
    if !(0.0..=100.0).contains(&infill_pct) {
        return Err(invalid(format!(
            "the infill must be 0 to 100 %, not {infill_pct}"
        )));
    }
    let rho = density * G_PER_MM3;
    let infill = infill_pct / 100.0;
    let mut lumps = Vec::with_capacity(2 * bodies.len());
    let mut volume = 0.0;
    for (i, body) in bodies.iter().enumerate() {
        let numbers = [body.volume_mm3, body.area_mm2]
            .into_iter()
            .chain(body.centre_mm)
            .chain(body.inertia_mm5)
            .chain(body.area_centre_mm)
            .chain(body.area_inertia_mm4);
        if numbers.into_iter().any(|n| !n.is_finite()) {
            return Err(invalid(format!(
                "body {} has a measurement that is not a number",
                i + 1
            )));
        }
        if body.volume_mm3 <= 0.0 || body.area_mm2 <= 0.0 {
            return Err(invalid(format!("body {} has no volume", i + 1)));
        }
        volume += body.volume_mm3;
        let skin = shell_mm * body.area_mm2;
        if skin >= body.volume_mm3 || infill >= 1.0 {
            lumps.push(Lump::scaled(
                rho,
                body.centre_mm,
                body.inertia_mm5,
                body.volume_mm3,
            ));
            continue;
        }
        if infill > 0.0 {
            lumps.push(Lump::scaled(
                rho * infill,
                body.centre_mm,
                body.inertia_mm5,
                body.volume_mm3,
            ));
        }
        lumps.push(Lump::scaled(
            rho * (1.0 - infill) * shell_mm,
            body.area_centre_mm,
            body.area_inertia_mm4,
            body.area_mm2,
        ));
    }
    let mass: f64 = lumps.iter().map(|l| l.mass).sum();
    let centre: [f64; 3] =
        std::array::from_fn(|k| lumps.iter().map(|l| l.mass * l.centre[k]).sum::<f64>() / mass);
    let mut inertia = [0.0; 6];
    for lump in &lumps {
        let d: [f64; 3] = std::array::from_fn(|k| lump.centre[k] - centre[k]);
        // Parallel axes: the lump's own inertia, moved to the common centre.
        let moved = [
            lump.mass * (d[1] * d[1] + d[2] * d[2]),
            lump.mass * (d[0] * d[0] + d[2] * d[2]),
            lump.mass * (d[0] * d[0] + d[1] * d[1]),
            -lump.mass * d[0] * d[1],
            -lump.mass * d[0] * d[2],
            -lump.mass * d[1] * d[2],
        ];
        for k in 0..6 {
            inertia[k] += lump.inertia[k] + moved[k];
        }
    }
    Ok(MassProperties {
        volume_mm3: volume,
        mass_g: mass,
        centre_of_mass_mm: centre,
        inertia_g_mm2: inertia,
    })
}

/// Skins on top and below count as thick as the walls up to this ratio
/// between the two.
const EVEN_SKINS: f64 = 1.15;

/// How far a slicer's answer may lie from an estimated mass, to each side,
/// in % (F-608), for walls `walls_mm` thick and top and bottom skins of
/// `skins_mm` in the mean.
///
/// Measured on 2026-12-24 on 49 bodies of the evaluation suite, against the
/// filament that PrusaSlicer 2.7.2 weighs without supports, brim and skirt:
///
/// - with Bambu Studio's settings for a 0.4 mm nozzle, whose skins are as
///   thick as its walls, the estimate was 10.4 % too low to 8.9 % too high,
///   and with twice the infill 9 % too low to 7 % too high;
/// - with those for 0.2, 0.6 and 0.8 mm, whose skins are thinner than the
///   walls, 14 % too low to 33 % too high, and with four walls of 0.42 mm
///   3 % too low to 38 % too high: the estimate takes every face for a wall.
pub fn accuracy_pct(walls_mm: f64, skins_mm: f64) -> f64 {
    let ratio = walls_mm.max(skins_mm) / walls_mm.min(skins_mm);
    if ratio <= EVEN_SKINS { 15.0 } else { 40.0 }
}

/// Several masses, each in one point, taken as one: their sum and their
/// common centre. `None` when nothing in `masses` weighs anything.
///
/// The centre needs no more than each part's own centre of mass, since a
/// body balances as if all of it were there.
pub fn together(masses: &[(f64, [f64; 3])]) -> Option<(f64, [f64; 3])> {
    let sum: f64 = masses.iter().map(|(mass, _)| mass).sum();
    (sum.is_finite() && sum > 0.0).then(|| {
        let centre =
            std::array::from_fn(|k| masses.iter().map(|(m, at)| m * at[k]).sum::<f64>() / sum);
        (sum, centre)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A solid box of these sides, centred on `at`: its volume and surface
    /// as the kernel measures them.
    fn cuboid(a: f64, b: f64, c: f64, at: [f64; 3]) -> BodyGeometry {
        let v = a * b * c;
        let area = 2.0 * (a * b + a * c + b * c);
        // Each pair of faces is two thin plates: their own inertia, and
        // their distance from the centre.
        let ixx_s = 2.0 * a * b * (b * b / 12.0 + c * c / 4.0)
            + 2.0 * a * c * (c * c / 12.0 + b * b / 4.0)
            + 2.0 * b * c * (b * b + c * c) / 12.0;
        let iyy_s = 2.0 * a * b * (a * a / 12.0 + c * c / 4.0)
            + 2.0 * b * c * (c * c / 12.0 + a * a / 4.0)
            + 2.0 * a * c * (a * a + c * c) / 12.0;
        let izz_s = 2.0 * a * c * (a * a / 12.0 + b * b / 4.0)
            + 2.0 * b * c * (b * b / 12.0 + a * a / 4.0)
            + 2.0 * a * b * (a * a + b * b) / 12.0;
        BodyGeometry {
            volume_mm3: v,
            centre_mm: at,
            inertia_mm5: [
                v * (b * b + c * c) / 12.0,
                v * (a * a + c * c) / 12.0,
                v * (a * a + b * b) / 12.0,
                0.0,
                0.0,
                0.0,
            ],
            area_mm2: area,
            area_centre_mm: at,
            area_inertia_mm4: [ixx_s, iyy_s, izz_s, 0.0, 0.0, 0.0],
        }
    }

    fn printed(infill_pct: f64) -> Printed {
        Printed {
            density_g_per_cm3: 1.25,
            shell_mm: 0.84,
            infill_pct,
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
    }

    /// The settings of the 0.4, 0.2, 0.6 and 0.8 mm nozzles, and values
    /// that say nothing.
    #[test]
    fn the_estimate_is_less_exact_where_skins_and_walls_differ() {
        assert_eq!(accuracy_pct(0.84, 0.8), 15.0);
        assert_eq!(accuracy_pct(0.8, 0.84), 15.0);
        for (walls, skins) in [(0.88, 0.6), (1.24, 0.9), (1.64, 1.2), (0.84, 1.6)] {
            assert_eq!(accuracy_pct(walls, skins), 40.0, "{walls} and {skins}");
        }
        assert_eq!(accuracy_pct(0.84, 0.0), 40.0);
    }

    #[test]
    fn a_solid_part_weighs_its_volume_times_the_density() {
        // 40 × 20 × 6 mm of PETG at 100 %: 4.8 cm³ × 1.25 g/cm³ = 6 g.
        let body = cuboid(40.0, 20.0, 6.0, [30.0, 5.0, 3.0]);
        let m = estimate(&[body], &printed(100.0)).unwrap();
        assert!(close(m.volume_mm3, 4800.0));
        assert!(close(m.mass_g, 6.0));
        assert_eq!(m.centre_of_mass_mm, [30.0, 5.0, 3.0]);
        // The volume's inertia times the density in g/mm³.
        for k in 0..3 {
            assert!(close(m.inertia_g_mm2[k], body.inertia_mm5[k] * 1.25e-3));
        }
    }

    #[test]
    fn infill_fills_the_inside_and_the_skin_stays_solid() {
        let body = cuboid(40.0, 20.0, 6.0, [0.0, 0.0, 0.0]);
        // Area 2320 mm², skin 0.84 mm: 1948.8 mm³ of skin.
        assert!(close(body.area_mm2, 2320.0));
        let skin = 0.84 * 2320.0;
        let m = estimate(&[body], &printed(15.0)).unwrap();
        let want = 1.25e-3 * (0.15 * 4800.0 + 0.85 * skin);
        assert!(close(m.mass_g, want), "{} != {want}", m.mass_g);
        // No infill: the skin alone.
        let hollow = estimate(&[body], &printed(0.0)).unwrap();
        assert!(close(hollow.mass_g, 1.25e-3 * skin));
        // The volume stays the solid's.
        assert!(close(hollow.volume_mm3, 4800.0));
    }

    #[test]
    fn a_body_its_skin_would_fill_is_solid() {
        // A 1 mm plate: 0.84 mm × 2 faces alone comes close to filling it,
        // and with the edges more than does.
        let plate = cuboid(30.0, 30.0, 1.0, [0.0, 0.0, 0.5]);
        assert!(0.84 * plate.area_mm2 >= plate.volume_mm3);
        let m = estimate(&[plate], &printed(15.0)).unwrap();
        assert!(close(m.mass_g, 1.25e-3 * 900.0));
        assert_eq!(m.centre_of_mass_mm, [0.0, 0.0, 0.5]);
    }

    #[test]
    fn the_skin_sits_at_the_surface_and_the_infill_at_the_volume() {
        // Move the surface's centre away from the volume's, as a part with
        // a hollow on one side has it, and see the centre of mass follow
        // each by its weight.
        let mut body = cuboid(40.0, 20.0, 6.0, [0.0, 0.0, 0.0]);
        body.area_centre_mm = [2.0, 0.0, 0.0];
        let m = estimate(&[body], &printed(15.0)).unwrap();
        let infill = 0.15 * 4800.0;
        let skin = 0.85 * 0.84 * 2320.0;
        let x = 2.0 * skin / (infill + skin);
        assert!(close(m.centre_of_mass_mm[0], x));
        // The two lumps add their inertia about Y by their distance from
        // the common centre: m·(dx² + dz²) each.
        let rho = 1.25e-3;
        let iyy = rho * 0.15 * body.inertia_mm5[1]
            + rho * 0.85 * 0.84 * body.area_inertia_mm4[1]
            + rho * infill * x * x
            + rho * skin * (2.0 - x) * (2.0 - x);
        assert!(close(m.inertia_g_mm2[1], iyy));
        // Moved along X only: no product with Y or Z appears.
        assert_eq!(&m.inertia_g_mm2[3..], &[0.0, 0.0, 0.0]);
    }

    #[test]
    fn bodies_add_up_about_their_common_centre() {
        // Two equal solid cubes, 10 mm apart on X and Y: the products of
        // inertia carry the tensor's sign, -Σ m·dx·dy.
        let a = cuboid(10.0, 10.0, 10.0, [0.0, 0.0, 0.0]);
        let b = cuboid(10.0, 10.0, 10.0, [10.0, 10.0, 0.0]);
        let m = estimate(&[a, b], &printed(100.0)).unwrap();
        assert!(close(m.volume_mm3, 2000.0));
        assert!(close(m.mass_g, 2.5));
        assert_eq!(m.centre_of_mass_mm, [5.0, 5.0, 0.0]);
        let each = 1.25;
        assert!(close(m.inertia_g_mm2[3], -2.0 * each * 5.0 * 5.0));
        let own = a.inertia_mm5[2] * 1.25e-3;
        assert!(close(m.inertia_g_mm2[2], 2.0 * own + 2.0 * each * 50.0));
    }

    #[test]
    fn several_masses_balance_where_their_moments_cancel() {
        // 30 g at the front axle and 10 g at the rear one, 200 mm behind:
        // a quarter of the way back.
        let two = [(30.0, [0.0, 0.0, 10.0]), (10.0, [-200.0, 0.0, 30.0])];
        let (mass, centre) = together(&two).unwrap();
        assert!(close(mass, 40.0));
        assert_eq!(centre, [-50.0, 0.0, 15.0]);
        assert_eq!(together(&[]), None);
        assert_eq!(together(&[(0.0, [1.0, 2.0, 3.0])]), None);
    }

    #[test]
    fn values_out_of_range_are_refused() {
        let body = cuboid(10.0, 10.0, 10.0, [0.0, 0.0, 0.0]);
        let refused = |bodies: &[BodyGeometry], p: Printed| match estimate(bodies, &p) {
            Err(Error::Mass { message }) => message,
            other => panic!("expected a refusal, got {other:?}"),
        };
        assert_eq!(refused(&[], printed(15.0)), "the part has no body");
        for density in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let p = Printed {
                density_g_per_cm3: density,
                ..printed(15.0)
            };
            assert!(refused(&[body], p).contains("density"), "{density}");
        }
        for shell_mm in [0.0, -0.4, f64::NAN] {
            let p = Printed {
                shell_mm,
                ..printed(15.0)
            };
            assert!(refused(&[body], p).contains("walls"), "{shell_mm}");
        }
        for infill in [-1.0, 100.5, f64::NAN] {
            assert!(
                refused(&[body], printed(infill)).contains("infill"),
                "{infill}"
            );
        }
        let mut broken = body;
        broken.inertia_mm5[4] = f64::NAN;
        assert!(refused(&[broken], printed(15.0)).contains("not a number"));
        let mut empty = body;
        empty.volume_mm3 = 0.0;
        assert!(refused(&[empty], printed(15.0)).contains("no volume"));
    }
}
