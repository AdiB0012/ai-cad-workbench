//! The standard parts have the sizes their sources publish (F-401). Each
//! expected value below was read from the source the table cites, on the day
//! the source records as checked. A change to a size has to change this
//! test too, which keeps the data and its sources in step.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use acw_rules::standard::{Head, NutStyle, StandardParts, builtin};

fn parts() -> &'static StandardParts {
    builtin().unwrap()
}

/// A head's published sizes: thread, dk, k, s and t in mm, and the first,
/// the last and the number of lengths.
type HeadRow = (&'static str, [f64; 4], (f64, f64, usize));

fn check_head(head: Head, standard: &str, rows: &[HeadRow]) {
    assert_eq!(parts().screw_standard(head), Some(standard));
    let names: Vec<&str> = parts().screws(head).iter().map(|(n, _)| *n).collect();
    assert_eq!(names, rows.iter().map(|r| r.0).collect::<Vec<_>>());
    for (size, dims, (first, last, count)) in rows {
        let (_, s) = parts().screw(head, size).unwrap();
        let have = [s.head_d_mm, s.head_h_mm, s.hex_mm, s.hex_depth_mm];
        assert_eq!(have, *dims, "{standard} {size}");
        assert_eq!(s.lengths_mm.first(), Some(first), "{standard} {size}");
        assert_eq!(s.lengths_mm.last(), Some(last), "{standard} {size}");
        assert_eq!(s.lengths_mm.len(), *count, "{standard} {size}");
    }
}

#[test]
fn coarse_threads() {
    let rows: Vec<(&str, f64, f64)> = parts()
        .threads()
        .iter()
        .map(|(n, t)| (*n, t.d_mm, t.pitch_mm))
        .collect();
    assert_eq!(
        rows,
        [
            ("M2", 2.0, 0.4),
            ("M2.5", 2.5, 0.45),
            ("M3", 3.0, 0.5),
            ("M4", 4.0, 0.7),
            ("M5", 5.0, 0.8),
            ("M6", 6.0, 1.0),
            ("M8", 8.0, 1.25),
        ]
    );
}

#[test]
fn iso_4762_socket_heads() {
    check_head(
        Head::SocketHead,
        "ISO 4762",
        &[
            ("M2", [3.8, 2.0, 1.5, 1.0], (3.0, 30.0, 14)),
            ("M2.5", [4.5, 2.5, 2.0, 1.1], (3.0, 40.0, 16)),
            ("M3", [5.5, 3.0, 2.5, 1.3], (3.0, 70.0, 22)),
            ("M4", [7.0, 4.0, 3.0, 2.0], (4.0, 100.0, 25)),
            ("M5", [8.5, 5.0, 4.0, 2.5], (5.0, 100.0, 26)),
            ("M6", [10.0, 6.0, 5.0, 3.0], (6.0, 100.0, 25)),
            ("M8", [13.0, 8.0, 6.0, 4.0], (8.0, 100.0, 24)),
        ],
    );
    let (_, m3) = parts().screw(Head::SocketHead, "M3").unwrap();
    assert_eq!(
        m3.lengths_mm,
        [
            3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 30.0, 35.0,
            40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0
        ]
    );
}

#[test]
fn iso_7380_1_button_heads() {
    check_head(
        Head::ButtonHead,
        "ISO 7380-1",
        &[
            ("M3", [5.7, 1.65, 2.0, 1.04], (3.0, 50.0, 17)),
            ("M4", [7.6, 2.2, 2.5, 1.3], (4.0, 60.0, 19)),
            ("M5", [9.5, 2.75, 3.0, 1.56], (5.0, 80.0, 22)),
            ("M6", [10.5, 3.3, 4.0, 2.08], (6.0, 100.0, 23)),
            ("M8", [14.0, 4.4, 5.0, 2.6], (8.0, 100.0, 22)),
        ],
    );
}

#[test]
fn iso_10642_countersunk_heads() {
    check_head(
        Head::Countersunk,
        "ISO 10642",
        &[
            ("M2", [4.7, 1.35, 1.3, 0.75], (3.0, 20.0, 10)),
            ("M2.5", [5.88, 1.69, 1.5, 1.0], (3.0, 20.0, 10)),
            ("M3", [6.72, 1.86, 2.0, 1.1], (4.0, 50.0, 17)),
            ("M4", [8.96, 2.48, 2.5, 1.4], (5.0, 60.0, 18)),
            ("M5", [11.2, 3.1, 3.0, 1.75], (6.0, 100.0, 23)),
            ("M6", [13.44, 3.72, 4.0, 2.2], (8.0, 100.0, 22)),
            ("M8", [17.92, 4.96, 5.0, 2.9], (10.0, 100.0, 21)),
        ],
    );
}

#[test]
fn hexagon_nuts() {
    for (style, standard, heights) in [
        (
            NutStyle::Hex,
            "ISO 4032",
            [1.6, 2.0, 2.4, 3.2, 4.7, 5.2, 6.8],
        ),
        (
            NutStyle::Thin,
            "ISO 4035",
            [1.2, 1.6, 1.8, 2.2, 2.7, 3.2, 4.0],
        ),
    ] {
        assert_eq!(parts().nut_standard(style), Some(standard));
        let have: Vec<(&str, f64, f64)> = parts()
            .nuts(style)
            .iter()
            .map(|(n, nut)| (*n, nut.flats_mm, nut.height_mm))
            .collect();
        let flats = [4.0, 5.0, 5.5, 7.0, 8.0, 10.0, 13.0];
        let names = ["M2", "M2.5", "M3", "M4", "M5", "M6", "M8"];
        let want: Vec<(&str, f64, f64)> = names
            .into_iter()
            .zip(flats)
            .zip(heights)
            .map(|((n, s), m)| (n, s, m))
            .collect();
        assert_eq!(have, want, "{standard}");
    }
}

#[test]
fn cnc_kitchen_inserts() {
    // Length, knurls, smooth end, hole, hole's depth and wall, in mm.
    let want = [
        ("M2x3", [3.0, 3.6, 3.1, 3.2, 4.0, 1.3]),
        ("M2.5x4", [4.0, 4.6, 3.9, 4.0, 5.0, 1.6]),
        ("M3x3", [3.0, 4.6, 3.9, 4.0, 4.0, 1.6]),
        ("M3x5.7", [5.7, 4.6, 3.9, 4.0, 6.7, 1.6]),
        ("M4x4", [4.0, 6.3, 5.5, 5.6, 5.0, 2.1]),
        ("M4x8.1", [8.1, 6.3, 5.5, 5.6, 9.1, 2.1]),
        ("M5x5.8", [5.8, 7.1, 6.3, 6.4, 6.8, 2.1]),
        ("M5x9.5", [9.5, 7.1, 6.3, 6.4, 10.5, 2.6]),
        ("M6x12.7", [12.7, 8.7, 7.9, 8.0, 13.7, 3.3]),
    ];
    assert_eq!(parts().insert_maker(), "CNC Kitchen");
    assert_eq!(parts().inserts().len(), want.len());
    for (name, dims) in want {
        let (_, i) = parts().insert(name).unwrap();
        let have = [
            i.length_mm,
            i.outer_d_mm,
            i.pilot_d_mm,
            i.hole_d_mm,
            i.hole_depth_mm,
            i.wall_mm,
        ];
        assert_eq!(have, dims, "{name}");
    }
}

#[test]
fn ball_bearings() {
    // d, D, B and r in mm, and the housing shoulder's opening.
    type Row = (&'static str, [f64; 4], Option<(f64, f64)>);
    let want: [Row; 26] = [
        ("623", [3.0, 10.0, 4.0, 0.15], Some((8.2, 8.8))),
        ("624", [4.0, 13.0, 5.0, 0.2], Some((11.2, 11.2))),
        ("625", [5.0, 16.0, 5.0, 0.3], Some((13.3, 13.6))),
        ("626", [6.0, 19.0, 6.0, 0.3], Some((16.5, 16.6))),
        ("627", [7.0, 22.0, 7.0, 0.3], Some((19.2, 19.6))),
        ("608", [8.0, 22.0, 7.0, 0.3], Some((19.2, 20.0))),
        ("609", [9.0, 24.0, 7.0, 0.3], Some((21.2, 22.0))),
        ("629", [9.0, 26.0, 8.0, 0.3], Some((22.6, 23.6))),
        ("694", [4.0, 11.0, 4.0, 0.15], Some((9.9, 10.2))),
        ("695", [5.0, 13.0, 4.0, 0.2], Some((11.2, 11.6))),
        ("696", [6.0, 15.0, 5.0, 0.2], Some((13.0, 13.6))),
        ("697", [7.0, 17.0, 5.0, 0.3], Some((14.3, 15.0))),
        ("698", [8.0, 19.0, 6.0, 0.3], Some((16.7, 17.0))),
        ("699", [9.0, 20.0, 6.0, 0.3], Some((17.5, 18.0))),
        ("6000", [10.0, 26.0, 8.0, 0.3], Some((22.6, 24.0))),
        ("6200", [10.0, 30.0, 9.0, 0.6], Some((24.8, 25.8))),
        ("6800", [10.0, 19.0, 5.0, 0.3], Some((16.3, 17.0))),
        ("6900", [10.0, 22.0, 6.0, 0.3], Some((18.2, 20.0))),
        ("688ZZ", [8.0, 16.0, 5.0, 0.2], Some((14.2, 14.6))),
        ("MR115ZZ", [5.0, 11.0, 4.0, 0.15], Some((9.9, 10.2))),
        ("6801ZZ", [12.0, 21.0, 5.0, 0.3], None),
        ("MR85ZZ", [5.0, 8.0, 2.5, 0.1], None),
        ("MR105ZZ", [5.0, 10.0, 4.0, 0.15], Some((8.4, 8.8))),
        ("6700ZZ", [10.0, 15.0, 4.0, 0.1], Some((14.04, 14.2))),
        ("MR126ZZ", [6.0, 12.0, 4.0, 0.15], None),
        ("MR128ZZ", [8.0, 12.0, 3.5, 0.1], None),
    ];
    assert_eq!(parts().bearings().len(), want.len());
    for (name, dims, shoulder) in want {
        let (_, b) = parts().bearing(name).unwrap();
        let have = [b.bore_d_mm, b.outer_d_mm, b.width_mm, b.chamfer_mm];
        assert_eq!(have, dims, "{name}");
        let have = b.shoulder_mm.map(|s| (s.min, s.max));
        assert_eq!(have, shoulder, "{name}");
    }
    let capped: Vec<&str> = parts()
        .bearings()
        .iter()
        .filter(|(_, b)| b.capped_same_size)
        .map(|(n, _)| *n)
        .collect();
    assert_eq!(
        capped,
        [
            "623", "694", "624", "695", "625", "696", "626", "697", "698", "608", "6800"
        ]
    );
}
