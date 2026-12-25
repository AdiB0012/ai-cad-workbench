//! Settings > Printers and calibration (F-501).
//!
//! The section shows the fit table of each printer and built-in material:
//! the default, with the sources of its values, until the user calibrates
//! that pair. An imported printer shows the default of the built-in one it
//! falls back to (F-500). The wizard then saves the fit-test coupon as a 3MF, takes the
//! user's report of how the printed peg and a 6 mm steel pin fit each hole,
//! and shows the table the report gives. Every number comes from the rules
//! engine (AD-04): the window only shows them, and sends the report back.
//! The library database keeps each calibrated table, so it outlasts the
//! session; a pair without one uses its default.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use acw_print::PrinterProfile;
use acw_rules::fit::{self, COUPON, CouponReport, FitTable};
use acw_store::{CalibrationRow, Library};
use acw_tools::ErrorCode;
use serde::Serialize;

use crate::geometry::Exporter;
use crate::workbench::Failure;

/// The format the wizard saves the coupon in: one file that keeps the
/// plate, the peg and the key apart, which every slicer opens (AC-04).
pub const COUPON_FORMAT: &str = "3mf";
/// The name the save dialog suggests.
pub const COUPON_FILE: &str = "fit-coupon.3mf";

/// Saves the fit-test coupon, through the geometry worker. It is kept
/// apart from the workbench: building the coupon takes seconds, and no
/// other command waits for it (NF-05).
#[derive(Default)]
pub struct Coupons {
    exporter: OnceLock<Exporter>,
}

/// What the window learns of a saved coupon: no path, which it chose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedCoupon {
    pub bytes: u64,
}

impl Coupons {
    /// Set once the geometry worker's supervisor runs; a second call
    /// changes nothing.
    pub fn set(&self, exporter: Exporter) {
        let _ = self.exporter.set(exporter);
    }

    /// Builds the coupon from the rules engine's steps and writes it as a
    /// 3MF to `target`, which the user picked.
    pub async fn save(&self, target: PathBuf) -> Result<SavedCoupon, Failure> {
        let exporter = self.exporter.get().ok_or_else(|| {
            Failure::new(
                "no_geometry",
                "the geometry worker did not start in this session",
            )
        })?;
        let request = crate::coupon::request(&COUPON)
            .map_err(|err| Failure::new("coupon_failed", err.to_string()))?;
        // The export has the rebuild's time limit, and a stopped AI turn
        // kills the worker's running call, this one too.
        let file = exporter
            .export(&request, COUPON_FORMAT)
            .await
            .map_err(|err| {
                let detail = if err.code == ErrorCode::LimitExceeded {
                    format!(
                        "the geometry worker stopped before the coupon was written, at its time \
                         limit or because a turn was stopped; save it again ({})",
                        err.message
                    )
                } else {
                    err.message.clone()
                };
                Failure::new("coupon_failed", detail)
            })?;
        let bytes = tauri::async_runtime::spawn_blocking(move || std::fs::copy(&file, &target))
            .await
            .map_err(|err| Failure::new("io", err.to_string()))?
            .map_err(|err| Failure::new("io", err.to_string()))?;
        Ok(SavedCoupon { bytes })
    }
}

/// The calibrated tables the library keeps, by printer and material: the
/// table, or why its row cannot be read.
pub type Calibrated = BTreeMap<(String, String), Result<FitTable, String>>;

/// Reads every calibration the library keeps. The rules engine checks
/// each row; a row it refuses is listed with why, and its pair uses the
/// default table.
pub fn load(library: &Library) -> Result<Calibrated, Failure> {
    Ok(library
        .calibrations()?
        .into_iter()
        .map(|row| {
            let table = FitTable::kept_from_toml(&row.printer, &row.material, &row.toml)
                .map_err(|err| err.to_string());
            ((row.printer, row.material), table)
        })
        .collect())
}

/// Puts back what the library held for a printer and a material before a
/// table was kept that is not used after all: `row`, or nothing.
pub fn put_back(
    library: &Library,
    printer: &str,
    material: &str,
    row: Option<&CalibrationRow>,
) -> Result<(), Failure> {
    match row {
        Some(row) => library.save_calibration(row)?,
        None => library.remove_calibration(printer, material)?,
    }
    Ok(())
}

/// Keeps a calibrated table, or one corrected from a print, in the library,
/// in place of the pair's last.
pub fn keep(library: &Library, table: &FitTable) -> Result<(), Failure> {
    let row = CalibrationRow {
        printer: table.printer.clone(),
        material: table.material.clone(),
        toml: table
            .to_toml()
            .map_err(|err| Failure::new("calibration_invalid", err.to_string()))?,
    };
    library.save_calibration(&row)?;
    Ok(())
}

