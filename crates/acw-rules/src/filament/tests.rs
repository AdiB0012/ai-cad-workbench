use super::*;
use crate::builtin;

/// A stock P1S: a closed chamber and a 0.4 mm stainless steel nozzle.
const P1S: Machine = Machine {
    nozzle_mm: Some(0.4),
    hard_nozzle: Some(false),
    closed_chamber: Some(true),
};

const HARDENED: Machine = Machine {
    hard_nozzle: Some(true),
    ..P1S
};

fn rules() -> FilamentRules {
    FilamentRules::builtin().unwrap()
}

fn wanted(needs: &[Need]) -> Wanted {
    Wanted::new(needs.iter().copied(), None).unwrap()
}

fn order(materials: &[Material], wanted: &Wanted, machine: &Machine) -> Vec<String> {
    let ranking = rules().rank(materials, wanted, machine);
    let ids = ranking.suited.iter().map(|s| s.material.id.clone());
    ids.collect()
}

fn best(needs: &[Need]) -> Vec<String> {
    order(&builtin().unwrap(), &wanted(needs), &P1S)
}

fn reason(id: &str, need: Need) -> Reason {
    let materials = builtin().unwrap();
    let ranking = rules().rank(&materials, &wanted(&[need]), &HARDENED);
    let suited = ranking.suited.into_iter().find(|s| s.material.id == id);
    suited.unwrap().reasons.remove(0)
}

#[test]
fn a_mount_beside_a_motor_is_asa_and_petg_before_pla() {
    let all = best(&[Need::Heat, Need::Stiff]);
    assert_eq!(all, ["asa", "abs", "pa", "petg", "pla", "tpu"]);
    let pla = reason("pla", Need::Heat);
    assert_eq!((pla.grade, pla.value), (Grade::Poor, Some(57.0)));
    let petg = reason("petg", Need::Heat);
    assert_eq!((petg.grade, petg.value), (Grade::Fair, Some(71.0)));
    assert_eq!(reason("asa", Need::Heat).grade, Grade::Good);
}

#[test]
fn a_tyre_is_tpu() {
    let materials = builtin().unwrap();
    let tyre = wanted(&[Need::Flexible, Need::Rubbing, Need::Knocks]);
    let ranking = rules().rank(&materials, &tyre, &P1S);
    let first = &ranking.suited[0];
    assert_eq!(first.material.id, "tpu");
    assert!(first.suits() && !first.flexes);
    assert!(first.reasons.iter().all(|r| r.grade == Grade::Good));
    // Nothing else flexes, so nothing else suits.
    assert!(ranking.suited[1..].iter().all(|s| !s.suits()));
}

/// A tyre holds on its rim by being stretched, and nothing stiff does.
#[test]
fn a_soft_ring_is_stretched_by_five_percent_at_most() {
    let materials = builtin().unwrap();
    let holds = |id: &str, round_mm: f64, tight_mm: f64| {
        let material = materials.iter().find(|m| m.id == id).unwrap();
        rules().holds_stretched(material, round_mm, tight_mm)
    };
    // The ready-made tyre, on the smallest and on the largest wheel.
    assert!(holds("tpu", 39.0, 0.5));
    assert!(holds("tpu", 109.0, 0.5));
    // 5 % and a little more.
    assert!(holds("tpu", 40.0, 1.0));
    assert!(!holds("tpu", 40.0, 1.01));
    for stiff in ["pla", "petg", "abs", "asa", "pa", "pa-cf"] {
        assert!(!holds(stiff, 109.0, 0.5), "{stiff}");
    }
    // A filament of the user's own counts as the one it was copied from.
    let mut own = materials.iter().find(|m| m.id == "tpu").unwrap().clone();
    own.id = "my-tpu".into();
    own.fit_material = Some("tpu".into());
    assert!(rules().holds_stretched(&own, 55.0, 0.5));
}

/// The published practice for the other needs, each alone.
#[test]
fn each_need_alone_puts_the_known_best_first() {
    for (need, first) in [
        (Need::Heat, "asa"),
        (Need::Knocks, "petg"),
        (Need::Load, "pla"),
        (Need::Stiff, "pla"),
        (Need::Flexible, "tpu"),
        (Need::Rubbing, "pa"),
        (Need::Sun, "asa"),
        (Need::Lightweight, "asa"),
    ] {
        assert_eq!(best(&[need])[0], first, "{need:?}");
    }
    // With a hardened nozzle PA-CF takes the most.
    let builtin = builtin().unwrap();
    for need in [Need::Knocks, Need::Load] {
        assert_eq!(order(&builtin, &wanted(&[need]), &HARDENED)[0], "pa-cf");
    }
}

