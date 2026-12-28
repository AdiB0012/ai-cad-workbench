use super::*;

/// The pinion and the spur of the ticket: 48 pitch, 20 and 80 teeth.
fn pitch_48() -> (GearSpec, GearSpec) {
    let module = module_of(48.0);
    (GearSpec::new(20, module), GearSpec::new(80, module))
}

/// Points along an outline, `per` on each curve, turned by `turn_deg` and
/// moved by `x` along the first axis.
fn points(outline: &Outline, per: usize, turn_deg: f64, x: f64) -> Vec<P> {
    let (sin, cos) = turn_deg.to_radians().sin_cos();
    let mut from = outline.from;
    let mut all = Vec::new();
    for curve in &outline.curves {
        let Curve::Arc(through, to) = *curve else {
            panic!("a gear's outline is made of arcs");
        };
        for k in 0..per {
            all.push(on_arc(from, through, to, k as f64 / per as f64));
        }
        from = to;
    }
    all.iter()
        .map(|[px, py]| [px * cos - py * sin + x, px * sin + py * cos])
        .collect()
}

/// The point `part` of the way along the arc from `a` through `b` to `c`.
fn on_arc(a: P, b: P, c: P, part: f64) -> P {
    match Circle::through(a, b, c) {
        Circle::Line { .. } => [a[0] + (c[0] - a[0]) * part, a[1] + (c[1] - a[1]) * part],
        Circle::Round { centre, radius } => {
            let angle = |p: P| (p[1] - centre[1]).atan2(p[0] - centre[0]);
            let start = angle(a);
            // Each arc is far shorter than half a turn.
            let mut sweep = angle(c) - start;
            if sweep > PI {
                sweep -= 2.0 * PI;
            } else if sweep < -PI {
                sweep += 2.0 * PI;
            }
            let now = start + sweep * part;
            [
                centre[0] + radius * now.cos(),
                centre[1] + radius * now.sin(),
            ]
        }
    }
}

/// How far the closed polygon `gear` lies from `p`: negative inside it.
fn beside(gear: &[P], p: P) -> f64 {
    let mut inside = false;
    let mut near = f64::MAX;
    for (i, &a) in gear.iter().enumerate() {
        let b = gear[(i + 1) % gear.len()];
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let part =
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        near = near.min((p[0] - a[0] - part * dx).hypot(p[1] - a[1] - part * dy));
    }
    if inside { -near } else { near }
}

/// The least room between two gears `centre` apart as the first one turns
/// by one tooth: negative where they run into each other.
fn room(a: &GearSpec, b: &GearSpec, centre: f64) -> f64 {
    const STEPS: usize = 6;
    let (one, other) = (a.outline().unwrap(), b.outline().unwrap());
    (0..STEPS)
        .map(|i| {
            let turn = 360.0 / f64::from(a.teeth) * i as f64 / STEPS as f64;
            let back = interlock_deg(a.teeth, turn, b.teeth, 0.0);
            let first = points(&one, 12, turn, 0.0);
            let second = points(&other, 12, back, centre);
            // Only what lies between the two axes can meet.
            let reach = a.size().unwrap().tip_d_mm / 2.0 + 0.5 * a.module_mm;
            let near = |p: &&P| p[0] > centre - b.size().unwrap().tip_d_mm / 2.0 && p[0] < reach;
            let one_side = first.iter().filter(near).map(|&p| beside(&second, p));
            let other_side = second.iter().filter(near).map(|&p| beside(&first, p));
            one_side.chain(other_side).fold(f64::MAX, f64::min)
        })
        .fold(f64::MAX, f64::min)
}

#[test]
fn a_48_pitch_pair_stands_at_the_distance_of_the_formula() {
    let (pinion, spur) = pitch_48();
    let set = pair(&pinion, &spur, 0.0).unwrap();
    // 25.4 / 48 × (20 + 80) / 2
    assert!((set.nominal_mm - 26.458_333).abs() < 1e-6);
    assert_eq!(set.centre_mm, set.nominal_mm);
    assert_eq!(set.backlash_mm, 0.0);
}