/// The section's slice: what the window lists, and each pair's table.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FitsView {
    pub printers: Vec<Named>,
    pub materials: Vec<Named>,
    /// One per printer and material, printers first, in the lists' order.
    pub tables: Vec<TableView>,
    /// The coupon the wizard prints, for the report's columns.
    pub coupon: CouponView,
    /// Why the built-in data could not be read; a broken build.
    pub error: Option<Failure>,
    /// Why the library's calibrations could not be read. The default
    /// tables show all the same.
    pub library_error: Option<Failure>,
}

impl Default for FitsView {
    /// The default tables before the library opens: what a new workbench
    /// shows. The built-in data is read once.
    fn default() -> Self {
        static BUILT_IN: OnceLock<FitsView> = OnceLock::new();
        BUILT_IN
            .get_or_init(|| match acw_print::builtin() {
                Ok(printers) => view(&printers, &Calibrated::new(), None),
                Err(err) => FitsView {
                    error: Some(Failure::new("fits", err.to_string())),
                    ..view(&[], &Calibrated::new(), None)
                },
            })
            .clone()
    }
}

/// A printer or a built-in material: its id and the name the window shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// One fit table, in mm per side.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TableView {
    pub printer: String,
    pub material: String,
    pub calibrated: bool,
    /// A default table corrected from the user's prints (F-904): the values
    /// no print showed are still the default's.
    pub corrected: bool,
    /// The built-in printer whose default table this is, by name, where it
    /// is not the printer's own: an imported printer has none (F-500).
    pub default_of: Option<String>,
    pub press_mm: f64,
    pub sliding_mm: f64,
    pub loose_mm: f64,
    pub hole_shrink_mm: f64,
    /// Where a default table's values come from; empty once calibrated.
    pub sources: Vec<SourceView>,
    /// Why the library's calibration of this pair cannot be read, while
    /// the default stands in for it.
    pub unreadable: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceView {
    pub title: String,
    pub url: String,
}

/// The coupon's steps, in mm per side, and the peg's diameter.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CouponView {
    pub steps_mm: Vec<f64>,
    pub peg_mm: f64,
}

impl TableView {
    fn of(table: &FitTable, sources: Vec<SourceView>) -> Self {
        Self {
            printer: table.printer.clone(),
            material: table.material.clone(),
            calibrated: table.is_calibrated(),
            corrected: table.calibration == fit::Calibration::Corrected,
            default_of: None,
            press_mm: table.press_mm,
            sliding_mm: table.sliding_mm,
            loose_mm: table.loose_mm,
            hole_shrink_mm: table.hole_shrink_mm,
            sources,
            unreadable: None,
        }
    }
}

/// The slice, from the printers, the built-in data and the calibrated
/// tables.
pub fn view(
    printers: &[PrinterProfile],
    calibrated: &Calibrated,
    library_error: Option<Failure>,
) -> FitsView {
    let coupon = CouponView {
        steps_mm: COUPON.steps_mm.to_vec(),
        peg_mm: COUPON.peg_mm,
    };
    match lists(printers, calibrated) {
        Ok((printers, materials, tables)) => FitsView {
            printers,
            materials,
            tables,
            coupon,
            error: None,
            library_error,
        },
        Err(err) => FitsView {
            printers: Vec::new(),
            materials: Vec::new(),
            tables: Vec::new(),
            coupon,
            error: Some(Failure::new("fits", err.to_string())),
            library_error,
        },
    }
}

type Lists = (Vec<Named>, Vec<Named>, Vec<TableView>);

