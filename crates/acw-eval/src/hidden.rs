//! The hidden checks (spec section 10): measured by code on the project as
//! it was saved after the round, never by the model and never shown to
//! it (AD-18).
//!
//! The runner reads the project's files into a command path of its own,
//! with the same geometry worker, so a check sees what a user who opens
//! the project would see. The measurements are the core's: Verify's for
//! sizes, holes and print checks, `measure` for the box, `mass_properties`
//! for the volume, `check_printability` for one check. The diameter a hole
//! by kind must have comes from the rules engine and the part's fit table
//! in `targets.lock` (F-503, AD-13), never from the task file.

use std::path::Path;
use std::sync::Arc;

use acw_core::fits::Fits;
use acw_core::{ProjectState, Transactions};
use acw_store::session::load_state;
use acw_store::{Project, layout};
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::{Depth, Status};
use acw_tools::{CommandPath, CoreExecutor, Registry};
use acw_workers::Supervisor;
use serde_json::{Value, json};

use acw_app::geometry::WorkerGeometry;

use crate::report::Finding;
use crate::task::{Check, HoleKind, PartName};

/// How far a measured hole's diameter may be from the one it should have:
/// the kernel's rounding, far below what a print shows (NF-21).
const HOLE_SLACK_MM: f64 = 0.01;

/// A check's name in the report, such as `hole clearance M3`.
pub fn name(check: &Check) -> String {
    match check {
        Check::Parts { count } => format!("parts {count}"),
        Check::Box { mm, .. } => format!("box {} x {} x {} mm", mm[0], mm[1], mm[2]),
        Check::Size {
            axis,
            min_mm,
            max_mm,
            ..
        } => format!("size {} {min_mm} to {max_mm} mm", axis.name()),
        Check::Volume { mm3, .. } => format!("volume {mm3} mm³"),
        Check::Hole {
            hole_kind,
            size,
            diameter_mm,
            count,
            ..
        } => {
            let what = match (size, diameter_mm) {
                (Some(size), _) => size.clone(),
                (None, Some(d)) => format!("{d} mm"),
                (None, None) => String::new(),
            };
            format!("hole {} {what} x{count}", hole_kind.name())
        }
        Check::Feature { feature, count, .. } => format!("feature {feature} x{count}"),
        Check::ChecksPass { .. } => "checks_pass".into(),
        Check::FitsTarget { .. } => "fits_target".into(),
        Check::PrintCheck { check, status, .. } => format!("print_check {check} {status}"),
    }
}

/// Measures `checks` on the project saved in `root`.
pub fn measure(
    checks: &[Check],
    root: &Path,
    supervisor: &Arc<Supervisor>,
    runtime: &tokio::runtime::Handle,
) -> Vec<Finding> {
    let state = match Project::open(root).and_then(|p| load_state(&p)) {
        Ok(state) => state,
        Err(err) => {
            return checks
                .iter()
                .map(|c| Finding::fail(name(c), format!("the saved project does not open: {err}")))
                .collect();
        }
    };
    let geometry = WorkerGeometry::new(Arc::clone(supervisor), runtime.clone())
        .with_meshes(&layout::mesh_dir(root));
    let mut measurer = Measurer {
        path: CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(geometry),
            Transactions::new(state.clone(), 1),
        ),
        state,
    };
    checks.iter().map(|c| measurer.check(c)).collect()
}

struct Measurer {
    path: CommandPath,
    state: ProjectState,
}

/// What one part showed: what was measured, or why it failed.
type Shown = Result<String, String>;

impl Measurer {
    fn check(&mut self, check: &Check) -> Finding {
        let title = name(check);
        if let Check::Parts { count } = check {
            let parts = self.parts();
            return if parts.len() == *count {
                Finding::pass(
                    title,
                    format!("{} part(s): {}", parts.len(), parts.join(", ")),
                )
            } else {
                Finding::fail(
                    title,
                    format!("{} part(s): {}", parts.len(), parts.join(", ")),
                )
            };
        }
        let which = match check {
            Check::Parts { .. } => &None,
            Check::Box { part, .. }
            | Check::Size { part, .. }
            | Check::Volume { part, .. }
            | Check::Hole { part, .. }
            | Check::Feature { part, .. }
            | Check::ChecksPass { part }
            | Check::FitsTarget { part }
            | Check::PrintCheck { part, .. } => part,
        };
        let parts = match self.resolve(which) {
            Ok(parts) => parts,
            Err(why) => return Finding::fail(title, why),
        };
        let mut failures = Vec::new();
        for part in &parts {
            match self.on_part(check, part) {
                Ok(detail) => return Finding::pass(title, format!("{part}: {detail}")),
                Err(why) => failures.push(format!("{part}: {why}")),
            }
        }
        Finding::fail(title, failures.join("; "))
    }

    fn parts(&self) -> Vec<String> {
        self.state.part_ids().map(str::to_string).collect()
    }

