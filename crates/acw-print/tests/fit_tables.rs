//! Every built-in printer profile ships a default fit table for every
//! built-in material, marked uncalibrated (F-501, D-07). The tables live
//! in `acw-rules`, keyed by the profile's id, since fit math is the rules
//! engine's (AD-04).

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used)]

use acw_print::builtin_ids;
use acw_rules::fit::{builtin_printers, default_table};

#[test]
fn every_built_in_profile_has_an_uncalibrated_table_per_material() {
    for printer in builtin_ids() {
        for material in acw_rules::builtin_ids() {
            let table = default_table(printer, material)
                .unwrap()
                .unwrap_or_else(|| panic!("{printer} has no default fit table for {material}"));
            assert!(!table.is_calibrated(), "{printer} {material}");
        }
    }
}

#[test]
fn every_default_fit_table_belongs_to_a_built_in_profile() {
    for printer in builtin_printers() {
        assert!(
            builtin_ids().any(|id| id == printer),
            "fit tables for {printer}, which is not a built-in profile"
        );
    }
}
