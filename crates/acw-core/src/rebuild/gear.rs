//! A gear's request (F-410): the rules engine draws its teeth and sizes its
//! bore, and the worker gets the outline finished (AD-04).

use serde_json::{Value, json};

use acw_rules::feedback::FitBasis;
use acw_rules::gear::{self, GearSize, GearSpec};

use crate::error::Error;
use crate::fits::FitSize;
use crate::graph::{Count, Gear, GearBore, Operation};
use crate::names::{FaceName, Role, Tail};
use crate::units::Dimension;

use super::{Resolver, operation, to_nm, to_um};

/// The bore of a gear as the worker gets it.
struct Bore {
    diameter_mm: f64,
    across_flat_mm: Option<f64>,
}

impl<'g> Resolver<'g> {
    /// A gear (F-410): printed with its body, or a reference beside the
    /// bodies when it is bought.
    ///
    /// The worker builds the outline, its width and the bore. The teeth, the
    /// module and what else names the gear are for the checks and for
    /// `gear_mesh`, which read the request.
    pub(super) fn gear(&mut self, f: &'g Gear) -> Result<Value, Error> {
        let id = f.id.as_str();
        let spec = self.gear_spec(f)?;
        let refused = |err| self.gear_refused(f, err);
        let size = spec.size().map_err(refused)?;
        let tip = spec.tip_mm().map_err(refused)?;
        let outline = spec.outline().map_err(refused)?;
        let width = self.positive(id, "width", &f.width)?;
        let body = self.gear_body(f)?;
        let mut out = self.stands(id, "gear", (&f.on, &f.at, &f.turn, &f.offset), f.reverse)?;
        match body {
            Some((body, op)) => {
                if op == Operation::Add
                    && let Some(face) = out["on"].get("face")
                    && !self.on_standard(face)
                {
                    self.lies_on(id, "on.face", face, body)?;
                }
                out["body"] = json!(body);
                out["operation"] = json!(operation(op));
            }
            None => out["bought"] = json!(true),
        }
        out["teeth"] = json!(spec.teeth);
        out["module_mm"] = json!(spec.module_mm);
        out["pressure_deg"] = json!(spec.pressure_deg);
        out["thinned_mm"] = json!(spec.thinned_mm);
        out["tip_mm"] = json!(tip);
        out["tip_d_mm"] = json!(to_um(size.tip_d_mm));
        out["width_mm"] = json!(width);
        out["outline"] = super::outline_json(&outline.moved(|[x, y]| [to_nm(x), to_nm(y)]));
        if let Some(bore) = &f.bore {
            let bore = self.gear_bore(f, bore, &size)?;
            let mut sent = json!({ "diameter_mm": bore.diameter_mm });
            if let Some(across) = bore.across_flat_mm {
                sent["across_flat_mm"] = json!(across);
            }
            out["bore"] = sent;
        } else {
            self.no_correction(id, "a gear without a bore", f.fit_correction.as_ref())?;
        }
        Ok(out)
    }

    /// The tooth form a gear asks for.
    fn gear_spec(&self, f: &Gear) -> Result<GearSpec, Error> {
        let id = f.id.as_str();
        let teeth = self.whole_number(id, "teeth", &f.teeth)?;
        let module_mm = match (&f.module, &f.diametral_pitch) {
            (Some(module), None) => self.positive(id, "module", module)?,
            (None, Some(pitch)) => {
                let n = self.whole_number(id, "diametral_pitch", pitch)?;
                if n < 1.0 {
                    let message = format!("a diametral pitch counts teeth, so it is not {n}");
                    return Err(self.bad_count(id, "diametral_pitch", pitch, message));
                }
                gear::module_of(n)
            }
            (Some(_), Some(_)) => {
                return Err(self.slip(
                    id,
                    "module",
                    "a gear takes a module or a diametral pitch, not both",
                ));
            }
            (None, None) => {
                return Err(self.slip(
                    id,
                    "module",
                    "a gear needs its pitch: a module such as 1 mm, or a diametral pitch such \
                     as 48",
                ));
            }
        };
        let pressure_deg = match &f.pressure_angle {
            Some(angle) => self.quantity(id, "pressure_angle", angle, Dimension::ANGLE)?,
            None => gear::PRESSURE_ANGLE_DEG,
        };
        let thinned_mm = match &f.backlash {
            Some(backlash) => self.quantity(id, "backlash", backlash, Dimension::LENGTH)?,
            None => 0.0,
        };
        Ok(GearSpec {
            // Past any gear, which the rules engine then refuses.
            teeth: teeth.clamp(0.0, f64::from(u32::MAX)) as u32,
            module_mm,
            pressure_deg,
            thinned_mm,
        })
    }

    /// The rules engine's refusal of a gear, at the field it is about.
    fn gear_refused(&self, f: &Gear, err: acw_rules::Error) -> Error {
        let id = f.id.as_str();
        let message = err.to_string();
        let acw_rules::Error::Gear { field, .. } = err else {
            return self.error(id, "", message);
        };
        let (field, source): (&str, Option<&str>) = match field {
            "teeth" => ("teeth", expression(&f.teeth)),
            "module" => match &f.diametral_pitch {
                Some(pitch) => ("diametral_pitch", expression(pitch)),
                None => ("module", f.module.as_deref()),
            },
            "pressure_angle" => (field, f.pressure_angle.as_deref()),
            "backlash" => (field, f.backlash.as_deref()),
            "across_flat" => (
                "bore.across_flat",
                f.bore.as_ref().and_then(|b| b.across_flat.as_deref()),
            ),
            other => (other, None),
        };
        match source {
            Some(source) => self.out_of_range(id, field, source, message),
            None => self.slip(id, field, message),
        }
    }