fn lists(
    printers: &[PrinterProfile],
    calibrated: &Calibrated,
) -> Result<Lists, Box<dyn std::error::Error>> {
    let materials: Vec<Named> = acw_rules::builtin()?
        .into_iter()
        .map(|m| Named {
            id: m.id,
            name: m.name,
        })
        .collect();
    let mut tables = Vec::new();
    for printer in printers {
        let defaults = fit::builtin_fits(printer.fit_key())?
            .ok_or_else(|| format!("no default fit table for {}", printer.id))?;
        let default_of = match printer.fit_key() {
            own if own == printer.id => None,
            other => acw_print::builtin_profile(other)?.map(|p| p.name),
        };
        for material in &materials {
            let key = (printer.id.clone(), material.id.clone());
            let (unreadable, corrected) = match calibrated.get(&key) {
                Some(Ok(table)) if table.is_calibrated() => {
                    tables.push(TableView::of(table, Vec::new()));
                    continue;
                }
                // The values no print corrected are the default's, so its
                // sources show too (F-904).
                Some(Ok(table)) => (None, Some(table.clone())),
                Some(Err(why)) => (Some(why.clone()), None),
                None => (None, None),
            };
            let table = corrected
                .or_else(|| defaults.table(&material.id))
                .ok_or_else(|| {
                    format!("no default fit table for {} {}", printer.id, material.id)
                })?;
            let cited = defaults
                .materials
                .get(&material.id)
                .map(|t| {
                    let mut keys: Vec<&String> = [&t.press, &t.sliding, &t.loose, &t.hole_shrink]
                        .iter()
                        .flat_map(|v| v.cite.iter())
                        .collect();
                    keys.sort();
                    keys.dedup();
                    keys
                })
                .unwrap_or_default();
            let sources = cited
                .into_iter()
                .filter_map(|key| defaults.sources.get(key))
                .map(|s| SourceView {
                    title: s.title.clone(),
                    url: s.url.clone(),
                })
                .collect();
            tables.push(TableView {
                printer: printer.id.clone(),
                default_of: default_of.clone(),
                unreadable,
                ..TableView::of(&table, sources)
            });
        }
    }
    let printers = printers
        .iter()
        .map(|p| Named {
            id: p.id.clone(),
            name: p.name.clone(),
        })
        .collect();
    Ok((printers, materials, tables))
}

/// The table a coupon report gives for one of the `printers` and a
/// built-in material, or why the report is refused
/// (`calibration_invalid`).
pub fn preview(
    printers: &[PrinterProfile],
    printer: &str,
    material: &str,
    report: &CouponReport,
) -> Result<FitTable, Failure> {
    let unknown = |what: &str, id: &str| {
        Failure::new("calibration_invalid", format!("there is no {what} {id:?}"))
    };
    if !printers.iter().any(|p| p.id == printer) {
        return Err(unknown("printer", printer));
    }
    acw_rules::builtin_material(material)
        .map_err(|err| Failure::new("fits", err.to_string()))?
        .ok_or_else(|| unknown("built-in material", material))?;
    fit::calibrate(printer, material, &COUPON, report)
        .map_err(|err| Failure::new("calibration_invalid", err.to_string()))
}

/// The preview as the window shows it.
pub fn preview_view(table: &FitTable) -> TableView {
    TableView::of(table, Vec::new())
}

#[cfg(test)]
mod tests {
    use acw_rules::fit::StepFit::{Loose, NoFit, Press, Sliding};

    use super::*;

    fn printers() -> Vec<PrinterProfile> {
        acw_print::builtin().unwrap()
    }

    /// A printer a slicer's preset gave, which falls back to the P1P's
    /// default fits.
    fn imported() -> PrinterProfile {
        let mut printer = crate::printers::tests::from_slicer("Workshop");
        printer.id = "user-workshop".into();
        printer.fit_printer = Some("bambu-lab-p1p".into());
        printer
    }

    fn report() -> CouponReport {
        CouponReport {
            peg: vec![NoFit, NoFit, Press, Press, Sliding, Sliding, Loose, Loose],
            steel: vec![NoFit, NoFit, NoFit, Press, Sliding, Sliding, Loose, Loose],
        }
    }

    #[test]
    fn every_printer_and_material_has_a_default_table_with_its_sources() {
        let view = view(&printers(), &Calibrated::new(), None);
        assert_eq!(view.error, None);
        assert_eq!(view.printers.len(), acw_print::builtin_ids().count());
        assert_eq!(view.materials.len(), acw_rules::builtin_ids().count());
        assert_eq!(
            view.tables.len(),
            view.printers.len() * view.materials.len()
        );
        for table in &view.tables {
            assert!(!table.calibrated);
            assert!(!table.sources.is_empty(), "{table:?}");
            assert!(table.sources.iter().all(|s| s.url.starts_with("https://")));
        }
        assert_eq!(view.coupon.steps_mm, COUPON.steps_mm);
        assert_eq!(view.coupon.peg_mm, COUPON.peg_mm);
    }

    #[test]
    fn a_calibrated_pair_shows_its_table_without_sources() {
        let table = preview(&printers(), "bambu-lab-p1s", "petg", &report()).unwrap();
        let mut calibrated = Calibrated::new();
        calibrated.insert(("bambu-lab-p1s".into(), "petg".into()), Ok(table.clone()));
        let view = view(&printers(), &calibrated, None);
        let shown: Vec<_> = view.tables.iter().filter(|t| t.calibrated).collect();
        assert_eq!(shown, [&preview_view(&table)]);
        assert!(shown[0].sources.is_empty());
        // The other printer's PETG keeps its default.
        assert!(
            view.tables
                .iter()
                .any(|t| t.printer == "bambu-lab-p1p" && t.material == "petg" && !t.calibrated)
        );
    }

