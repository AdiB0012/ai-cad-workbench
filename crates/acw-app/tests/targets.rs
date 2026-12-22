//! What the target picker offers (F-800). The UI's mocked core offers the
//! same choices from a checked-in file; run with `ACW_UPDATE_GOLDEN=1` to
//! write it, then check the diff.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use acw_app::target::TargetChoices;
use acw_core::ProjectState;
use acw_print::Catalog;

#[test]
fn the_ui_mock_offers_the_core_s_printers_and_materials() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/core/mock-targets.json");
    let choices = TargetChoices::of(&Catalog::builtin().unwrap(), &ProjectState::default());
    let mut text = serde_json::to_string_pretty(&choices).unwrap();
    text.push('\n');
    if std::env::var("ACW_UPDATE_GOLDEN").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let stored = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        stored == text,
        "{} is out of date: run with ACW_UPDATE_GOLDEN=1 and check the diff",
        path.display()
    );
}