    /// The parts a check is about: the only part, a named one, or every
    /// one for `*`.
    fn resolve(&self, which: &PartName) -> Result<Vec<String>, String> {
        let parts = self.parts();
        match which.as_deref() {
            None if parts.len() == 1 => Ok(parts),
            None => Err(format!(
                "the check is about the only part, and the project has {}: {}",
                parts.len(),
                parts.join(", ")
            )),
            Some("*") if !parts.is_empty() => Ok(parts),
            Some("*") => Err("the project has no part".into()),
            Some(name) if parts.iter().any(|p| p == name) => Ok(vec![name.to_string()]),
            Some(name) => Err(format!(
                "there is no part {name:?}; the parts are {}",
                parts.join(", ")
            )),
        }
    }

    fn on_part(&mut self, check: &Check, part: &str) -> Shown {
        match check {
            Check::Parts { .. } => Ok(String::new()),
            Check::Box { mm, tol_mm, .. } => self.boxed(part, *mm, *tol_mm),
            Check::Size {
                axis,
                min_mm,
                max_mm,
                ..
            } => self.verify(json!({
                "id": "hidden", "kind": "size", "part": part, "axis": axis.name(),
                "min_mm": min_mm, "max_mm": max_mm,
            })),
            Check::Volume { mm3, tol_pct, .. } => self.volume(part, *mm3, *tol_pct),
            Check::Hole {
                hole_kind,
                size,
                diameter_mm,
                count,
                ..
            } => self.holes(part, *hole_kind, size.as_deref(), *diameter_mm, *count),
            Check::Feature {
                feature,
                count,
                with,
                ..
            } => {
                let found = self
                    .features(part)
                    .into_iter()
                    .filter(|f| f["type"] == feature.as_str() && f["suppressed"] != true)
                    .filter(|f| with.iter().all(|(k, v)| &f[k] == v))
                    .count();
                if found >= *count {
                    Ok(format!("{found} {feature} feature(s)"))
                } else {
                    Err(format!(
                        "{found} {feature} feature(s), and {count} are needed"
                    ))
                }
            }
            Check::ChecksPass { .. } => {
                self.verify(json!({ "id": "hidden", "kind": "checks_pass", "part": part }))
            }
            Check::FitsTarget { .. } => {
                self.verify(json!({ "id": "hidden", "kind": "fits_target", "part": part }))
            }
            Check::PrintCheck { check, status, .. } => {
                let read = self.read(
                    "check_printability",
                    json!({ "part": part, "checks": [check] }),
                )?;
                let result = read["results"]
                    .as_array()
                    .and_then(|r| r.iter().find(|r| r["check"] == check.as_str()))
                    .ok_or_else(|| format!("check_printability gave no {check} result"))?;
                if result["status"] == status.as_str() {
                    Ok(format!("{check} {status}"))
                } else {
                    Err(format!("{check} is {}: {result}", result["status"]))
                }
            }
        }
    }

    /// A read tool on the saved model.
    fn read(&mut self, tool: &str, input: Value) -> Result<Value, String> {
        let envelope = self.path.core_read(tool, &input);
        if envelope.ok {
            Ok(Value::Object(envelope.measure))
        } else {
            Err(envelope
                .error
                .map_or_else(|| format!("{tool} failed"), |e| e.message.clone()))
        }
    }

    /// One assertion, measured by Verify as a plan's would be (AD-18).
    fn verify(&mut self, assertion: Value) -> Shown {
        let plan: SubmitPlanInput = serde_json::from_value(json!({
            "steps": ["the hidden check"],
            "assertions": [assertion],
        }))
        .map_err(|e| format!("the check does not make an assertion: {e}"))?;
        let verdict = self.path.verify(&plan, Depth::Full, None);
        let Some(found) = verdict.checks.first() else {
            return Err("Verify measured nothing".into());
        };
        let said = found
            .measured_mm
            .map(|m| format!("measured {}", round(m)))
            .into_iter()
            .chain(found.detail.clone())
            .collect::<Vec<_>>()
            .join(", ");
        match found.status {
            Status::Passed => Ok(if said.is_empty() {
                "passed".into()
            } else {
                said
            }),
            Status::Failed => Err(said),
            Status::Pending | Status::Unchecked => Err(format!("not checked: {said}")),
        }
    }