/// Engineers Edge gives how far the centres move for a little backlash at
/// 20 and at 14.5 degrees: 1.374 and 1.933 times as far.
#[test]
fn a_little_backlash_moves_the_centres_by_the_published_factor() {
    let little = 0.02;
    for (pressure_deg, factor) in [(20.0, 1.374), (14.5, 1.933)] {
        let of = |teeth| GearSpec {
            pressure_deg,
            ..GearSpec::new(teeth, 1.0)
        };
        let set = pair(&of(30), &of(90), little).unwrap();
        let moved = (set.centre_mm - set.nominal_mm) / little;
        assert!(
            (moved - factor).abs() < 0.02 * factor,
            "{moved} at {pressure_deg}"
        );
        assert!((set.backlash_mm - little).abs() < 1e-6);
    }
}

#[test]
fn thinner_teeth_take_the_place_of_distance() {
    let (pinion, spur) = pitch_48();
    let thin = |by| GearSpec {
        thinned_mm: by,
        ..spur
    };
    let full = pair(&pinion, &spur, 0.1).unwrap();
    let half = pair(&pinion, &thin(0.05), 0.1).unwrap();
    assert!(half.centre_mm < full.centre_mm);
    assert!((half.backlash_mm - 0.1).abs() < 1e-6);
    // Never closer than the nominal distance, so more play than asked.
    let more = pair(&pinion, &thin(0.15), 0.1).unwrap();
    assert_eq!(more.centre_mm, more.nominal_mm);
    assert!((more.backlash_mm - 0.15).abs() < 1e-6);
}

#[test]
fn a_gear_has_the_diameters_of_the_tables() {
    // KHK, Table 4.1: module 3, 24 teeth: 72, 78 and 64.5 mm.
    let size = GearSpec::new(24, 3.0).size().unwrap();
    assert_eq!(size.pitch_d_mm, 72.0);
    assert_eq!(size.tip_d_mm, 78.0);
    assert_eq!(size.root_d_mm, 64.5);
    assert!((size.tooth_mm - 4.712_389).abs() < 1e-6);
    assert!(!size.undercut);
}

/// KHK, section 3.5: 17 teeth at 20 degrees, in round numbers.
#[test]
fn few_teeth_are_undercut() {
    assert!((least_teeth(20.0) - 17.097).abs() < 1e-3);
    assert!((least_teeth(14.5) - 31.903).abs() < 1e-3);
    assert!((least_teeth(25.0) - 11.198).abs() < 1e-3);
    let undercut = |teeth| GearSpec::new(teeth, 1.0).size().unwrap().undercut;
    assert!(undercut(17));
    assert!(!undercut(18));
}

/// The contact ratio by the textbook's formula, where no tooth is undercut.
#[test]
fn a_pair_has_the_contact_ratio_of_the_formula() {
    let formula = |a: f64, b: f64, centre: f64, m: f64| {
        let pressure = 20f64.to_radians();
        let reach = |z: f64| {
            let (tip, base) = (m * z / 2.0 + m, m * z / 2.0 * pressure.cos());
            (tip * tip - base * base).sqrt()
        };
        let working = (m * (a + b) / 2.0 * pressure.cos() / centre).acos();
        (reach(a) + reach(b) - centre * working.sin()) / (PI * m * pressure.cos())
    };
    for (a, b, m, backlash) in [
        (20, 80, 25.4 / 48.0, 0.0),
        (20, 40, 1.0, 0.2),
        (30, 90, 2.0, 0.4),
    ] {
        let set = pair(&GearSpec::new(a, m), &GearSpec::new(b, m), backlash).unwrap();
        let by_hand = formula(f64::from(a), f64::from(b), set.centre_mm, m);
        assert!(
            (set.contact_ratio - by_hand).abs() < 0.001,
            "{set:?} {by_hand}"
        );
    }
    let (pinion, spur) = pitch_48();
    assert!(pair(&pinion, &spur, 0.0).unwrap().contact_ratio > 1.65);
    // A printed pair that fine needs so much play that its teeth only just
    // reach over each other in PLA, and too little in ASA.
    let printed = |backlash| pair(&pinion, &spur, backlash).unwrap().contact_ratio;
    assert!((MIN_CONTACT_RATIO..1.25).contains(&printed(0.2)));
    assert!((0.9..MIN_CONTACT_RATIO).contains(&printed(0.3)));
}