/// A bracket nobody said should flex does not come out of rubber, however
/// well that takes knocks.
#[test]
fn a_rubbery_filament_is_no_answer_for_a_part_that_need_not_flex() {
    let materials = builtin().unwrap();
    let ranking = rules().rank(&materials, &wanted(&[Need::Knocks]), &P1S);
    let tpu = ranking.suited.iter().find(|s| s.material.id == "tpu");
    let tpu = tpu.unwrap();
    assert_eq!(tpu.reasons[0].grade, Grade::Good);
    assert!(tpu.flexes && !tpu.suits());
    // Where the part has to be stiff, that counts once and not twice.
    let ranking = rules().rank(&materials, &wanted(&[Need::Stiff]), &P1S);
    let tpu = ranking.suited.iter().find(|s| s.material.id == "tpu");
    assert!(!tpu.unwrap().flexes);
}

#[test]
fn a_temperature_makes_heat_a_need_and_sets_its_limits() {
    let materials = builtin().unwrap();
    let at = |c: f64| {
        let ranking = rules().rank(&materials, &Wanted::new([], Some(c)).unwrap(), &HARDENED);
        let grades = ranking.suited.iter().map(|s| {
            assert_eq!(s.reasons[0].need, Need::Heat);
            (s.material.id.clone(), s.reasons[0].grade)
        });
        grades.collect::<BTreeMap<_, _>>()
    };
    // PETG softens at 71 °C.
    assert_eq!(at(61.0)["petg"], Grade::Good);
    assert_eq!(at(61.1)["petg"], Grade::Fair);
    assert_eq!(at(71.0)["petg"], Grade::Fair);
    assert_eq!(at(71.1)["petg"], Grade::Poor);
    // At 150 °C only PA-CF is left, and TPU's limit stays unknown.
    let hot = at(150.0);
    let good: Vec<_> = hot.iter().filter(|(_, g)| **g == Grade::Good).collect();
    assert_eq!(good, [(&"pa-cf".to_string(), &Grade::Good)]);
    assert_eq!(hot["tpu"], Grade::Unknown);
}

/// Where no filament stands the heat, the first one comes closest, and not
/// the one that prints with the least care.
#[test]
fn hotter_than_any_stands_the_closest_comes_first() {
    let materials = builtin().unwrap();
    let hot = Wanted::new([], Some(300.0)).unwrap();
    let ranking = rules().rank(&materials, &hot, &P1S);
    assert!(ranking.suited.iter().all(|s| !s.suits()));
    let ids: Vec<_> = ranking.suited.iter().map(|s| &s.material.id).collect();
    assert_eq!(ids, ["pa", "asa", "abs", "petg", "pla", "tpu"]);
}

#[test]
fn a_value_nobody_publishes_is_named_and_not_guessed() {
    for (id, need) in [
        ("tpu", Need::Heat),
        ("pa", Need::Knocks),
        ("pa-cf", Need::Sun),
    ] {
        let reason = reason(id, need);
        assert_eq!(reason.grade, Grade::Unknown, "{id}");
        assert_eq!(reason.value, None, "{id}");
    }
    // It comes after what is fair and before what is poor.
    let knocks = best(&[Need::Knocks]);
    let at = |id: &str| knocks.iter().position(|k| k == id).unwrap();
    assert!(at("abs") < at("pa") && at("pa") < at("pla"));
}

/// What is not known is not promised: a filament is recommended only when it
/// is known to stand every need, whatever else speaks for it.
#[test]
fn a_material_with_a_need_nobody_knows_is_not_recommended() {
    let materials = builtin().unwrap();
    // Nobody says where TPU softens, and nothing else bends like it.
    let hot_tyre = Wanted::new([Need::Flexible], Some(150.0)).unwrap();
    let ranking = rules().rank(&materials, &hot_tyre, &P1S);
    assert_eq!(ranking.suited[0].material.id, "tpu");
    assert!(ranking.suited.iter().all(|s| !s.suits()));
    // Nobody says how PA-CF stands the sun, however strong it is. ASA does.
    let needs = [Need::Heat, Need::Knocks, Need::Stiff, Need::Sun];
    let ranking = rules().rank(&materials, &wanted(&needs), &HARDENED);
    assert_eq!(ranking.suited[0].material.id, "asa");
    assert!(ranking.suited[0].suits());
    let pa_cf = ranking.suited.iter().find(|s| s.material.id == "pa-cf");
    assert!(!pa_cf.unwrap().suits());
}

/// Nylon in use has taken up water: its dry bars alone would be good.
#[test]
fn wet_nylon_counts_one_grade_lower() {
    let stiff = reason("pa", Need::Stiff);
    assert_eq!(stiff.grade, Grade::Fair);
    assert_eq!((stiff.value, stiff.wet), (Some(2510.0), Some(636.0)));
    let load = reason("pa", Need::Load);
    assert_eq!(load.grade, Grade::Fair);
    assert_eq!((load.value, load.wet), (Some(45.8), Some(13.7)));
    // No other maker gives values for wet bars.
    assert_eq!(reason("pa-cf", Need::Load).wet, None);
}

