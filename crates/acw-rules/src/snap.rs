//! Cantilever snap fits (F-503): from the call's layout, the material and
//! the fit table to the numbers a snap fit is built with.
//!
//! A snap fit has two ends, one on each part, and each end is a feature of
//! its own, as a joint's ends are ([`crate::joint`]):
//!
//! - **The hook** is an arm standing on its face, with a hook at its tip.
//!   As the parts go together, the hook rides over the catch's edge and
//!   bends the arm by the hook's undercut; then it springs back into the
//!   catch, and its square underside holds.
//! - **The catch** is the pocket the hook springs into, cut into the face
//!   the arm slides along.
//!
//! The call gives the layout: the arm's length to the hook, its width, the
//! undercut and how often the parts come apart. The rules give the rest
//! (AD-04):
//!
//! | End | Numbers |
//! | --- | --- |
//! | hook | the arm's thickness, so the strain at its root stays within the material's limit; the root's fillets; the hook's lead |
//! | catch | the hook grown by the fit table's clearance on each side, and the undercut grown by it in depth |
//!
//! The arm is Bayer's design 1, a cantilever of constant rectangular
//! cross-section, bent by `y = 0.67 ε l² / h` ("Snap-Fit Joints for
//! Plastics, A Design Guide", Bayer MaterialScience). So the thickest arm
//! whose root stays within the strain limit `ε` is `h = 0.67 ε l² / y`.
//! The strain limit is the strain at which a printed test bar would reach
//! its tensile strength if it stayed elastic: the material's tensile
//! strength over its Young's modulus, the smaller of along and across the
//! layers, so the arm holds however it is printed. Parts that come apart
//! often take 60 % of it, as Bayer's guide asks. The root is filleted with
//! half the arm's thickness, the least Protolabs Network's guide for 3D
//! printed snap fits gives. The hook's lead rises at 30 degrees to the
//! direction it goes in, as in Bayer's worked example.
//!
//! These are agent choices from published practice, made before the first
//! prints (ACW-56, Appendix A, open point 2); the owner can change them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::fit::{FitClass, FitTable};
use crate::hole::FitValue;
use crate::material::Material;
use crate::source::{Source, check_citations, is_word_list};

/// The version of the file layout this crate reads.
pub const SCHEMA_VERSION: u32 = 1;

/// The file, as it ships.
const TEXT: &str = include_str!("../data/snap_fit.toml");
const LABEL: &str = "snap_fit.toml";

/// Bayer's factor for a cantilever of constant rectangular cross-section:
/// its tip moves `y = 0.67 ε l² / h` at a root strain `ε`.
pub const CANTILEVER_FACTOR: f64 = 0.67;

/// The share of the strain limit a snap fit that comes apart often may
/// use (Bayer's guide).
pub const REPEATED_SHARE: f64 = 0.6;

/// The angle of the hook's lead to the direction the arm goes in
/// (Bayer's worked example).
pub const LEAD_DEG: f64 = 30.0;

/// The root's fillet radius per thickness of the arm (Protolabs Network,
/// "How do you design snap-fit joints for 3D printing?").
pub const ROOT_FILLET_PER_THICKNESS: f64 = 0.5;

/// Which end of a snap fit a feature builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapEnd {
    /// The arm with its hook, standing on the face.
    Hook,
    /// The pocket the hook springs into, cut into the face.
    Catch,
}

/// How often the parts of a snap fit come apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapUse {
    /// Put together once, or seldom: the arm may bend to the strain limit.
    Once,
    /// Taken apart and put together often: the arm bends to
    /// [`REPEATED_SHARE`] of the strain limit.
    Repeated,
}

/// The moduli of one material's printed test bars.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moduli {
    /// Young's modulus along the layers.
    pub youngs_xy_mpa: f64,
    /// Young's modulus across the layers.
    pub youngs_z_mpa: f64,
    pub cite: Vec<String>,
}

/// The data the strain limits take, as `data/snap_fit.toml` ships it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapFitRules {
    pub schema_version: u32,
    /// By the material id whose fit tables a material builds with.
    pub moduli: BTreeMap<String, Moduli>,
    #[serde(default)]
    pub sources: BTreeMap<String, Source>,
}

/// The numbers of a hook.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HookSize {
    #[serde(rename = "use")]
    pub use_: SnapUse,
    /// From the face to the hook's underside, as the call gives it.
    pub length_mm: f64,
    /// Across the arm, as the call gives it.
    pub width_mm: f64,
    /// How far the hook stands out from the arm, as the call gives it.
    pub undercut_mm: f64,
    /// The arm's thickness, the way it bends.
    pub thickness_mm: f64,
    /// The radius of the fillets where the arm meets the face, on the side
    /// of the hook and the side away from it.
    pub root_fillet_mm: f64,
    /// How far the hook's lead runs along the arm, beyond its underside.
    pub lead_mm: f64,
    /// The strain the arm's root reaches as the hook rides over the
    /// catch's edge, in percent.
    pub strain_pct: f64,
    /// The id of the material whose strain limit the arm is sized to.
    pub material: String,
}

