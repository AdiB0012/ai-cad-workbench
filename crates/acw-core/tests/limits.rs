//! ACW-25 (F-102, NF-21): inputs at and past the limits fail cleanly.
//!
//! Each test here comes from a review finding on the first version: deep
//! nesting and long dependency chains must not overflow the stack, a loop
//! is reported on every parameter in it, and every message says what is
//! wrong in plain words.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use acw_core::expr::{self, MAX_DEPTH, MAX_SOURCE_LEN};
use acw_core::params::MAX_LOOP_SHOWN;
use acw_core::{Dimension, Error, ParameterSet, Quantity};

/// A chain `p0 = 1 mm`, `p1 = p0 + 1 mm`, … of `len` parameters.
fn chain(len: usize) -> ParameterSet {
    let mut params = ParameterSet::new();
    params.set("p0", "1 mm").unwrap();
    for i in 1..len {
        params
            .set(&format!("p{i}"), &format!("p{} + 1 mm", i - 1))
            .unwrap();
    }
    params
}

fn is_parse_error(result: Result<acw_core::Expr, Error>) -> bool {
    matches!(result, Err(Error::Parse { .. }))
}

#[test]
fn deep_brackets_are_refused_not_a_stack_overflow() {
    let deep = format!("{}1{}", "(".repeat(400), ")".repeat(400));
    assert!(deep.len() <= MAX_SOURCE_LEN);
    let err = expr::parse(&deep).unwrap_err();
    assert!(
        err.to_string().contains("nests more than 64 levels"),
        "{err}"
    );

    // Just inside the limit still parses: each bracket opens one level, and
    // the number inside it one more.
    let ok = format!(
        "{}1{}",
        "(".repeat(MAX_DEPTH - 1),
        ")".repeat(MAX_DEPTH - 1)
    );
    assert!(expr::parse(&ok).is_ok());
}

#[test]
fn long_minus_runs_and_nested_calls_are_refused() {
    assert!(is_parse_error(expr::parse(&format!(
        "{}1",
        "-".repeat(500)
    ))));
    let calls = format!("{}1{}", "abs(".repeat(200), ")".repeat(200));
    assert!(is_parse_error(expr::parse(&calls)));
}

#[test]
fn very_long_input_is_refused_before_it_is_read() {
    // Far past any stack: the length check stops it first.
    let huge = format!("{}1", "-".repeat(100_000));
    let err = expr::parse(&huge).unwrap_err();
    assert!(err.to_string().contains("at most 1000 characters"), "{err}");

    // The limit holds at the parameter level too.
    let mut params = ParameterSet::new();
    assert!(params.set("x", &huge).is_err());
    assert!(params.is_empty());
}

#[test]
fn a_long_flat_sum_still_parses_and_evaluates() {
    // Within the length limit, a long sum is a loop, not deep nesting.
    let terms = vec!["1 mm"; 140].join(" + ");
    assert!(terms.len() <= MAX_SOURCE_LEN);
    let value = expr::parse(&terms).unwrap().eval(&|_| None).unwrap();
    assert_eq!(value, Quantity::length_mm(140.0));
}

#[test]
fn a_long_dependency_chain_evaluates_without_recursion() {
    let params = chain(20_000);
    let e = params.evaluate();
    assert!(e.is_ok());
    assert_eq!(e.value("p19999").unwrap().display(), "20000.00 mm");
}

#[test]
fn dependents_of_a_long_chain_are_found_quickly() {
    let params = chain(5_000);
    let start = Instant::now();
    let dependents = params.dependents("p0");
    let took = start.elapsed();
    // p0 itself and every parameter after it.
    assert_eq!(dependents.len(), 5_000);
    assert!(dependents.contains("p0") && dependents.contains("p4999"));
    // Linear work; the quadratic version took many seconds here. The bound
    // is loose so a slow CI machine does not fail it.
    assert!(took < Duration::from_secs(2), "took {took:?}");
}

#[test]
fn every_parameter_in_a_loop_reports_the_loop() {
    // a uses b and c, both use d, and d uses a: one loop through two paths.
    let mut params = ParameterSet::new();
    params.set("a", "b + c").unwrap();
    params.set("b", "d").unwrap();
    params.set("c", "d").unwrap();
    params.set("d", "a").unwrap();
    params.set("after", "a * 2").unwrap();
    let e = params.evaluate();

    for member in ["a", "b", "c", "d"] {
        match e.errors.get(member) {
            Some(Error::Cycle { path }) => {
                assert_eq!(path.first().map(String::as_str), Some(member));
                assert_eq!(path.last().map(String::as_str), Some(member));
            }
            other => panic!("{member}: expected a loop, got {other:?}"),
        }
    }
    // The shortest loop from a: a → b → d → a, by name order.
    assert_eq!(
        e.errors["a"].to_string(),
        "parameters depend on each other: a → b → d → a"
    );
    // Outside the loop, a user of it is told which input failed.
    assert_eq!(
        e.errors.get("after"),
        Some(&Error::Upstream { failed: "a".into() })
    );
}

#[test]
fn huge_values_show_in_scientific_form_not_inf() {
    let shown = Quantity::length_mm(1e307).display();
    assert_eq!(shown, "1.00e307 mm");
    assert_eq!(Quantity::length_mm(-2.5e20).display(), "-2.50e20 mm");
    // Below the switch, the usual two decimals.
    assert_eq!(Quantity::length_mm(123_456.789).display(), "123456.79 mm");
}

#[test]
fn the_square_root_of_a_negative_value_says_so() {
    let err = expr::parse("sqrt(-4 mm^2)")
        .unwrap()
        .eval(&|_| None)
        .unwrap_err();
    assert_eq!(err.to_string(), "sqrt(): needs a value of 0 or more");

    let mut params = ParameterSet::new();
    params.set("area", "-4 mm^2").unwrap();
    params.set("side", "sqrt(area)").unwrap();
    let e = params.evaluate();
    assert_eq!(
        e.errors["side"].to_string(),
        "sqrt(): needs a value of 0 or more"
    );
    assert!(
        e.value("area")
            .is_some_and(|a| a.dimension == Dimension::AREA)
    );
}

#[test]
fn a_long_ring_is_found_once_and_shown_short() {
    // r0 uses r1, r1 uses r2, …, and the last uses r0: one loop of 20 000.
    let len = 20_000;
    let mut params = ParameterSet::new();
    for i in 0..len {
        params
            .set(&format!("r{i}"), &format!("r{} + 1 mm", (i + 1) % len))
            .unwrap();
    }
    let start = Instant::now();
    let e = params.evaluate();
    let took = start.elapsed();
    assert_eq!(e.errors.len(), len);
    assert!(took < Duration::from_secs(5), "took {took:?}");

    // Every member names a loop that starts and ends with it, cut short.
    assert_eq!(
        e.errors["r5"].to_string(),
        "parameters depend on each other: \
         r5 → r6 → r7 → r8 → r9 → r10 → r11 → r12 → … → r5"
    );
    for (name, error) in &e.errors {
        let Error::Cycle { path } = error else {
            panic!("{name}: {error:?}");
        };
        assert_eq!(path.len(), MAX_LOOP_SHOWN + 2, "{name}");
        assert_eq!(path.first(), Some(name));
        assert_eq!(path.last(), Some(name));
    }
}

#[test]
fn a_short_loop_is_shown_in_full() {
    let mut params = ParameterSet::new();
    params.set("a", "b").unwrap();
    params.set("b", "a").unwrap();
    assert_eq!(
        params.evaluate().errors["b"].to_string(),
        "parameters depend on each other: b → a → b"
    );
}