/// An undercut foot is no flank, so the pair touches for less long than the
/// tips alone would say.
#[test]
fn an_undercut_pinion_touches_for_less_long() {
    let of = |teeth| pair(&GearSpec::new(teeth, 1.0), &GearSpec::new(60, 1.0), 0.0).unwrap();
    assert!(of(9).contact_ratio < of(12).contact_ratio);
    assert!(of(12).contact_ratio < of(18).contact_ratio);
}

/// F-410: at the set backlash the two gears do not touch, however they
/// stand, and the play is what was asked for.
#[test]
fn a_pair_turns_without_touching_at_its_backlash() {
    let (pinion, spur) = pitch_48();
    for (a, b, backlash) in [
        (pinion, spur, 0.2),
        (pinion, spur, 0.064),
        (GearSpec::new(18, 1.0), GearSpec::new(40, 1.0), 0.2),
        (GearSpec::new(9, 1.0), GearSpec::new(40, 1.0), 0.2),
    ] {
        let centre = pair(&a, &b, backlash).unwrap().centre_mm;
        let room = room(&a, &b, centre);
        // Standing in the middle of the play: half of it on each flank,
        // square to the flank.
        let half = backlash * 20f64.to_radians().cos() / 2.0;
        assert!(
            (room - half).abs() < 0.05 * half + 0.002,
            "{room} for {half}"
        );
    }
}

/// Without backlash the flanks touch and never run into each other, all the
/// way round: the outline is the conjugate one, the undercut foot too.
#[test]
fn a_pair_without_backlash_rolls_flank_on_flank() {
    for (a, b, pressure_deg) in [
        (20, 80, 20.0),
        (9, 30, 20.0),
        (8, 8, 20.0),
        (12, 60, 14.5),
        (14, 24, 25.0),
    ] {
        let of = |teeth| GearSpec {
            pressure_deg,
            ..GearSpec::new(teeth, 1.0)
        };
        let centre = pair(&of(a), &of(b), 0.0).unwrap().centre_mm;
        let room = room(&of(a), &of(b), centre);
        // The polygons of the test cut the corner by a few micrometres.
        assert!(room.abs() < 0.004, "{room} for {a} and {b} teeth");
    }
}

#[test]
fn an_outline_closes_and_starts_beside_the_first_axis() {
    for spec in [
        pitch_48().0,
        GearSpec::new(8, 1.0),
        GearSpec::new(200, 0.5),
        GearSpec {
            pressure_deg: 25.0,
            thinned_mm: 0.1,
            ..GearSpec::new(31, 1.5)
        },
    ] {
        let size = spec.size().unwrap();
        let outline = spec.outline().unwrap();
        let Some(Curve::Arc(_, end)) = outline.curves.last().copied() else {
            panic!("no curve");
        };
        let gap = (end[0] - outline.from[0]).hypot(end[1] - outline.from[1]);
        assert!(gap < 1e-9, "{gap}");
        assert_eq!(outline.curves.len() % spec.teeth as usize, 0);
        // Few faces for the kernel: ten or so for a tooth.
        let each = outline.curves.len() / spec.teeth as usize;
        assert!(each <= 14, "{each} arcs for a tooth of {spec:?}");
        let around = points(&outline, 20, 0.0, 0.0);
        for [x, y] in &around {
            let r = x.hypot(*y);
            assert!(r <= size.tip_d_mm / 2.0 + 1e-6, "{r}");
            assert!(r >= size.root_d_mm / 2.0 - ARC_WITHIN_MM, "{r}");
        }
        // A tooth stands on the first axis, as thick at the pitch circle as
        // its size says.
        let pitch = size.pitch_d_mm / 2.0;
        let thick: f64 = around
            .windows(2)
            .filter(|w| w[0][0] > 0.0 && w[0][1].abs() < size.module_mm * 1.5)
            .filter(|w| (w[0][0].hypot(w[0][1]) > pitch) != (w[1][0].hypot(w[1][1]) > pitch))
            .map(|w| pitch * w[0][1].atan2(w[0][0]).abs())
            .sum();
        assert!(
            (thick - size.tooth_mm).abs() < 0.1 * size.module_mm,
            "{thick} {size:?}"
        );
    }
}