#[test]
fn what_the_target_cannot_print_is_left_out_with_every_reason() {
    let materials = builtin().unwrap();
    let out = |machine: &Machine| {
        let ranking = rules().rank(&materials, &wanted(&[Need::Heat]), machine);
        assert_eq!(ranking.suited.len() + ranking.left_out.len(), 7);
        let left = ranking.left_out.into_iter();
        left.map(|l| (l.material.id.clone(), l.why, l.least_nozzle_mm))
            .collect::<Vec<_>>()
    };
    let hard = || vec![Obstacle::HardNozzle];
    assert_eq!(out(&P1S), [("pa-cf".into(), hard(), None)]);
    assert_eq!(out(&HARDENED), []);
    // Bambu Lab's guide keeps the narrow nozzle from TPU and PA-CF.
    let narrow = Machine {
        nozzle_mm: Some(0.2),
        ..HARDENED
    };
    let wider = || vec![Obstacle::WiderNozzle];
    assert_eq!(
        out(&narrow),
        [
            ("pa-cf".into(), wider(), Some(0.4)),
            ("tpu".into(), wider(), Some(0.4))
        ]
    );
    // An open printer, such as the P1P.
    let open = Machine {
        closed_chamber: Some(false),
        ..P1S
    };
    let chamber = || vec![Obstacle::ClosedChamber];
    assert_eq!(
        out(&open),
        [
            ("asa".into(), chamber(), None),
            ("abs".into(), chamber(), None),
            ("pa".into(), chamber(), None),
            (
                "pa-cf".into(),
                vec![Obstacle::HardNozzle, Obstacle::ClosedChamber],
                None
            ),
        ]
    );
}

/// An imported printer may not say what it is made of (F-500).
#[test]
fn what_is_not_known_of_the_printer_leaves_nothing_out_and_is_said() {
    let materials = builtin().unwrap();
    let ranking = rules().rank(&materials, &wanted(&[Need::Heat]), &Machine::default());
    assert_eq!(ranking.left_out, []);
    let care = |id: &str, machine: &Machine| {
        let ranking = rules().rank(&materials, &wanted(&[Need::Heat]), machine);
        let suited = ranking.suited.into_iter().find(|s| s.material.id == id);
        suited.unwrap().care
    };
    let all = [Care::ClosedChamber, Care::Dry, Care::HardNozzle];
    assert_eq!(care("pa-cf", &Machine::default()), all);
    assert_eq!(care("pa-cf", &HARDENED), all[..2]);
    // Unfilled nylon prints from a soft nozzle, and wears it.
    assert_eq!(care("pa", &P1S), all);
    assert_eq!(care("pa", &HARDENED), all[..2]);
    assert_eq!(care("pla", &P1S), []);
}

/// F-502: the user's own values count, and what they did not enter is that
/// of the material it was copied from.
#[test]
fn the_users_materials_rank_by_their_own_values() {
    let mut materials = builtin().unwrap();
    let mut tough = crate::edit::copied(&materials[0], "user-ht-pla".into(), "HT-PLA").unwrap();
    tough.heat_limit.as_mut().unwrap().hdt_c = 120.0;
    materials.push(tough);
    let all = order(&materials, &wanted(&[Need::Heat, Need::Stiff]), &P1S);
    assert_eq!(all[0], "user-ht-pla");
    // An edit of a built-in one counts too.
    materials[1].heat_limit.as_mut().unwrap().hdt_c = 50.0;
    let all = order(&materials, &wanted(&[Need::Heat, Need::Stiff]), &P1S);
    assert!(all.iter().position(|id| id == "petg") > all.iter().position(|id| id == "pa"));
}

/// NF-09: the order the needs are named in changes nothing, and equal
/// materials stay in the library's order.
#[test]
fn the_same_question_gives_the_same_order() {
    let mut materials = builtin().unwrap();
    for (id, name) in [("user-b", "B"), ("user-a", "A")] {
        materials.push(crate::edit::copied(&materials[1], id.into(), name).unwrap());
    }
    let one = order(
        &materials,
        &wanted(&[Need::Sun, Need::Heat, Need::Lightweight]),
        &P1S,
    );
    let two = order(
        &materials,
        &wanted(&[Need::Lightweight, Need::Sun, Need::Heat, Need::Sun]),
        &P1S,
    );
    assert_eq!(one, two);
    let copies: Vec<_> = one
        .iter()
        .filter(|id| *id == "petg" || id.starts_with("user-"))
        .collect();
    assert_eq!(copies, ["petg", "user-b", "user-a"]);
}

