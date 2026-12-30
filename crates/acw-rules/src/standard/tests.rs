use super::*;

fn texts() -> Texts<'static> {
    Texts {
        screws: include_str!("../../data/standard/screws.toml"),
        nuts: include_str!("../../data/standard/nuts.toml"),
        inserts: include_str!("../../data/standard/inserts.toml"),
        bearings: include_str!("../../data/standard/bearings.toml"),
        shafts: include_str!("../../data/standard/shafts.toml"),
        tools: include_str!("../../data/standard/tools.toml"),
        weights: include_str!("../../data/standard/weights.toml"),
    }
}

/// The error of the shipped tables with `from` replaced once by `to` in
/// the table that `pick` names.
fn refused(pick: &str, from: &str, to: &str) -> String {
    let t = texts();
    let edit = |table: &str, text: &str| {
        if table == pick {
            assert!(text.contains(from), "{table} has no {from:?}");
            text.replacen(from, to, 1)
        } else {
            text.to_string()
        }
    };
    let (screws, nuts) = (edit("screws", t.screws), edit("nuts", t.nuts));
    let (inserts, bearings) = (edit("inserts", t.inserts), edit("bearings", t.bearings));
    let (shafts, tools) = (edit("shafts", t.shafts), edit("tools", t.tools));
    let weights = edit("weights", t.weights);
    StandardParts::parse(Texts {
        screws: &screws,
        nuts: &nuts,
        inserts: &inserts,
        bearings: &bearings,
        shafts: &shafts,
        tools: &tools,
        weights: &weights,
    })
    .unwrap_err()
    .to_string()
}

#[test]
fn the_shipped_tables_keep_the_rules() {
    StandardParts::parse(texts()).unwrap();
}