#[test]
fn an_undercut_tooth_has_a_waist() {
    // The narrowest place of a tooth of 8 lies above its root.
    let form = Form::of(&GearSpec::new(8, 1.0)).unwrap();
    let half = |(r, a): (f64, f64)| r * (PI / 8.0 - a).sin();
    let foot = half(form.root_at(-form.round[0]));
    let waist = (0..=100)
        .map(|i| f64::from(i) / 100.0)
        .map(|part| half(form.root_at(-form.round[0] + (form.joint + form.round[0]) * part)))
        .fold(f64::MAX, f64::min);
    let joint = half(form.flank_at(form.flank));
    assert!(waist < foot && waist < joint, "{foot} {waist} {joint}");
    // The two curves of the side meet where the outline changes over.
    let (r, a) = form.root_at(form.joint);
    let (flank_r, flank_a) = form.flank_at(form.flank);
    assert!((r - flank_r).abs() < 1e-9 && (a - flank_a).abs() < 1e-9);
}

#[test]
fn a_gear_that_cannot_be_is_refused_with_the_limits() {
    let refused = |spec: GearSpec| spec.size().unwrap_err().to_string();
    assert_eq!(
        refused(GearSpec::new(7, 1.0)),
        "a gear takes 8 to 200 teeth, not 7"
    );
    assert_eq!(
        refused(GearSpec::new(20, 48.0)),
        "a gear's module lies from 0.2 to 10 mm (127 to 2.5 pitch), not 48 mm"
    );
    let steep = GearSpec {
        pressure_deg: 30.0,
        ..GearSpec::new(20, 1.0)
    };
    assert_eq!(
        refused(steep),
        "a gear's pressure angle lies from 14.5 to 25 degrees, not 30"
    );
    let thin = GearSpec {
        thinned_mm: 2.0,
        ..GearSpec::new(20, 1.0)
    };
    assert_eq!(
        refused(thin),
        "the teeth of this gear can be 0 to 0.785 mm thinner, not 2 mm"
    );
    assert!(refused(GearSpec::new(20, f64::NAN)).contains("module"));
}

#[test]
fn only_gears_of_one_pitch_mesh() {
    // CompetitionX: 48 pitch and module 0.5 look alike and do not mesh.
    let err = pair(&pitch_48().0, &GearSpec::new(80, 0.5), 0.1).unwrap_err();
    assert_eq!(
        err.to_string(),
        "gears mesh only with the same pitch: one is 48 pitch, the other module 0.5"
    );
    let other = GearSpec {
        pressure_deg: 14.5,
        ..pitch_48().1
    };
    let err = pair(&pitch_48().0, &other, 0.1).unwrap_err();
    assert!(
        err.to_string()
            .contains("one has 20 degrees, the other 14.5")
    );
    let err = pair(&pitch_48().0, &pitch_48().1, 3.0).unwrap_err();
    assert!(err.to_string().contains("no longer reach each other"));
}

#[test]
fn the_backlash_follows_what_is_printed_and_the_pitch() {
    let fine = module_of(48.0);
    // Two printed PLA gears of a P1S, one, and none.
    assert_eq!(backlash(fine, &[0.2, 0.2]), 0.2);
    assert_eq!(backlash(fine, &[0.2]), 0.1);
    assert_eq!(backlash(fine, &[]), 0.064);
    // A looser material brings its own, a calibrated tight one the least.
    assert_eq!(backlash(fine, &[0.3]), 0.15);
    assert_eq!(backlash(fine, &[0.075, 0.075]), 0.2);
    // A coarse pair keeps what cut gears have.
    assert_eq!(backlash(4.0, &[0.2]), 0.178);
    assert_eq!(backlash(module_of(64.0), &[]), 0.064);
    assert_eq!(backlash(10.0, &[]), 0.33);
}

