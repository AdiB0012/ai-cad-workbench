use super::*;

fn target() -> Target {
    let catalog = acw_print::Catalog::builtin().unwrap();
    let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
    catalog.resolve(&selection).unwrap()
}

fn limits() -> Limits {
    Limits::of(&target(), rules().unwrap())
}

#[test]
fn checks_go_by_the_tool_s_names_in_a_fixed_order() {
    let names: Vec<&str> = Check::ALL.iter().map(|c| c.name()).collect();
    assert_eq!(
        names,
        ["overhang", "min_wall", "smallest_feature", "build_volume"]
    );
    for check in Check::ALL {
        assert_eq!(serde_json::to_value(check).unwrap(), json!(check.name()));
        assert_eq!(check.to_string(), check.name());
    }
    assert!(Check::Overhang.needs_worker() && Check::Overhang.runs());
    // The fit in the usable volume reads the rebuild's box (F-802).
    assert!(Check::BuildVolume.runs() && !Check::BuildVolume.needs_worker());
}

#[test]
fn the_limits_come_from_the_rules() {
    assert_eq!(limits().overhang_max_deg, 45.0);
}

#[test]
fn the_worker_gets_the_limits_of_the_checks_it_measures() {
    let all = worker_request(&limits(), &Check::ALL).unwrap();
    assert_eq!(all, json!({ "overhang": { "max_deg": 45.0 } }));
    assert_eq!(worker_request(&limits(), &[Check::BuildVolume]), None);
    assert_eq!(worker_request(&limits(), &[]), None);
}

#[test]
fn an_overhang_past_the_limit_warns_with_its_faces() {
    let answer = json!({ "part": "p", "overhang": {
        "angle_deg": 90.0, "faces": ["slab.start", "a.side", "slab.start"], "unnamed": 1 } });
    let [result] = read_answer(&limits(), &[Check::Overhang], &answer)
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(result.check, Check::Overhang);
    assert_eq!(result.status, Status::Warn);
    assert_eq!(result.angle_deg, Some(90.0));
    assert_eq!(result.limit_deg, Some(45.0));
    // Sorted, and each once.
    assert_eq!(
        result.faces.as_deref(),
        Some(&["a.side".to_string(), "slab.start".into()][..])
    );
    assert_eq!(result.value_mm, None);
}

#[test]
fn an_overhang_at_the_limit_passes() {
    for angle in [0.0, 45.0, 45.0 + ANGLE_SLACK_DEG / 2.0] {
        let answer = json!({ "overhang": { "angle_deg": angle, "faces": [] } });
        let results = read_answer(&limits(), &Check::ALL, &answer).unwrap();
        assert_eq!(results.len(), 1, "only the worker's checks");
        assert_eq!(results[0].status, Status::Pass, "{angle}");
    }
    let answer = json!({ "overhang": { "angle_deg": 45.001, "faces": [] } });
    let results = read_answer(&limits(), &[Check::Overhang], &answer).unwrap();
    assert_eq!(results[0].status, Status::Warn);
}

#[test]
fn an_answer_that_lacks_what_a_check_needs_is_refused() {
    let wanted = [Check::Overhang];
    for (answer, why) in [
        (json!({}), "has no overhang"),
        (
            json!({ "overhang": { "faces": [] } }),
            "gives no overhang angle_deg",
        ),
        (
            json!({ "overhang": { "angle_deg": "90", "faces": [] } }),
            "gives no overhang angle_deg",
        ),
        (
            json!({ "overhang": { "angle_deg": 90.0 } }),
            "lists no faces",
        ),
        (
            json!({ "overhang": { "angle_deg": 90.0, "faces": [3] } }),
            "lists a face that is not a name",
        ),
    ] {
        let err = read_answer(&limits(), &wanted, &answer).unwrap_err();
        assert_eq!(err, Error::Answer(why.into()), "{answer}");
        assert!(err.to_string().starts_with("the geometry worker's answer "));
    }
}

/// A rebuild result whose bodies span the boxes `boxes`, each from its
/// min to its max corner.
fn rebuilt(boxes: &[([f64; 3], [f64; 3])]) -> Value {
    let bodies: Map<String, Value> = boxes
        .iter()
        .enumerate()
        .map(|(i, (min, max))| {
            let body = json!({ "volume_mm3": 1.0, "bbox_mm": { "min": min, "max": max } });
            (format!("b{i}"), body)
        })
        .collect();
    json!({ "bodies": bodies })
}

/// The build_volume result of a part whose box is `size` from the origin.
fn fit(target: &Target, size: [f64; 3]) -> CheckResult {
    let [result] = core_results(target, &rebuilt(&[([0.0; 3], size)]), &Check::ALL)
        .unwrap()
        .try_into()
        .unwrap();
    result
}