#[test]
fn a_question_that_makes_no_sense_is_refused_at_its_field() {
    let field = |needs: &[Need], t| Wanted::new(needs.iter().copied(), t).unwrap_err().0;
    assert_eq!(field(&[], None), "needs");
    assert_eq!(field(&[Need::Stiff, Need::Flexible], None), "needs");
    for t in [0.0, -5.0, 400.1, f64::NAN, f64::INFINITY] {
        assert_eq!(field(&[Need::Heat], Some(t)), "temperature_c", "{t}");
    }
    assert!(Wanted::new([], Some(MAX_TEMPERATURE_C)).is_ok());
}

/// The values as the sources gave them on the day they were checked.
#[test]
fn the_shipped_values_are_the_published_ones() {
    let rules = rules();
    let published = [
        ("pla", 2750.0, Some(26.6)),
        ("petg", 1950.0, Some(34.2)),
        ("asa", 1920.0, Some(41.0)),
        ("abs", 1880.0, Some(39.3)),
        ("pa", 2510.0, None),
        ("pa-cf", 4230.0, Some(57.5)),
        ("tpu", 9.8, Some(123.2)),
    ];
    assert_eq!(rules.filament.len(), published.len());
    for (id, mpa, impact) in published {
        let f = &rules.filament[id];
        assert_eq!(f.stiffness.mpa, mpa, "{id}");
        assert_eq!(f.impact.as_ref().map(|i| i.kj_per_m2), impact, "{id}");
    }
}

/// Every limit stands clear of the values beside it, so that the spread of
/// a datasheet's value moves no filament over it. Heat has its limits from
/// what the part stands beside.
#[test]
fn no_filament_lies_on_a_limit() {
    let rules = rules();
    let materials = builtin().unwrap();
    let l = &rules.limits;
    let of = |need: Need| {
        let machine = Machine::default();
        let ranking = rules.rank(&materials, &wanted(&[need]), &machine);
        let values = ranking.suited.iter().filter_map(|s| s.reasons[0].value);
        values.collect::<Vec<_>>()
    };
    for (need, limits) in [
        (
            Need::Knocks,
            [l.knocks.good_kj_per_m2, l.knocks.fair_kj_per_m2],
        ),
        (Need::Load, [l.load.good_mpa, l.load.fair_mpa]),
        (Need::Stiff, [l.stiff.good_mpa, l.stiff.fair_mpa]),
        (Need::Flexible, [l.flexible.good_mpa, l.flexible.fair_mpa]),
        (
            Need::Lightweight,
            [l.light.good_g_per_cm3, l.light.fair_g_per_cm3],
        ),
    ] {
        for (value, limit) in of(need)
            .iter()
            .flat_map(|v| limits.iter().map(move |l| (v, l)))
        {
            assert!((value / limit - 1.0).abs() > 0.035, "{need:?}: {value}");
        }
    }
}

#[test]
fn broken_data_is_refused_with_what_is_wrong() {
    let message = |change: &dyn Fn(&mut FilamentRules)| {
        let mut rules = rules();
        change(&mut rules);
        match rules.validate("test.toml") {
            Err(Error::Filament { message, .. }) => message,
            other => panic!("expected broken data, got {other:?}"),
        }
    };
    let pla = |change: fn(&mut Filament)| {
        message(&move |r: &mut FilamentRules| change(r.filament.get_mut("pla").unwrap()))
    };
    assert!(message(&|r| r.schema_version = 2).contains("schema_version"));
    assert!(message(&|r| r.limits.stiff.good_mpa = 900.0).contains("limits.stiff"));
    assert!(message(&|r| r.limits.light.good_g_per_cm3 = 1.4).contains("limits.light"));
    assert!(message(&|r| r.limits.heat.margin_c = -1.0).contains("margin_c"));
    assert!(message(&|r| drop(r.filament.remove("tpu"))).contains("\"tpu\" has no entry"));
    let strange = |r: &mut FilamentRules| {
        let pla = r.filament["pla"].clone();
        r.filament.insert("pc".into(), pla);
    };
    assert!(message(&strange).contains("no built-in material \"pc\""));
    assert!(pla(|f| f.stiffness.mpa = 0.0).contains("filament.pla.stiffness.mpa"));
    assert!(pla(|f| f.printing.min_nozzle_mm = Some(f64::NAN)).contains("min_nozzle_mm"));
    assert!(pla(|f| f.sun.as_mut().unwrap().grade = Grade::Unknown).contains("left out"));
    assert!(pla(|f| f.rubbing.as_mut().unwrap().cite.clear()).contains("filament.pla.rubbing"));
    assert!(matches!(
        FilamentRules::parse("test.toml", "schema_version = 1"),
        Err(Error::Filament { .. })
    ));
}