#[test]
fn a_slot_reaches_from_the_smallest_pinion_to_the_largest() {
    let (pinion, spur) = pitch_48();
    let slot = slot(&pinion, (16, 24), &spur, 0.1).unwrap();
    let shortest = pair(&pinion.with_teeth(16), &spur, 0.0).unwrap();
    let longest = pair(&pinion.with_teeth(24), &spur, 0.2).unwrap();
    assert_eq!(slot.shortest_mm, shortest.centre_mm);
    assert_eq!(slot.longest_mm, longest.centre_mm);
    assert!((slot.longest_mm - slot.shortest_mm) > 8.0 * module_of(48.0) / 2.0);
    let err = super::slot(&pinion, (24, 16), &spur, 0.1).unwrap_err();
    assert!(
        err.to_string()
            .contains("24 teeth, more than the largest, 16")
    );
}

#[test]
fn a_bore_grows_by_the_printers_hole_shrink() {
    let table = crate::fit::default_table("bambu-lab-p1s", "pla")
        .unwrap()
        .unwrap();
    let shrink = table.hole_shrink_at_mm(5.0);
    let of = |fit| bore(5.0, Some(4.5), fit, &table).unwrap();
    let sliding = of(FitClass::Sliding);
    assert!((sliding.diameter_mm - (5.0 + 2.0 * shrink)).abs() < 1e-3);
    assert!((sliding.across_flat_mm.unwrap() - (4.5 + 2.0 * shrink)).abs() < 1e-3);
    let press = of(FitClass::Press);
    assert!((sliding.diameter_mm - press.diameter_mm - 0.1).abs() < 1e-9);
    let loose = of(FitClass::Loose);
    let more = 2.0 * (table.loose_mm - table.sliding_mm);
    assert!((loose.diameter_mm - sliding.diameter_mm - more).abs() < 1e-9);
    // A flat past the middle, or outside the shaft, is no flat.
    for across in [2.5, 5.0, 0.5] {
        let err = bore(5.0, Some(across), FitClass::Sliding, &table).unwrap_err();
        assert!(err.to_string().contains("between 2.5 and 5 mm"), "{err}");
    }
}

#[test]
fn a_gear_is_named_by_its_pitch() {
    assert_eq!(pitch_name(module_of(48.0)), "48 pitch");
    assert_eq!(pitch_name(0.5), "module 0.5");
    assert_eq!(pitch_name(1.0), "module 1");
}

#[test]
fn the_second_gear_turns_to_stand_in_the_gaps() {
    // An even number of teeth has one across from the first, so the second
    // gear turns by half a tooth; an odd one has a gap there.
    assert_eq!(interlock_deg(20, 0.0, 80, 0.0), 2.25);
    assert_eq!(interlock_deg(20, 0.0, 81, 0.0), 0.0);
    // Turning the first by a whole tooth changes nothing.
    assert_eq!(interlock_deg(20, 18.0, 80, 0.0), 2.25);
}

#[test]
fn a_pair_reaches_from_full_teeth_to_too_few_that_touch() {
    let module = module_of(32.0);
    let (pinion, wheel) = (GearSpec::new(18, module), GearSpec::new(113, module));
    let [least, most] = reach(&pinion, &wheel).unwrap();
    assert!((least - 131.0 * module / 2.0).abs() < 1e-6);
    // Within a tooth's height, and the distance with its play is in it.
    let play = backlash(module, &[0.2, 0.2]);
    let set = pair(&pinion, &wheel, play).unwrap();
    assert!(least < set.centre_mm && set.centre_mm < most);
    assert!(most < least + 2.0 * module);
    // Two gears that touch too seldom at any distance have only the one.
    let small = GearSpec::new(8, module);
    let [least, most] = reach(&small, &small).unwrap();
    assert_eq!(least, most);
    // Teeth of another pitch never mesh.
    assert!(reach(&pinion, &GearSpec::new(113, 1.0)).is_err());
}
