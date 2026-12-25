//! The fit-test coupon's request (F-501, NF-09).
//!
//! `golden/fit-coupon/requests/fit_coupon.json` holds the request the app
//! sends the geometry worker for the coupon. The first test keeps it equal
//! to what the app makes from the rules engine's steps; the worker's golden
//! test (`workers/tests/test_golden.py`) rebuilds it and compares the solids,
//! and `workers/tests/test_coupon.py` measures its holes and exports it. Run
//! with `ACW_UPDATE_GOLDEN=1` to write the file instead, then check the diff.
//!
//! The last test saves the coupon through the real geometry worker, as
//! the wizard does. It needs the worker's Python in `ACW_PYTHON`, like
//! `tests/rebuild.rs`:
//!
//! ```text
//! ACW_PYTHON=target/python-runtime/python/bin/python3 \
//!     cargo test -p acw-app --test coupon -- --ignored
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use acw_app::calibration::{COUPON_FORMAT, Coupons};
use acw_app::coupon;
use acw_app::geometry::{Exporter, with_app_cache, worker_spec};
use acw_print::VolumeVerdict;
use acw_rules::fit::COUPON;
use acw_workers::Supervisor;
use serde_json::Value;

#[test]
fn the_coupon_gives_the_checked_in_request() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../golden/fit-coupon/requests")
        .join(format!("{}.json", coupon::PART));
    let mut text = serde_json::to_string_pretty(&coupon::request(&COUPON).unwrap()).unwrap();
    text.push('\n');
    if std::env::var("ACW_UPDATE_GOLDEN").is_ok_and(|v| v == "1") {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &text).unwrap();
        return;
    }
    let stored = fs::read_to_string(&path).unwrap_or_default();
    assert!(
        stored == text,
        "{} is out of date: run with ACW_UPDATE_GOLDEN=1 and check the diff",
        path.display()
    );
}

/// The solids' boxes are the ones the worker's golden test compares.
#[test]
fn the_coupon_fits_every_built_in_printer() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../golden/fit-coupon/expected")
        .join(format!("{}.json", coupon::PART));
    let built: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let bodies = built["bodies"].as_object().unwrap();
    let ends = |corner: &'static str, axis: usize| {
        bodies
            .values()
            .map(move |body| body["bbox_mm"][corner][axis].as_f64().unwrap())
    };
    let size = [0, 1, 2].map(|axis| {
        ends("max", axis).fold(f64::MIN, f64::max) - ends("min", axis).fold(f64::MAX, f64::min)
    });
    for printer in acw_print::builtin().unwrap() {
        let fit = printer.usable.fit(size);
        assert_eq!(fit.verdict, VolumeVerdict::Fits, "{}", printer.id);
        assert!(
            printer.usable.spot_on_plate(size[0], size[1]).is_some(),
            "{}",
            printer.id
        );
    }
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_wizard_saves_the_coupon_through_the_real_worker() {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let scratch = tempfile::tempdir().unwrap();
    let app_cache = scratch.path().join("app-cache");
    let runtime = tauri::async_runtime::handle().inner().clone();
    let supervisor = {
        let _entered = runtime.enter();
        let mut spec = with_app_cache(worker_spec(PathBuf::from(python), None), &app_cache);
        // The first call waits for the kernel to load.
        spec.call_limit = Duration::from_secs(180);
        Arc::new(Supervisor::new([spec]))
    };
    let coupons = Coupons::default();
    coupons.set(Exporter::new(Arc::clone(&supervisor), Some(&app_cache)));
    let target = scratch.path().join("chosen").join("fit-coupon.3mf");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    let saved = runtime.block_on(coupons.save(target.clone())).unwrap();
    let data = fs::read(&target).unwrap();
    assert_eq!(saved.bytes, data.len() as u64);
    // The worker wrote only to the app's .cache/export, under the file's hash.
    let cached: Vec<_> = fs::read_dir(app_cache.join(".cache").join("export"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(cached.len(), 1);
    assert!(cached[0].ends_with(&format!(".{COUPON_FORMAT}")));
    // A 3MF is a zip with the model in it; the worker's own tests read the
    // model (workers/tests/test_coupon.py).
    assert!(data.starts_with(b"PK\x03\x04"));
    assert!(data.windows(16).any(|w| w == b"3D/3dmodel.model"));
    // A second save gives the same bytes (NF-09).
    let again = scratch.path().join("chosen").join("again.3mf");
    runtime.block_on(coupons.save(again.clone())).unwrap();
    assert_eq!(fs::read(&again).unwrap(), data);
    runtime.block_on(supervisor.shutdown());
}