#[test]
fn a_part_inside_the_usable_volume_passes_with_its_box_and_the_limits() {
    let result = fit(&target(), [120.0, 80.0, 20.0]);
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        json!({ "check": "build_volume", "status": "pass",
                "size_mm": [120.0, 80.0, 20.0], "usable_mm": [256.0, 256.0, 250.0] })
    );
}

#[test]
fn a_part_past_the_plate_fails_with_the_excess_per_axis() {
    // AC-14: a part that grows past the P1's 256 mm is flagged with the
    // excess along each axis, 0 along those that fit.
    let result = fit(&target(), [268.0, 80.0, 255.5]);
    assert_eq!(result.check, Check::BuildVolume);
    assert_eq!(result.status, Status::Fail);
    assert_eq!(result.excess_mm, Some(vec![12.0, 0.0, 5.5]));
    assert_eq!(result.size_mm, Some(vec![268.0, 80.0, 255.5]));
    assert_eq!(result.usable_mm, Some(vec![256.0, 256.0, 250.0]));
    assert_eq!((result.zones, result.turned), (None, None));
}

#[test]
fn a_length_at_its_limit_fits_in_spite_of_rounding() {
    let at = fit(
        &target(),
        [230.0, 228.0, 250.0 + acw_print::volume::SLACK_MM / 2.0],
    );
    assert_eq!(at.status, Status::Pass);
    assert_eq!(at.excess_mm, None);
    let past = fit(&target(), [230.0, 228.0, 250.001]);
    assert_eq!(past.status, Status::Fail);
    let excess = past.excess_mm.unwrap();
    assert!((excess[2] - 0.001).abs() < 1e-9, "{excess:?}");
}

#[test]
fn a_box_with_no_place_clear_of_the_cutter_corner_warns_with_the_zone() {
    // The P1's filament-cutter corner takes 18 x 28 mm of the plate: a box
    // of 250 x 250 mm fits the limits but every place reaches into it. Its
    // outline may still clear the corner, so it is no failure.
    let result = fit(&target(), [250.0, 250.0, 10.0]);
    assert_eq!(result.status, Status::Warn);
    assert_eq!(
        result.zones,
        Some(vec!["Filament cutter stopper".to_string()])
    );
    assert_eq!(result.excess_mm, None);
    assert_eq!(result.size_mm, Some(vec![250.0, 250.0, 10.0]));
}

#[test]
fn a_box_that_fits_only_turned_passes_and_says_so() {
    let mut wide = target();
    wide.printer.usable.x_mm = 300.0;
    wide.printer.usable.exclusion_zones.clear();
    let result = fit(&wide, [200.0, 280.0, 10.0]);
    assert_eq!(result.status, Status::Pass);
    assert_eq!(result.turned, Some(true));
    assert_eq!(result.usable_mm, Some(vec![300.0, 256.0, 250.0]));
    // Too big as modeled, turned it meets only the cutter corner.
    let mut long = target();
    long.printer.usable.x_mm = 300.0;
    let result = fit(&long, [250.0, 290.0, 10.0]);
    assert_eq!(result.status, Status::Warn);
    assert_eq!(result.turned, Some(true));
    assert_eq!(
        result.zones,
        Some(vec!["Filament cutter stopper".to_string()])
    );
    assert_eq!(result.excess_mm, None);
    // Too big either way round, the excess is given as modeled.
    let result = fit(&wide, [200.0, 310.0, 10.0]);
    assert_eq!(result.status, Status::Fail);
    assert_eq!(result.excess_mm, Some(vec![0.0, 54.0, 0.0]));
}

#[test]
fn the_box_spans_every_body_wherever_they_sit() {
    let two = rebuilt(&[
        ([-150.0, 0.0, 0.0], [-10.0, 40.0, 5.0]),
        ([10.0, -20.0, 0.0], [130.0, 20.0, 30.0]),
    ]);
    let [result] = core_results(&target(), &two, &[Check::BuildVolume])
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(result.status, Status::Fail);
    assert_eq!(result.size_mm, Some(vec![280.0, 60.0, 30.0]));
    assert_eq!(result.excess_mm, Some(vec![24.0, 0.0, 0.0]));
}

#[test]
fn a_part_with_no_body_has_nothing_to_check() {
    // Standard parts are no body of the part (F-401).
    for rebuilt in [
        json!({ "bodies": {} }),
        json!({ "bodies": {}, "standard_parts": { "screws": {} } }),
    ] {
        let err = core_results(&target(), &rebuilt, &Check::ALL).unwrap_err();
        assert_eq!(err, Error::NoBody);
        assert_eq!(err.to_string(), "the part has no body to check");
    }
}

