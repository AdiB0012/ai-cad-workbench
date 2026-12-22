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
    assert!(!Check::BuildVolume.runs());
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
