//! The rules engine (docs/architecture.md, "Rules engine (`acw-rules`)").
//!
//! Fit, material and mechanism numbers come from here and its data, never
//! from the language model and never from a worker (AD-04). This first
//! part holds the materials (F-502, D-08) and the cited-source checks that
//! every shipped data file keeps.
//!
//! - [`source`]: where values were published, and the checks on `cite`
//!   keys and `[sources]` that printer profiles, materials and fit tables
//!   share.
//! - [`material`]: a material, how it is read and the rules it keeps.
//! - [`builtin`]: the materials that ship with the app, one TOML file
//!   each in `data/materials/`.
//! - [`edit`]: what the user can change in a material, which values keep
//!   their sources, and the ids of the materials the user adds.
//! - [`catalog`]: the materials the user sees, built-in, edited and
//!   added, from the rows of the library database.
//! - [`filament`]: which of the materials suits a part, by what it has to
//!   stand, with the reasons (ACW-155).
//! - [`component`]: a bought component to design around (F-402), such as a
//!   motor or a servo: its sizes, its mounting holes, and what each value
//!   rests on.
//! - [`fit`]: fit tables (F-501), with the default table every built-in
//!   printer ships per built-in material, and the calibration that turns
//!   a fit-test coupon report into a measured table.
//! - [`standard`]: the nominal sizes of standard parts (F-401): screws,
//!   nuts, heat-set inserts, ball bearings and shafts.
//! - [`hole`]: holes by kind (F-503), from a size's name and the fit
//!   table to the diameters and depths a hole is drilled with.
//! - [`joint`]: pins, alignment pins and dovetails (F-503), from a fit
//!   class and the call's layout to the numbers of each end.
//! - [`gear`]: spur gears and gear pairs (F-410), from a pitch and tooth
//!   counts to the outline of the teeth, the centre distance and the slot a
//!   motor mount needs.
//! - [`steering`]: the steering of a car's front wheels (F-412), from the
//!   wheelbase and the wanted lock to the arms, the rods and how far the
//!   servo turns.
//! - [`airfoil`]: a wing profile by its NACA number (F-101), from the four
//!   digits to the points its outline runs through.
//! - [`slope`]: the ends of a lug, a glue tab and a dovetail that lean at 45
//!   degrees, so that they print without support (F-504).
//! - [`snap`]: cantilever snap fits (F-503), from the call's layout, the
//!   material's strain limit and the fit table to the numbers of the hook
//!   and its catch.
//! - [`split`]: the joints that connect the pieces of a split part (F-507):
//!   the profile and the numbers of each end, and what each kind of joint
//!   is good for and how it is sized for a cut.
//! - [`lettering`]: the letters of a text on a part, as lines and arcs, and
//!   how a line of them is laid out.
//! - [`feedback`]: fit corrections from a print (F-904), for one feature
//!   or for the whole fit table.
//! - [`printability`]: the limits of the printability checks (F-504),
//!   such as the steepest overhang that prints without support.
//! - [`orientation`]: the four points that score a way to lay a part on
//!   the plate (F-506).
//! - [`print_failure`]: what went wrong with a print, the changes of the
//!   design that answer it, and the causes outside the design (F-907).
//! - [`test_piece`]: how much of a part is cut out round one hole or joint,
//!   to try its fit first (F-513).
//! - [`worked`]: how a number of the rules engine comes about, term by
//!   term, for the user who asks why (F-208).
//! - [`mass`]: a printed part's mass, centre of mass and inertia from the
//!   kernel's measurements, the material's density and the print
//!   settings, as an estimate (F-600).
//!
//! A project pins the material it builds with in `targets.lock`, values
//! included (AD-13). The materials and components the user edits and adds
//! live in the library database (`acw-store`), which keeps their TOML;
//! this crate checks what it means.

pub mod airfoil;
pub mod catalog;
pub mod component;
pub mod edit;
pub mod error;
pub mod feedback;
pub mod filament;
pub mod fit;
pub mod gear;
pub mod hole;
pub mod joint;
pub mod lettering;
pub mod mass;
pub mod material;
pub mod orientation;
pub mod print_failure;
pub mod printability;
pub mod slope;
pub mod snap;
pub mod source;
pub mod split;
pub mod standard;
pub mod steering;
pub mod test_piece;
pub mod worked;

pub use catalog::{Entry, Origin, catalog};
pub use edit::{HeatValues, ShrinkageValues, Values};
pub use error::Error;
pub use material::{Density, HeatLimit, Material, MinWall, Shrinkage, Strength};
pub use source::Source;

/// The built-in materials, by id, with the text of their files: one per
/// row of F-502.
const BUILTIN: [(&str, &str); 7] = [
    ("pla", include_str!("../data/materials/pla.toml")),
    ("petg", include_str!("../data/materials/petg.toml")),
    ("asa", include_str!("../data/materials/asa.toml")),
    ("abs", include_str!("../data/materials/abs.toml")),
    ("pa", include_str!("../data/materials/pa.toml")),
    ("pa-cf", include_str!("../data/materials/pa-cf.toml")),
    ("tpu", include_str!("../data/materials/tpu.toml")),
];

/// The ids of the built-in materials, in the order [`builtin`] returns
/// them.
pub fn builtin_ids() -> impl Iterator<Item = &'static str> {
    BUILTIN.iter().map(|(id, _)| *id)
}

/// Every built-in material, read and checked (F-502). The files are part
/// of the app, and the tests read each one, so an error here means a
/// broken build.
pub fn builtin() -> Result<Vec<Material>, Error> {
    BUILTIN
        .iter()
        .map(|(id, text)| read_builtin(id, text))
        .collect()
}

/// The built-in material with this id, or None if no built-in material has
/// it.
pub fn builtin_material(id: &str) -> Result<Option<Material>, Error> {
    BUILTIN
        .iter()
        .find(|(file_id, _)| *file_id == id)
        .map(|(file_id, text)| read_builtin(file_id, text))
        .transpose()
}

fn read_builtin(id: &str, text: &str) -> Result<Material, Error> {
    let label = format!("{id}.toml");
    let material = Material::parse(&label, text)?;
    if material.id != id {
        return Err(Error::Material {
            material: label,
            message: format!("the file holds the material {:?}", material.id),
        });
    }
    Ok(material)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_must_hold_the_material_it_is_named_for() {
        let text = include_str!("../data/materials/pla.toml");
        let err = read_builtin("petg", text).unwrap_err();
        assert_eq!(
            err.to_string(),
            "material petg.toml: the file holds the material \"pla\""
        );
    }

    #[test]
    fn finds_a_builtin_material_by_id() {
        let pa_cf = builtin_material("pa-cf").unwrap().unwrap();
        assert_eq!(pa_cf.name, "PA-CF");
        assert_eq!(builtin_material("pc").unwrap(), None);
    }

    #[test]
    fn ids_match_the_materials_in_order() {
        let ids: Vec<String> = builtin().unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, builtin_ids().collect::<Vec<_>>());
    }
}