    #[test]
    fn an_imported_printer_shows_another_ones_defaults_until_it_is_calibrated() {
        let mut printers = printers();
        printers.push(imported());
        let table = |view: &FitsView, printer: &str| {
            let mut tables = view.tables.iter();
            let found = tables.find(|t| t.printer == printer && t.material == "petg");
            found.unwrap().clone()
        };
        let before = view(&printers, &Calibrated::new(), None);
        assert_eq!(before.printers[2].name, "Workshop");
        let shown = table(&before, "user-workshop");
        assert_eq!(shown.default_of.as_deref(), Some("Bambu Lab P1P"));
        let p1p = table(&before, "bambu-lab-p1p");
        assert_eq!(p1p.default_of, None);
        assert_eq!(
            shown,
            TableView {
                printer: "user-workshop".into(),
                default_of: shown.default_of.clone(),
                ..p1p.clone()
            }
        );

        let own = preview(&printers, "user-workshop", "petg", &report()).unwrap();
        let mut calibrated = Calibrated::new();
        calibrated.insert(("user-workshop".into(), "petg".into()), Ok(own.clone()));
        let after = view(&printers, &calibrated, None);
        assert_eq!(table(&after, "user-workshop"), preview_view(&own));
        assert_eq!(table(&after, "bambu-lab-p1p"), p1p);
    }

    #[test]
    fn the_library_keeps_a_calibration_and_refuses_a_broken_row() {
        let library = Library::in_memory().unwrap();
        let table = preview(&printers(), "bambu-lab-p1s", "petg", &report()).unwrap();
        keep(&library, &table).unwrap();
        library
            .save_calibration(&CalibrationRow {
                printer: "bambu-lab-p1p".into(),
                material: "pla".into(),
                toml: "press_mm = 1".into(),
            })
            .unwrap();
        let calibrated = load(&library).unwrap();
        assert_eq!(
            calibrated.get(&("bambu-lab-p1s".into(), "petg".into())),
            Some(&Ok(table.clone()))
        );
        let broken = calibrated
            .get(&("bambu-lab-p1p".into(), "pla".into()))
            .unwrap()
            .as_ref()
            .unwrap_err();
        assert!(broken.contains("is not a fit table"), "{broken}");

        // The broken pair shows its default, and says why.
        let view = view(&printers(), &calibrated, None);
        let pla = view
            .tables
            .iter()
            .find(|t| t.printer == "bambu-lab-p1p" && t.material == "pla")
            .unwrap();
        assert!(!pla.calibrated);
        assert!(!pla.sources.is_empty());
        assert_eq!(pla.unreadable.as_deref(), Some(broken.as_str()));
        let petg = view
            .tables
            .iter()
            .find(|t| t.printer == "bambu-lab-p1s" && t.material == "petg")
            .unwrap();
        assert_eq!(petg, &preview_view(&table));

        // A second calibration of a pair replaces the first.
        let mut looser = report();
        looser.peg = vec![NoFit, Press, Sliding, Sliding, Loose, Loose, Loose, Loose];
        let again = preview(&printers(), "bambu-lab-p1s", "petg", &looser).unwrap();
        keep(&library, &again).unwrap();
        assert_eq!(
            load(&library)
                .unwrap()
                .get(&("bambu-lab-p1s".into(), "petg".into())),
            Some(&Ok(again))
        );
    }

    #[test]
    fn a_report_gives_the_rules_engine_s_table() {
        let table = preview(&printers(), "bambu-lab-p1p", "pla", &report()).unwrap();
        assert_eq!(
            table,
            fit::calibrate("bambu-lab-p1p", "pla", &COUPON, &report()).unwrap()
        );
        assert_eq!(
            (
                table.press_mm,
                table.sliding_mm,
                table.loose_mm,
                table.hole_shrink_mm
            ),
            (0.10, 0.20, 0.30, 0.20)
        );
    }

    #[test]
    fn unknown_pairs_and_broken_reports_are_refused() {
        for (printer, material) in [("prusa-mk4", "pla"), ("bambu-lab-p1s", "wood")] {
            let err = preview(&printers(), printer, material, &report()).unwrap_err();
            assert_eq!(err.code, "calibration_invalid");
            assert!(err.detail.starts_with("there is no "), "{}", err.detail);
        }
        let mut short = report();
        short.peg.pop();
        let err = preview(&printers(), "bambu-lab-p1s", "pla", &short).unwrap_err();
        assert_eq!(err.code, "calibration_invalid");
        assert!(err.detail.contains("7 fits"), "{}", err.detail);
    }
}