    /// The body a printed gear makes or joins, or none for a bought one,
    /// which works on no body, as a component.
    fn gear_body(&mut self, f: &'g Gear) -> Result<Option<(&'g str, Operation)>, Error> {
        let id = f.id.as_str();
        if f.bought {
            if f.body.is_some() || f.operation.is_some() {
                let field = if f.body.is_some() {
                    "body"
                } else {
                    "operation"
                };
                return Err(self.error(
                    id,
                    field,
                    format!(
                        "a bought gear is a reference and belongs to no body; leave {field} out"
                    ),
                ));
            }
            self.standard.insert(id);
            return Ok(None);
        }
        let op = match f.operation {
            Some(op @ (Operation::New | Operation::Add)) => op,
            Some(_) => {
                return Err(self.slip(
                    id,
                    "operation",
                    "a gear makes a new body or adds to one: `new` or `add`",
                ));
            }
            None => {
                return Err(self.slip(id, "operation", "a printed gear is `new` or `add`"));
            }
        };
        let body = self.solid(id, f.body.as_deref(), op)?;
        Ok(Some((body, op)))
    }

    /// The bore for the gear's shaft: grown by the fit in a printed gear,
    /// and as wide as the shaft in a bought one.
    fn gear_bore(
        &mut self,
        f: &'g Gear,
        bore: &'g GearBore,
        size: &GearSize,
    ) -> Result<Bore, Error> {
        let id = f.id.as_str();
        let shaft = self.positive(id, "bore.diameter", &bore.diameter)?;
        let across = match &bore.across_flat {
            Some(across) => Some(self.positive(id, "bore.across_flat", across)?),
            None => None,
        };
        let made = if f.bought {
            if bore.fit.is_some() {
                return Err(self.error(
                    id,
                    "bore.fit",
                    "a bought gear comes with its bore; leave fit out",
                ));
            }
            self.no_correction(id, "a bought gear", f.fit_correction.as_ref())?;
            gear::flat_fits(shaft, across).map_err(|e| self.gear_refused(f, e))?;
            Bore {
                diameter_mm: to_um(shaft),
                across_flat_mm: across.map(to_um),
            }
        } else {
            let fit = bore.fit.unwrap_or(crate::graph::FitClass::Sliding);
            let (target, table) = self.table(id, "bore", "a gear's bore")?;
            let sized = |table: &_| {
                gear::bore(shaft, across, fit, table).map_err(|e| self.gear_refused(f, e))
            };
            let mut made = sized(table)?;
            let mut basis = FitBasis::bore(&made, table);
            let own = self.own_fit(id, f.fit_correction.as_ref(), &basis, Some(shaft), table)?;
            if let Some(per_side) = own.per_side {
                let table = table.with_value(basis.value, basis.at_mm, per_side);
                made = sized(&table)?;
                basis = FitBasis::bore(&made, &table);
            }
            let sent = Bore {
                diameter_mm: made.diameter_mm,
                across_flat_mm: made.across_flat_mm,
            };
            self.fit_point(id, "gear", None, basis, Some(shaft), own);
            self.took(id, target, table, own, FitSize::Bore(made));
            sent
        };
        if made.diameter_mm >= size.root_d_mm {
            return Err(self.at_odds(
                id,
                "bore.diameter",
                &[&bore.diameter],
                format!(
                    "the bore is {} mm wide, and the teeth of this gear start at {} mm; it needs \
                     more teeth or a coarser pitch for this shaft",
                    made.diameter_mm,
                    to_um(size.root_d_mm)
                ),
            ));
        }
        Ok(made)
    }

    /// A gear's names (Appendix B, 4.3): its two faces, the sides of its
    /// teeth, and its bore with the flat of a shaft that has one.
    pub(super) fn gear_faces(f: &Gear, name: &FaceName) -> Result<(), String> {
        let made = match (&name.key, &name.tail) {
            (None, Tail::Role(Role::Start | Role::End | Role::Teeth)) => true,
            (None, Tail::Role(Role::Bore)) => f.bore.is_some(),
            (None, Tail::Role(Role::Flat)) => {
                f.bore.as_ref().is_some_and(|b| b.across_flat.is_some())
            }
            _ => false,
        };
        if made {
            return Ok(());
        }
        Err(match &f.bore {
            None => "a gear without a bore makes start, end and teeth",
            Some(GearBore {
                across_flat: None, ..
            }) => "this gear makes start, end, teeth and bore",
            Some(_) => "this gear makes start, end, teeth, bore and flat",
        }
        .into())
    }
}

/// The expression a count is given by, if it is no plain number.
fn expression(count: &Count) -> Option<&str> {
    match count {
        Count::Number(_) => None,
        Count::Expr(source) => Some(source),
    }
}