/// The numbers of a catch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatchSize {
    pub fit: FitClass,
    /// Across the direction the arm goes in.
    pub width_mm: f64,
    /// Along the direction the arm goes in.
    pub length_mm: f64,
    /// Into the face.
    pub depth_mm: f64,
    /// The values of the fit table the numbers use.
    pub uses: Vec<FitValue>,
}

impl SnapFitRules {
    /// Read and check the data in `text`; `label` names the file in errors.
    pub fn parse(label: &str, text: &str) -> Result<Self, Error> {
        let rules: Self = toml::from_str(text).map_err(|e| Error::SnapFit {
            file: label.to_string(),
            message: format!("does not parse: {}", e.message()),
        })?;
        rules.validate(label)?;
        Ok(rules)
    }

    /// The data keeps its layout version and its sources, its keys are
    /// material ids, and every modulus is a finite number above zero.
    pub fn validate(&self, label: &str) -> Result<(), Error> {
        let invalid = |message: String| Error::SnapFit {
            file: label.to_string(),
            message,
        };
        if self.schema_version != SCHEMA_VERSION {
            return Err(invalid(format!(
                "schema_version is {}; this version reads {SCHEMA_VERSION}",
                self.schema_version
            )));
        }
        for (id, m) in &self.moduli {
            if !is_word_list(id, '-') {
                return Err(invalid(format!(
                    "material id {id:?} must be lowercase words joined by hyphens"
                )));
            }
            for (name, mpa) in [
                ("youngs_xy_mpa", m.youngs_xy_mpa),
                ("youngs_z_mpa", m.youngs_z_mpa),
            ] {
                if !(mpa.is_finite() && mpa > 0.0) {
                    return Err(invalid(format!(
                        "moduli.{id}.{name} must be above zero, not {mpa}"
                    )));
                }
            }
        }
        let citations: Vec<(String, &[String])> = self
            .moduli
            .iter()
            .map(|(id, m)| (format!("moduli.{id}"), m.cite.as_slice()))
            .collect();
        check_citations(&self.sources, &citations).map_err(invalid)
    }

    /// The strain a snap fit's arm of `material` may reach at its root, as
    /// a fraction: the tensile strength over Young's modulus, the smaller
    /// of along and across the layers. The moduli are those of the
    /// material whose fit tables `material` builds with.
    pub fn strain_limit(&self, material: &Material) -> Result<f64, Error> {
        let key = material.fit_key();
        let m = self.moduli.get(key).ok_or_else(|| Error::Joint {
            message: format!(
                "material {} has no strain limit for a snap fit's arm: its moduli are known for {}. \
                 The rules hold for rigid plastics, and TPU is an elastomer",
                material.id,
                self.moduli.keys().cloned().collect::<Vec<_>>().join(", ")
            ),
        })?;
        let s = &material.strength;
        Ok((s.tensile_xy_mpa / m.youngs_xy_mpa).min(s.tensile_z_mpa / m.youngs_z_mpa))
    }

    /// The largest strain limit of the materials that come with the app: the
    /// one that allows the thickest arm.
    pub fn largest_limit(&self) -> Result<f64, Error> {
        let limits = crate::builtin()?;
        let limits = limits.iter().filter_map(|m| self.strain_limit(m).ok());
        Ok(limits.fold(0.0, f64::max))
    }
}

/// The data that ships with the app. The file is part of the app, and the
/// tests read it, so an error here means a broken build.
pub fn builtin() -> Result<SnapFitRules, Error> {
    SnapFitRules::parse(LABEL, TEXT)
}

/// A hook on an arm `length_mm` long to its underside and `width_mm`
/// wide, standing `undercut_mm` out from the arm, for parts that come
/// apart as `use_` says, in a material whose strain limit is `limit` (a
/// fraction, from [`SnapFitRules::strain_limit`]) and whose moduli are
/// those of `material`.
///
/// The arm is as thick as the strain limit allows, rounded down to the
/// micrometre so it never passes it. An arm that would come out thicker
/// than it is long is no cantilever, and one thinner than a micrometre
/// cannot be built: both are refused. An arm that is merely too thin to
/// print is left to the print checks, which flag it (F-504, AD-17).
pub fn hook(
    length_mm: f64,
    width_mm: f64,
    undercut_mm: f64,
    use_: SnapUse,
    limit: f64,
    material: &str,
) -> Result<HookSize, Error> {
    let strain = match use_ {
        SnapUse::Once => limit,
        SnapUse::Repeated => REPEATED_SHARE * limit,
    };
    let thickness = down(CANTILEVER_FACTOR * strain * length_mm * length_mm / undercut_mm);
    let bends = || {
        format!(
            "an arm {} mm long that bends {} mm within the strain limit of {material} ({} %)",
            step(length_mm),
            step(undercut_mm),
            pct(strain)
        )
    };
    // h / l = 0.67 ε l / y: a shorter arm or a larger undercut brings it
    // down, a longer arm or a smaller undercut up.
    if thickness > length_mm {
        return Err(Error::Joint {
            message: format!(
                "{} would be {thickness} mm thick, thicker than it is long; a shorter arm or \
                 a larger undercut makes a cantilever",
                bends()
            ),
        });
    }
    if thickness <= 0.0 {
        return Err(Error::Joint {
            message: format!(
                "{} would be thinner than a micrometre; a longer arm or a smaller undercut \
                 makes it thicker",
                bends()
            ),
        });
    }
    Ok(HookSize {
        use_,
        length_mm: step(length_mm),
        width_mm: step(width_mm),
        undercut_mm: step(undercut_mm),
        thickness_mm: thickness,
        root_fillet_mm: step(ROOT_FILLET_PER_THICKNESS * thickness),
        lead_mm: lead(undercut_mm),
        strain_pct: pct(strain),
        material: material.to_string(),
    })
}