#[test]
fn names_are_found_in_any_case_and_never_rounded() {
    let parts = builtin().unwrap();
    assert_eq!(parts.thread(" m2.5 ").unwrap().0, "M2.5");
    assert_eq!(parts.insert("m3X5.7").unwrap().0, "M3x5.7");
    assert_eq!(parts.bearing("mr115zz").unwrap().0, "MR115ZZ");
    let err = parts.thread("M3.5").unwrap_err().to_string();
    assert_eq!(
        err,
        "there is no thread \"M3.5\"; the sizes are M2, M2.5, M3, M4, M5, M6, M8"
    );
    for bad in ["", "3", "M", "M30"] {
        assert!(parts.thread(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_head_that_starts_at_m3_has_no_m2() {
    let parts = builtin().unwrap();
    parts.screw(Head::SocketHead, "M2").unwrap();
    parts.screw(Head::Countersunk, "M2.5").unwrap();
    let err = parts.screw(Head::ButtonHead, "M2").unwrap_err();
    assert_eq!(
        err.to_string(),
        "there is no button_head screw \"M2\"; the sizes are M3, M4, M5, M6, M8"
    );
    assert!(parts.screw(Head::ButtonHead, "M2.5").is_err());
}

#[test]
fn a_thread_alone_stands_for_its_default_insert() {
    let parts = builtin().unwrap();
    for (size, name) in [
        ("M2", "M2x3"),
        ("M2.5", "M2.5x4"),
        ("M3", "M3x5.7"),
        ("M4", "M4x8.1"),
        ("M5", "M5x9.5"),
        ("M6", "M6x12.7"),
        ("M3x3", "M3x3"),
    ] {
        assert_eq!(parts.insert(size).unwrap().0, name);
    }
    assert!(parts.insert("M8").is_err());
}

#[test]
fn a_capped_bearing_is_the_open_one_only_where_a_source_shows_it() {
    let parts = builtin().unwrap();
    for size in [
        "608", "608ZZ", "608zz", "608-2Z", "608-2RS", "608-2RS1", "608-2RSH", "6082RS",
    ] {
        assert_eq!(parts.bearing(size).unwrap().0, "608", "{size}");
    }
    for (size, name) in [
        ("688-2Z", "688ZZ"),
        ("6882Z", "688ZZ"),
        ("MR115-2z", "MR115ZZ"),
    ] {
        assert_eq!(parts.bearing(size).unwrap().0, name, "{size}");
    }
    // The table shows no capped 6000, and an open 688 is thinner than a
    // 688ZZ, so neither name stands for the other.
    // No source shows a sealed 688 either.
    for size in ["6000ZZ", "688", "688-2RS", "MR115", "ZZ", "608X", "608-"] {
        let err = parts.bearing(size).unwrap_err().to_string();
        assert!(err.contains("the sizes are 623, 694, 624"), "{size}: {err}");
    }
    // A multi-byte character at the cut is no ending, and no panic.
    assert!(parts.bearing("608é").is_err());
    assert!(parts.bearing("é2Z").is_err());
}

#[test]
fn a_shaft_goes_by_its_diameter() {
    let parts = builtin().unwrap();
    assert_eq!(parts.shaft("8").unwrap(), 8.0);
    assert_eq!(parts.shaft("2.5").unwrap(), 2.5);
    let err = parts.shaft("5.5").unwrap_err().to_string();
    assert_eq!(
        err,
        "there is no shaft \"5.5\"; the sizes are 2, 2.5, 3, 4, 5, 6, 7, 8, 9, 10, 12"
    );
    for bad in ["M8", "nan", "", "-8"] {
        assert!(parts.shaft(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn rows_come_smallest_first() {
    let parts = builtin().unwrap();
    let inserts: Vec<&str> = parts.inserts().iter().map(|(n, _)| *n).collect();
    assert_eq!(
        inserts,
        [
            "M2x3", "M2.5x4", "M3x3", "M3x5.7", "M4x4", "M4x8.1", "M5x5.8", "M5x9.5", "M6x12.7"
        ]
    );
    let nuts: Vec<&str> = parts.nuts(NutStyle::Thin).iter().map(|(n, _)| *n).collect();
    assert_eq!(nuts, ["M2", "M2.5", "M3", "M4", "M5", "M6", "M8"]);
    let bores: Vec<f64> = parts.bearings().iter().map(|(_, b)| b.bore_d_mm).collect();
    assert!(bores.is_sorted());
}

#[test]
fn a_table_that_breaks_a_rule_is_refused_with_the_size_it_breaks_at() {
    for (table, from, to, message) in [
        (
            "screws",
            "schema_version = 1",
            "schema_version = 2",
            "standard parts screws.toml: schema_version is 2, and this app reads version 1",
        ),
        (
            "screws",
            "d_mm = 3.0",
            "d_mm = 3.5",
            "thread M3 has a diameter of 3.5 mm",
        ),
        (
            "screws",
            "head_d_mm = 5.5",
            "head_d_mm = 2.9",
            "socket_head M3: the thread (3 mm) must be smaller than the head (2.9 mm)",
        ),
        (
            "screws",
            "hex_depth_mm = 1.3",
            "hex_depth_mm = 13.0",
            "socket_head M3: the socket's depth (13 mm) must be smaller than the head (3 mm)",
        ),
        (
            "screws",
            "head_h_mm = 1.86",
            "head_h_mm = 1.68",
            "countersunk M3: a 90 degree cone",
        ),
        (
            "screws",
            "lengths_mm = [3.0, 4.0",
            "lengths_mm = [4.0, 3.0",
            "socket_head M2: lengths must grow",
        ),
        (
            "screws",
            "head_h_mm = 3.0",
            "head_h_mm = nan",
            "head_h must be above 0",
        ),
        ("screws", "pitch_mm = 0.5\n", "", "missing field `pitch_mm`"),
        (
            "nuts",
            "[styles.hex.sizes.M3]",
            "[styles.hex.sizes.M7]",
            "hex nut M7: there is no thread M7",
        ),
        (
            "nuts",
            "flats_mm = 5.5",
            "flats_mm = 55000.0",
            "flats must be above 0 and at most 100 mm",
        ),
        (
            "nuts",
            "[styles.thin]\nstandard = \"ISO 4035\"",
            "[styles.thick]\nstandard = \"ISO 4035\"",
            "unknown variant `thick`",
        ),
        (
            "bearings",
            "[bearings.MR85ZZ]",
            "[bearings.688zz]",
            "bearing 688zz is listed twice, in another case",
        ),
        (
            "inserts",
            "length_mm = 5.7",
            "length_mm = 5.8",
            "insert M3x5.7 has the thread M3 and a length of 5.8 mm",
        ),
        (
            "inserts",
            "thread = \"M2\"\ndefault = true",
            "thread = \"M2\"",
            "M2 has no default insert",
        ),
        (
            "inserts",
            "hole_d_mm = 3.2",
            "hole_d_mm = 3.7",
            "insert M2x3: the hole (3.7 mm) must be smaller than the knurls (3.6 mm)",
        ),
        (
            "bearings",
            "min = 8.2",
            "min = 8.9",
            "bearing 623: the shoulder opens from 8.9 to 8.8 mm",
        ),
        (
            "bearings",
            "bore_d_mm = 3.0",
            "bore_d_mm = 10.0",
            "bearing 623: the bore (10 mm) must be smaller than the outside (10 mm)",
        ),
        (
            "bearings",
            "\"skf-608-datasheet\"",
            "\"bd-warehouse-capped\"",
            "bearing 608 cites \"bd-warehouse-capped\" twice",
        ),
        (
            "shafts",
            "cite = [\"sdp-si-shafting\"]",
            "cite = []",
            "shafts cites no source",
        ),
        (
            "tools",
            "hex_mm = 2.5",
            "hex_mm = 2.6",
            "key 2.5 is 2.6 mm across flats",
        ),
        (
            "tools",
            "[keys.\"2.5\"]\nhex_mm = 2.5",
            "[keys.\"2.6\"]\nhex_mm = 2.6",
            "there is no key for a",
        ),
        ("tools", "across_mm = 2.82", "across_mm = 2.4", "key 2.5: "),
        (
            "tools",
            "length_mm = 217.0",
            "length_mm = 2170.0",
            "the iron is 2170 mm long",
        ),
        (
            "tools",
            "cite = [\"virtjoule-insert-tips\", \"hakko-fx-888d\"]",
            "cite = [\"hakko-fx-888d\"]",
            "virtjoule-insert-tips",
        ),
    ] {
        let err = refused(table, from, to);
        assert!(err.contains(message), "{table} {to:?}: {err}");
    }
}

#[test]
fn every_screw_has_a_key_and_an_insert_an_iron() {
    let parts = StandardParts::parse(texts()).unwrap();
    let key = parts.key(2.5).unwrap();
    assert_eq!((key.across_mm, key.arm_mm), (2.82, 58.5));
    assert!(parts.key(2.6).is_none());
    assert!(parts.iron().length_mm > parts.iron().d_mm);
}

#[test]
fn a_thread_has_one_default_insert() {
    let err = refused(
        "inserts",
        "[inserts.M3x3]\nthread = \"M3\"",
        "[inserts.M3x3]\nthread = \"M3\"\ndefault = true",
    );
    assert!(err.contains("M3 has two default inserts"), "{err}");
}

#[test]
fn every_head_and_nut_style_has_a_table() {
    let nuts = texts().nuts;
    let thin = nuts.find("[styles.thin]").unwrap();
    let sources = nuts.find("[sources.").unwrap();
    let without = format!("{}{}", &nuts[..thin], &nuts[sources..]);
    let err = StandardParts::parse(Texts {
        nuts: &without,
        ..texts()
    })
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        "standard parts nuts.toml: there is no thin nut table"
    );
}

/// Worked out by hand: an M3x10 with a socket head is a head of 5.5 x 3 mm
/// (71.27 mm³) without a socket of 2.5 x 1.3 mm (7.04 mm³), on a thread of
/// 2.675 x 10 mm (56.21 mm³), in stainless steel of 7.9 g/cm³. A shop that
/// sells them says 0.1 kg for 100 (accu-components.com, read 2026-12-30).
#[test]
fn a_standard_part_weighs_what_its_sizes_come_to() {
    let parts = builtin().unwrap();
    let near = |found: Result<f64, Error>, by_hand: f64| {
        let found = found.unwrap();
        assert!((found - by_hand).abs() < 0.006, "{found} is not {by_hand}");
    };
    near(parts.screw_g(Head::SocketHead, "M3", 10.0), 0.952);
    // A dome of 5.7 x 1.65 mm whose flat is 3 mm wide, over the same thread.
    near(parts.screw_g(Head::ButtonHead, "M3", 10.0), 0.647);
    // 62.87 mm³ of a hexagon without 13.49 mm³ of its thread.
    near(parts.nut_g(NutStyle::Hex, "M3"), 0.390);
    near(parts.shaft_g("5", 100.0), 15.512);
    near(parts.bearing_g("608-2RS"), 12.0);
    let long = parts.screw_g(Head::Countersunk, "M3", 20.0).unwrap();
    let short = parts.screw_g(Head::Countersunk, "M3", 10.0).unwrap();
    // 10 mm more of the thread.
    assert!((long - short - 0.444).abs() < 0.001, "{}", long - short);
    let insert = parts.insert_g("M3").unwrap();
    assert!((0.2..0.5).contains(&insert), "{insert}");
    assert!(parts.screw_g(Head::ButtonHead, "M2", 10.0).is_err());
}

/// The rule for the bearings without a published mass gives the others to a
/// tenth or so.
#[test]
fn a_bearing_nobody_weighed_weighs_what_the_others_do() {
    let parts = builtin().unwrap();
    let bearings = &parts.weights.bearings;
    for (name, mass_g) in &bearings.mass_g {
        let ring = parts.ring_g(&parts.bearings.bearings[name]);
        let share = mass_g / ring;
        let off = (share - bearings.ring_share).abs() / bearings.ring_share;
        assert!(off < 0.12, "{name} weighs {share} of a ring");
    }
    let small = parts.bearing_g("MR105ZZ").unwrap();
    assert!((1.0..1.5).contains(&small), "{small}");
}

#[test]
fn a_weight_that_cannot_be_is_refused() {
    for (from, to, says) in [
        (
            "density_g_cm3 = 7.9",
            "density_g_cm3 = 0.0079",
            "steel weighs no",
        ),
        ("ring_share = 0.66", "ring_share = 1.1", "between 0 and 1"),
        ("MR115ZZ = 1.4", "MR115ZZ = 3.1", "a solid ring 2.4 g"),
        ("MR115ZZ = 1.4", "MR999 = 1.4", "there is no bearing MR999"),
    ] {
        let err = refused("weights", from, to);
        assert!(err.contains(says), "{err}");
    }
}