#[test]
fn a_rebuild_without_a_box_is_refused_with_what_it_lacks() {
    for (rebuilt, why) in [
        (json!({}), "lists no bodies"),
        (
            json!({ "bodies": { "main": {} } }),
            "gives body \"main\" no bbox_mm min",
        ),
        (
            json!({ "bodies": { "main": { "bbox_mm": { "min": [0, 0, 0], "max": [1, 1] } } } }),
            "gives body \"main\" no bbox_mm max",
        ),
        (
            json!({ "bodies": { "main": { "bbox_mm": { "min": [5, 0, 0], "max": [1, 1, 1] } } } }),
            "which has no size",
        ),
    ] {
        let err = core_results(&target(), &rebuilt, &[Check::BuildVolume]).unwrap_err();
        assert!(matches!(err, Error::Rebuilt(_)), "{err:?}");
        assert!(err.to_string().contains(why), "{err} lacks {why}");
    }
}

#[test]
fn only_the_core_checks_asked_for_run() {
    // Worker checks are not the core's, and the rebuild is not read.
    let results = core_results(&target(), &json!({}), &[Check::Overhang]).unwrap();
    assert!(results.is_empty());
    assert!(core_results(&target(), &json!({}), &[]).unwrap().is_empty());
}

#[test]
fn the_worst_status_decides_a_part_s_badge() {
    let pass = CheckResult::new(Check::Overhang, Status::Pass);
    let warn = CheckResult::new(Check::MinWall, Status::Warn);
    let fail = CheckResult::new(Check::SmallestFeature, Status::Fail);
    assert_eq!(worst(&[]), None);
    assert_eq!(worst(std::slice::from_ref(&pass)), Some(Status::Pass));
    assert_eq!(worst(&[pass.clone(), warn.clone()]), Some(Status::Warn));
    assert_eq!(worst(&[fail, pass, warn]), Some(Status::Fail));
}

#[test]
fn a_build_volume_result_reads_back_as_it_was_written() {
    let result = CheckResult {
        size_mm: Some(vec![250.0, 250.0, 10.0]),
        usable_mm: Some(vec![256.0, 256.0, 250.0]),
        zones: Some(vec!["Filament cutter stopper".into()]),
        turned: Some(true),
        ..CheckResult::new(Check::BuildVolume, Status::Warn)
    };
    let text = serde_json::to_value(&result).unwrap();
    assert_eq!(
        text,
        json!({ "check": "build_volume", "status": "warn", "size_mm": [250.0, 250.0, 10.0],
                "usable_mm": [256.0, 256.0, 250.0], "zones": ["Filament cutter stopper"],
                "turned": true })
    );
    assert_eq!(serde_json::from_value::<CheckResult>(text).unwrap(), result);
}

#[test]
fn a_result_reads_back_as_it_was_written() {
    let result = CheckResult {
        angle_deg: Some(60.0),
        limit_deg: Some(45.0),
        faces: Some(vec!["bar.side[e1]".into()]),
        ..CheckResult::new(Check::Overhang, Status::Warn)
    };
    let text = serde_json::to_value(&result).unwrap();
    assert_eq!(
        text,
        json!({ "check": "overhang", "status": "warn", "angle_deg": 60.0, "limit_deg": 45.0,
                "faces": ["bar.side[e1]"] })
    );
    assert_eq!(serde_json::from_value::<CheckResult>(text).unwrap(), result);
}

#[test]
fn kept_results_follow_the_version_and_the_limits() {
    let limits = limits();
    let a = Kept::key("v1", Check::Overhang, &limits);
    assert_eq!(a, Kept::key("v1", Check::Overhang, &limits));
    assert_ne!(a, Kept::key("v2", Check::Overhang, &limits));
    let tighter = Limits {
        overhang_max_deg: 40.0,
    };
    assert_ne!(a, Kept::key("v1", Check::Overhang, &tighter));

    let mut kept: Kept = Kept::default();
    let pass = CheckResult::new(Check::Overhang, Status::Pass);
    kept.put(a.clone(), Ok(pass.clone()), 0);
    kept.put("crashed".into(), Err("the worker crashed".into()), 0);
    assert_eq!(kept.get(&a), Some(Ok(pass)));
    assert_eq!(kept.get("crashed"), Some(Err("the worker crashed".into())));
    assert_eq!(kept.get("never"), None);
}

#[test]
fn the_oldest_kept_result_goes_first() {
    let mut kept: Kept = Kept::default();
    let pass = || Ok(CheckResult::new(Check::Overhang, Status::Pass));
    for i in 0..KEPT {
        kept.put(format!("k{i}"), pass(), 0);
    }
    // Using k0 again keeps it; k1 is now the oldest.
    assert!(kept.get("k0").is_some());
    kept.put("new".into(), pass(), 0);
    assert!(kept.get("k0").is_some());
    assert!(kept.get("k1").is_none());
    // More room keeps more.
    kept.put("more".into(), pass(), KEPT + 1);
    assert!(kept.get("k2").is_some());
}