    fn boxed(&mut self, part: &str, want: [f64; 3], tol_mm: f64) -> Shown {
        let read = self.read("measure", json!({ "part": part, "what": "bbox" }))?;
        let size: Vec<f64> = read["bbox_mm"]["size"]
            .as_array()
            .map(|s| s.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        if size.len() != 3 {
            return Err(format!("measure gave no box: {read}"));
        }
        let mut have = size.clone();
        have.sort_by(f64::total_cmp);
        let mut want = want.to_vec();
        want.sort_by(f64::total_cmp);
        let shown = format!(
            "{} x {} x {} mm",
            round(size[0]),
            round(size[1]),
            round(size[2])
        );
        if have.iter().zip(&want).all(|(h, w)| (h - w).abs() <= tol_mm) {
            Ok(shown)
        } else {
            Err(format!("the box is {shown}"))
        }
    }

    fn volume(&mut self, part: &str, want: f64, tol_pct: f64) -> Shown {
        let read = self.read("mass_properties", json!({ "part": part }))?;
        let have = read["volume_mm3"]
            .as_f64()
            .ok_or_else(|| format!("mass_properties gave no volume: {read}"))?;
        let shown = format!("{} mm³", round(have));
        if (have - want).abs() <= want.abs() * tol_pct / 100.0 {
            Ok(shown)
        } else {
            Err(format!("the volume is {shown}"))
        }
    }

    /// The part's features, as its graph holds them.
    fn features(&self, part: &str) -> Vec<Value> {
        self.state
            .part(part)
            .and_then(|g| g["features"].as_array().cloned())
            .unwrap_or_default()
    }

    /// The holes of a kind the part has, each feature's measured by Verify
    /// against the diameter it must have.
    fn holes(
        &mut self,
        part: &str,
        kind: HoleKind,
        size: Option<&str>,
        diameter_mm: Option<f64>,
        count: usize,
    ) -> Shown {
        let want = match (kind.rules(), size, diameter_mm) {
            (None, _, Some(d)) => d,
            (Some(rules), Some(size), _) => self.fit_diameter(part, rules, size)?,
            _ => return Err("the check names no size or diameter".into()),
        };
        let features = self.features(part);
        let candidates: Vec<&Value> = features
            .iter()
            .filter(|f| f["suppressed"] != true)
            .filter(|f| match kind {
                HoleKind::Plain => {
                    (f["type"] == "hole" && f["kind"] == "plain")
                        || (f["type"] == "extrude" && f["operation"] == "cut")
                }
                _ => f["type"] == "hole" && f["kind"] == kind.name(),
            })
            .collect();
        let mut made = 0;
        let mut notes = Vec::new();
        for feature in candidates {
            let id = feature["id"].as_str().unwrap_or_default().to_string();
            let mut assertion = json!({
                "id": "hidden", "kind": "hole", "part": part, "feature": id,
                "min_mm": want - HOLE_SLACK_MM, "max_mm": want + HOLE_SLACK_MM,
            });
            if kind != HoleKind::Plain {
                assertion["hole_kind"] = kind.name().into();
                assertion["size"] = size.unwrap_or_default().into();
            }
            match self.verify(assertion) {
                Ok(_) => made += self.copies(&features, feature),
                Err(why) => notes.push(format!("{id}: {why}")),
            }
        }
        let shown = format!(
            "{made} hole(s) of {} mm{}",
            round(want),
            if notes.is_empty() {
                String::new()
            } else {
                format!(" (others: {})", notes.join("; "))
            }
        );
        if made >= count {
            Ok(shown)
        } else {
            Err(format!("{shown}, and {count} are needed"))
        }
    }

    /// The diameter the rules engine gives a hole of `kind` and `size` with
    /// the part's fit table (F-503, AD-13).
    fn fit_diameter(
        &self,
        part: &str,
        kind: acw_rules::hole::HoleKind,
        size: &str,
    ) -> Result<f64, String> {
        let table = match Fits::of_part(&self.state, part) {
            Fits::Table { table, .. } => table,
            Fits::Missing(why) => return Err(why),
        };
        let parts = acw_rules::standard::builtin().map_err(|e| e.to_string())?;
        acw_rules::hole::hole(parts, kind, size, &table)
            .map(|h| h.diameter_mm)
            .map_err(|e| e.to_string())
    }

    /// How many holes `feature` makes in the part: one per point or
    /// circle, times the copies of the patterns and mirrors that repeat
    /// it.
    fn copies(&self, features: &[Value], feature: &Value) -> usize {
        let id = feature["id"].as_str().unwrap_or_default();
        let sketch_entities = |sketch: &str, kind: &str| {
            features
                .iter()
                .find(|f| f["id"] == sketch && f["type"] == "sketch")
                .and_then(|s| s["entities"].as_array())
                .map_or(0, |e| e.iter().filter(|e| e.get(kind).is_some()).count())
        };
        let own = match feature["type"].as_str() {
            Some("hole") => match &feature["at"] {
                Value::Array(points) => points.len(),
                Value::Object(at) => at
                    .get("sketch")
                    .and_then(Value::as_str)
                    .map_or(0, |s| sketch_entities(s, "point")),
                _ => 0,
            },
            _ => feature["profile"]
                .as_str()
                .map_or(0, |s| sketch_entities(s, "circle")),
        };
        let mut total = own;
        for repeat in features.iter().filter(|f| f["suppressed"] != true) {
            let repeats = repeat["features"]
                .as_array()
                .is_some_and(|ids| ids.iter().any(|i| i == id));
            if !repeats {
                continue;
            }
            match repeat["type"].as_str() {
                Some("pattern") => {
                    let times = repeat["linear"]["count"]
                        .as_u64()
                        .or_else(|| repeat["polar"]["count"].as_u64())
                        .unwrap_or(1);
                    total *= usize::try_from(times).unwrap_or(1);
                }
                Some("mirror") => total *= 2,
                _ => {}
            }
        }
        total
    }
}

/// A length as the report shows it: to a thousandth.
fn round(mm: f64) -> f64 {
    (mm * 1000.0).round() / 1000.0
}
