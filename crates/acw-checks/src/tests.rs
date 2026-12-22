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
    for check in [Check::Overhang, Check::MinWall, Check::SmallestFeature] {
        assert!(check.needs_worker() && check.runs(), "{check}");
    }
    assert!(!Check::BuildVolume.runs());
}

/// The limits of a target that holds no print settings, as an imported
/// printer does.
fn no_line_width() -> Limits {
    let mut target = target();
    target.printer.print_defaults.clear();
    Limits::of(&target, rules().unwrap())
}

#[test]
fn the_limits_come_from_the_rules_the_material_and_the_nozzle() {
    let limits = limits();
    assert_eq!(limits.overhang_max_deg, 45.0);
    assert_eq!(limits.wall_max_lean_deg, 45.0);
    // PLA's two perimeters of the P1S's 0.42 mm line, at a 0.4 mm nozzle.
    let min_wall = limits.min_wall_mm.clone().unwrap();
    assert!((min_wall - 0.84).abs() < 1e-12, "{min_wall}");
    assert_eq!(limits.smallest_feature_mm, 0.4);
    assert_eq!(limits.unknown(Check::MinWall), None);
}

#[test]
fn a_minimum_wall_without_a_line_width_is_not_known_and_says_why() {
    let limits = no_line_width();
    let why = limits.unknown(Check::MinWall).unwrap();
    assert!(why.contains("line width of the Bambu Lab P1S"), "{why}");
    assert!(why.contains("set_target refresh"), "{why}");
    assert_eq!(limits.unknown(Check::SmallestFeature), None);
    assert_eq!(limits.for_worker(Check::MinWall), None);
}

#[test]
fn the_worker_gets_the_limits_of_the_checks_it_measures() {
    let all = worker_request(&limits(), &Check::ALL).unwrap();
    assert_eq!(all["overhang"], json!({ "max_deg": 45.0 }));
    assert_eq!(
        all["smallest_feature"],
        json!({ "min_mm": 0.4, "max_lean_deg": 45.0 })
    );
    assert_eq!(all["min_wall"]["max_lean_deg"], json!(45.0));
    assert_eq!(all.as_object().unwrap().len(), 3);
    assert_eq!(worker_request(&limits(), &[Check::BuildVolume]), None);
    assert_eq!(worker_request(&limits(), &[]), None);
    // A check that cannot run asks the worker for nothing.
    let some = worker_request(&no_line_width(), &Check::ALL).unwrap();
    assert!(some.get("min_wall").is_none());
}

fn walls(min_wall: f64, smallest: f64) -> Value {
    json!({
        "overhang": { "angle_deg": 0.0, "faces": [] },
        "min_wall": { "thinnest_mm": min_wall, "faces": ["rib.side[a]"], "unnamed": 0 },
        "smallest_feature": { "thinnest_mm": smallest, "faces": [], "unnamed": 0 },
    })
}

#[test]
fn a_wall_under_its_perimeters_warns_and_one_under_the_nozzle_fails() {
    let wanted = [Check::MinWall, Check::SmallestFeature];
    let results = read_answer(&limits(), &wanted, &walls(0.6, 0.6)).unwrap();
    assert_eq!(results[0].check, Check::MinWall);
    assert_eq!(results[0].status, Status::Warn);
    assert_eq!(results[0].value_mm, Some(0.6));
    assert!((results[0].limit_mm.unwrap() - 0.84).abs() < 1e-12);
    assert_eq!(
        results[0].faces.as_deref(),
        Some(&["rib.side[a]".to_string()][..])
    );
    assert_eq!(results[1].check, Check::SmallestFeature);
    assert_eq!(results[1].status, Status::Pass);
    assert_eq!(results[1].limit_mm, Some(0.4));

    let results = read_answer(&limits(), &wanted, &walls(0.3, 0.3)).unwrap();
    assert_eq!(results[1].status, Status::Fail);
    // At the limit, and with no wall at all, passes.
    let at = read_answer(
        &limits(),
        &wanted,
        &walls(0.84, 0.4 - LENGTH_SLACK_MM / 2.0),
    )
    .unwrap();
    assert_eq!(at[0].status, Status::Pass);
    assert_eq!(at[1].status, Status::Pass);
    let none = json!({ "min_wall": { "thinnest_mm": null, "faces": [] },
                       "smallest_feature": { "thinnest_mm": null, "faces": [] } });
    let none = read_answer(&limits(), &wanted, &none).unwrap();
    assert_eq!(none[0].status, Status::Pass);
    assert_eq!(none[0].value_mm, None);
}

#[test]
fn a_wall_answer_that_lacks_its_thickness_is_refused() {
    for answer in [
        json!({ "smallest_feature": { "faces": [] } }),
        json!({ "smallest_feature": { "thinnest_mm": -1.0, "faces": [] } }),
        json!({ "smallest_feature": { "thinnest_mm": "0.3", "faces": [] } }),
    ] {
        let err = read_answer(&limits(), &[Check::SmallestFeature], &answer).unwrap_err();
        assert_eq!(
            err,
            Error::Answer("gives no smallest_feature thinnest_mm".into())
        );
    }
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
        let mut answer = walls(1.0, 1.0);
        answer["overhang"]["angle_deg"] = json!(angle);
        let results = read_answer(&limits(), &Check::ALL, &answer).unwrap();
        assert_eq!(results.len(), 3, "only the worker's checks");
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

#[test]
fn no_core_check_runs_in_this_version() {
    let rebuilt = json!({ "bodies": {} });
    assert!(core_results(&target(), &rebuilt, &Check::ALL).is_empty());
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
        ..limits.clone()
    };
    assert_ne!(a, Kept::key("v1", Check::Overhang, &tighter));
    // A wall check follows its own limits only.
    let wall = Kept::key("v1", Check::MinWall, &limits);
    assert_eq!(wall, Kept::key("v1", Check::MinWall, &tighter));
    let thicker = Limits {
        min_wall_mm: Ok(1.2),
        ..limits.clone()
    };
    assert_ne!(wall, Kept::key("v1", Check::MinWall, &thicker));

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