/// The catch for a hook `width_mm` wide that stands `undercut_mm` out,
/// with the fit `fit` of `table`: the hook grown by the clearance on each
/// side, and the undercut by the clearance in depth.
pub fn catch(
    width_mm: f64,
    undercut_mm: f64,
    fit: FitClass,
    table: Option<&FitTable>,
) -> Result<CatchSize, Error> {
    let table = table.ok_or_else(|| Error::NoFitTable {
        what: "a snap fit's catch".to_string(),
    })?;
    let c = table.clearance_mm(fit);
    Ok(CatchSize {
        fit,
        width_mm: step(width_mm + 2.0 * c),
        length_mm: step(lead(undercut_mm) + 2.0 * c),
        depth_mm: step(undercut_mm + c),
        uses: vec![fit.into()],
    })
}

/// Where a snap fit's catch lies in the part a hook goes into, when an
/// interface places both ends (F-118). The arm comes down from the
/// interface's plane, with its front flat against a wall of the part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seated {
    /// From the interface's plane down the wall to the near end of the
    /// pocket, where the hook's underside holds.
    pub below_mm: f64,
    /// How far the wall's edge at the plane is cut back, at 45 degrees, for
    /// the fillet at the arm's root.
    pub foot_mm: f64,
}

/// Where `catch` lies for a hook on an arm `length_mm` long that stands
/// `undercut_mm` out, for parts that come apart as `use_` says.
///
/// The fillet of the arm's root grows with the arm's thickness, and that
/// hangs on the material of the other part. The edge is cut back for the
/// thickest arm of any material the app comes with ([`foot_mm`]), so this
/// part stays as it is when the other one is printed in another material.
/// What is left of the wall above the pocket holds the hook, so it is at
/// least as high as the pocket is deep.
pub fn seated(
    length_mm: f64,
    undercut_mm: f64,
    use_: SnapUse,
    catch: &CatchSize,
) -> Result<Seated, Error> {
    let clearance = (catch.length_mm - lead(undercut_mm)) / 2.0;
    let below = step(length_mm - clearance);
    let foot = foot_mm(length_mm, undercut_mm, use_)?;
    if below - foot < catch.depth_mm {
        return Err(Error::Joint {
            message: format!(
                "an arm {} mm long leaves less wall between its foot and its hook than the hook \
                 goes in, {} mm; a longer arm leaves more",
                step(length_mm),
                catch.depth_mm
            ),
        });
    }
    Ok(Seated {
        below_mm: below,
        foot_mm: foot,
    })
}

/// The largest fillet the root of such an arm has at an interface: that of
/// the thickest arm of any material the app comes with. A stronger material
/// of the user's own gets no larger one there.
pub fn foot_mm(length_mm: f64, undercut_mm: f64, use_: SnapUse) -> Result<f64, Error> {
    let strain = builtin()?.largest_limit()?
        * match use_ {
            SnapUse::Once => 1.0,
            SnapUse::Repeated => REPEATED_SHARE,
        };
    let thickest = CANTILEVER_FACTOR * strain * length_mm * length_mm / undercut_mm;
    Ok(step(ROOT_FILLET_PER_THICKNESS * thickest.min(length_mm)))
}

/// How far a lead at [`LEAD_DEG`] runs to rise by `undercut_mm`.
fn lead(undercut_mm: f64) -> f64 {
    step(undercut_mm / LEAD_DEG.to_radians().tan())
}

/// `mm` kept to the micrometre, as hole sizes are.
fn step(mm: f64) -> f64 {
    (mm * 1e3).round() / 1e3
}

/// `mm` kept to the micrometre, rounded down.
fn down(mm: f64) -> f64 {
    // A product that lands just under a whole micrometre stays on it.
    (mm * 1e3 + 1e-9).floor() / 1e3
}

/// A strain as a percentage kept to a thousandth of a percent.
fn pct(strain: f64) -> f64 {
    (strain * 1e5).round() / 1e3
}

#[cfg(test)]
mod tests;
