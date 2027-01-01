//! A part that is printed in pieces, each of which follows it (F-803;
//! Appendix B, section 2; architecture, "Split parts").

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use acw_core::graph::BasePlane;
use acw_core::mirrored::{self, Mirrored};
use acw_core::pieces::{self, PieceOf, Side};
use acw_core::rebuild::{part_request, part_version};
use acw_core::transaction::{NoJournal, Source, Transactions};
use acw_core::{ChangeSet, Error, Intent, ProjectState, display};
use acw_rules::fit::default_table;
use serde_json::{Value, json};

fn why() -> Intent {
    Intent {
        part: None,
        feature: None,
        text: "why".into(),
        author: acw_core::Author::User,
        at: "2026-12-29T00:00:00Z".into(),
    }
}

fn target(material: &str) -> Value {
    json!({
        "printer": { "id": "bambu-lab-p1s" },
        "material": acw_rules::builtin_material(material).unwrap().unwrap(),
        "fit_table": default_table("bambu-lab-p1s", material).unwrap().unwrap(),
    })
}

/// A plate of 400 x 40 x 10 mm in x and y, cut at `cuts` along x, then
/// `features` on it.
fn deck(cuts: &[&str], features: &[Value]) -> Value {
    let mut all = vec![
        json!({ "type": "sketch", "id": "s", "intent": "why", "on": { "plane": "XY" },
                "entities": [{ "id": "p", "rect": { "centre": ["0 mm", "0 mm"],
                               "length": "400 mm", "width": "40 mm" } }] }),
        json!({ "type": "extrude", "id": "plate", "intent": "why", "profile": "s",
                "distance": "wall_t", "operation": "new" }),
    ];
    all.extend(features.iter().cloned());
    let mut graph = json!({
        "schema_version": 1, "part": "deck", "name": "Deck", "bodies": ["main"],
        "aliases": { "top": "plate.end" }, "features": all,
    });
    if !cuts.is_empty() {
        let cuts: Vec<Value> = (1..)
            .zip(cuts)
            .map(|(n, at)| json!({ "id": format!("c{n}"), "across": "X", "at": at }))
            .collect();
        graph["split"] = json!({ "cuts": cuts });
    }
    graph
}

fn hole(id: &str, x: &str) -> Value {
    json!({ "type": "hole", "id": id, "intent": "why", "on": { "face": "top" },
            "kind": "heat_insert", "size": "M3x5.7", "at": [{ "id": "a", "at": [x, "0 mm"] }] })
}

fn number(said: &str) -> Value {
    json!({ "type": "text", "id": pieces::NUMBER, "intent": "why", "on": { "face": "top" },
            "text": said, "style": "engraved", "height": "6 mm", "depth": "0.6 mm",
            "at": ["0 mm", "0 mm"] })
}

fn piece(number: u32, sides: &[(&str, Side)]) -> Value {
    let link = PieceOf {
        of: "deck".into(),
        number,
        sides: sides
            .iter()
            .map(|(c, side)| (c.to_string(), *side))
            .collect(),
        intent: "in_two".into(),
    };
    pieces::graph(&format!("deck_{number}"), &format!("Deck {number}"), &link)
}

/// The deck in two pieces, cut at `cut_x`.
fn in_two(features: &[Value]) -> ProjectState {
    let change = ChangeSet::default()
        .set_parameter("wall_t", "10 mm")
        .set_parameter("cut_x", "20 mm")
        .add_intent("why", why())
        .add_intent("in_two", why())
        .set_target("pla", target("pla"))
        .set_target("petg", target("petg"))
        .set_default_target(Some("pla"))
        .set_part("deck", deck(&["cut_x"], features))
        .set_part("deck_1", piece(1, &[("c1", Side::Before)]))
        .set_part("deck_2", piece(2, &[("c1", Side::After)]));
    changed(&ProjectState::new(), change)
}

fn changed(state: &ProjectState, change: ChangeSet) -> ProjectState {
    let mut after = state.clone();
    after.apply(&change).unwrap();
    after
}

fn features(state: &ProjectState, part: &str) -> Vec<Value> {
    let values = state.params().evaluate();
    let request = part_request(state, part, &values).unwrap().unwrap();
    request["features"].as_array().unwrap().clone()
}

fn version(state: &ProjectState, part: &str) -> String {
    let values = state.params().evaluate();
    part_version(state, part, &values).unwrap().unwrap()
}

fn refused(state: &ProjectState, part: &str) -> (String, String) {
    let values = state.params().evaluate();
    match part_request(state, part, &values).unwrap_err() {
        Error::Feature { field, message, .. } => (field, message),
        other => panic!("{other}"),
    }
}

fn with_own(state: &ProjectState, part: &str, feature: Value) -> ChangeSet {
    let mut graph = state.part(part).unwrap().clone();
    graph["features"].as_array_mut().unwrap().push(feature);
    ChangeSet::default().set_part(part, graph)
}

#[test]
fn a_piece_is_built_as_the_whole_part_and_then_cut() {
    let state = in_two(&[hole("seat", "50 mm")]);
    let whole = features(&state, "deck");
    let second = features(&state, "deck_2");
    assert_eq!(second[..whole.len()], whole[..]);
    let mut cut = second[whole.len()..].to_vec();
    cut[0].as_object_mut().unwrap().remove("hash");
    assert_eq!(
        cut,
        [json!({ "id": "cut_piece", "type": "cut_piece",
                 "sides": [{ "cut": "c1", "across": "X", "at_mm": 20.0, "side": "after" }] })]
    );
    assert_eq!(pieces::of(&state, "deck"), ["deck_1", "deck_2"]);
    assert_eq!(pieces::whole(&state, "deck_2"), Some("deck"));
    assert!(pieces::is_split(&state, "deck") && !pieces::is_split(&state, "deck_1"));
    assert_eq!(
        pieces::face(&state, "deck_1", "c1").as_deref(),
        Some("cut_piece[c1].face")
    );
}

#[test]
fn an_edit_of_the_whole_part_is_in_every_piece_in_the_same_step() {
    let before = in_two(&[]);
    let after = changed(
        &before,
        ChangeSet::default().set_part("deck", deck(&["cut_x"], &[hole("seat", "50 mm")])),
    );
    for part in ["deck_1", "deck_2"] {
        assert!(features(&after, part).iter().any(|f| f["id"] == "seat"));
        assert_ne!(version(&before, part), version(&after, part));
    }
}

#[test]
fn a_cut_that_moves_moves_for_both_and_changes_no_whole() {
    let before = in_two(&[]);
    let after = changed(
        &before,
        ChangeSet::default().set_parameter("cut_x", "-30 mm"),
    );
    for part in ["deck_1", "deck_2"] {
        let made = features(&after, part);
        assert_eq!(made.last().unwrap()["sides"][0]["at_mm"], -30.0);
        assert_ne!(version(&before, part), version(&after, part));
    }
    assert_eq!(version(&before, "deck"), version(&after, "deck"));
}

#[test]
fn a_piece_has_features_of_its_own_and_keeps_them_through_an_edit() {
    let state = in_two(&[]);
    let state = changed(&state, with_own(&state, "deck_1", number("1")));
    let own = |state: &ProjectState, part: &str| -> Vec<String> {
        let own = pieces::own(state, part).iter();
        own.map(|f| f["id"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(own(&state, "deck_1"), [pieces::NUMBER]);
    assert!(own(&state, "deck_2").is_empty());
    assert_eq!(own(&state, "deck"), ["s", "plate"]);
    let after = changed(
        &state,
        ChangeSet::default().set_part("deck", deck(&["cut_x"], &[hole("seat", "50 mm")])),
    );
    assert_eq!(own(&after, "deck_1"), [pieces::NUMBER]);
    let made = features(&after, "deck_1");
    let ids: Vec<&str> = made.iter().map(|f| f["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["s", "plate", "seat", "cut_piece", pieces::NUMBER]);
    assert_eq!(pieces::owner(&after, "deck_1", "seat"), "deck");
    assert_eq!(pieces::owner(&after, "deck_1", pieces::NUMBER), "deck_1");
}

#[test]
fn what_a_piece_takes_from_the_whole_is_changed_there_alone() {
    let state = in_two(&[hole("seat", "50 mm")]);
    let mut graph = state.part("deck_2").unwrap().clone();
    graph["features"][2]["at"][0]["at"][0] = json!("60 mm");
    let mut after = state.clone();
    let err = after
        .apply(&ChangeSet::default().set_part("deck_2", graph))
        .unwrap_err();
    let Error::Piece { part, whole } = err else {
        panic!("{err}")
    };
    assert_eq!((part.as_str(), whole.as_str()), ("deck_2", "deck"));
}

#[test]
fn a_new_feature_may_not_be_called_as_one_of_a_piece() {
    let state = in_two(&[]);
    let state = changed(&state, with_own(&state, "deck_1", number("1")));
    let mut after = state.clone();
    let err = after
        .apply(&ChangeSet::default().set_part("deck", deck(&["cut_x"], &[number("x")])))
        .unwrap_err();
    assert!(
        matches!(&err, Error::PieceHas { piece, feature, .. }
                 if piece == "deck_1" && feature == pieces::NUMBER),
        "{err}"
    );
}

#[test]
fn its_file_holds_what_is_its_own_and_reads_back_whole() {
    let state = in_two(&[hole("seat", "50 mm")]);
    let state = changed(&state, with_own(&state, "deck_1", number("1")));
    let whole = state.part("deck_1").unwrap();
    let file = pieces::as_written(whole).into_owned();
    let kept: Vec<&str> = file["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert_eq!(kept, [pieces::NUMBER]);
    assert_eq!(file["bodies"], json!([]));
    assert_eq!(file.get("aliases"), None);
    assert_eq!(file["piece"]["sides"], json!({ "c1": "before" }));
    let read = changed(&state, ChangeSet::default().set_part("deck_1", file));
    assert_eq!(read.part("deck_1"), Some(whole));
}

#[test]
fn undo_takes_the_pieces_back_with_the_whole() {
    let mut project = Transactions::new(in_two(&[]), 1);
    let before = project.state().clone();
    let change = ChangeSet::default().set_part("deck", deck(&["cut_x"], &[hole("a", "50 mm")]));
    let revision = project
        .edit(
            Source::Hand,
            "a hole",
            change,
            project.revision(),
            &mut NoJournal,
        )
        .unwrap()
        .unwrap();
    let features =
        |project: &Transactions| project.state().part("deck_2").unwrap()["features"].clone();
    assert_eq!(features(&project)[2]["id"], "a");
    project
        .undo(Source::Hand, revision, &mut NoJournal)
        .unwrap();
    assert_eq!(project.state(), &before);
}

/// The pieces, and the pin that joins them, go by the name of the part, which
/// may say something else than its id. A name the user gave stays.
#[test]
fn the_pieces_and_their_pin_are_called_after_the_whole() {
    let mut whole = deck(&["cut_x"], &[]);
    whole["name"] = json!("Floor");
    whole["split"]["joints"] = json!([{ "id": "deck_joint_1_2", "cut": "c1",
        "between": ["deck_1", "deck_2"], "kind": "pins", "loose": "deck_joint_1_2_pin" }]);
    let mut unnamed = piece(1, &[("c1", Side::Before)]);
    unnamed["name"].take();
    let pin = |id: &str| {
        let mut pin = deck(&[], &[]);
        (pin["part"], pin["name"]) = (json!(id), Value::Null);
        pin
    };
    let change = ChangeSet::default()
        .set_part("deck", whole)
        .set_part("deck_1", unnamed.clone())
        .set_part("deck_rear", unnamed)
        .set_part("deck_joint_1_2_pin", pin("deck_joint_1_2_pin"))
        .set_part("safety_pin", pin("safety_pin"));
    let names = display::of_parts(&changed(&in_two(&[]), change));
    for (id, name) in [
        ("deck_1", "Floor 1"),
        ("deck_2", "Deck 2"),
        ("deck_rear", "Deck rear"),
        ("deck_joint_1_2_pin", "Floor pin 1-2"),
        ("safety_pin", "Safety pin"),
    ] {
        assert_eq!(names[id], name);
    }
}

#[test]
fn an_id_with_the_number_of_a_piece_is_told_from_one_that_says_what_it_is() {
    for id in ["deck_1", "deck_12", "deck_piece_2", "deck_piece_2_3"] {
        assert!(pieces::is_numbered("deck", id), "{id}");
    }
    for id in [
        "deck",
        "deck_",
        "deck_rear",
        "deck_piece_",
        "deck2",
        "floor_1",
    ] {
        assert!(!pieces::is_numbered("deck", id), "{id}");
    }
}

#[test]
fn a_piece_is_made_of_what_the_whole_is_until_it_has_a_target_of_its_own() {
    let state = in_two(&[hole("seat", "50 mm")]);
    let bore = |state: &ProjectState, part: &str| {
        features(state, part)[2]["diameter_mm"].as_f64().unwrap()
    };
    let as_pla = bore(&state, "deck_2");
    let mut graph = state.part("deck").unwrap().clone();
    graph["target"] = json!("petg");
    let after = changed(&state, ChangeSet::default().set_part("deck", graph));
    for part in ["deck_1", "deck_2"] {
        assert_eq!(after.target_of(part), after.target_of("deck"));
        assert_eq!(bore(&after, part), bore(&after, "deck"));
    }
    assert_eq!(as_pla, bore(&state, "deck"));
}

#[test]
fn an_image_of_the_whole_has_pieces_of_its_own() {
    let state = in_two(&[]);
    let link = Mirrored {
        of: "deck".into(),
        plane: BasePlane::Xz,
        intent: "why".into(),
        texts: BTreeMap::new(),
    };
    let mut image = mirrored::graph("deck_r", Some("Right deck"), &link);
    image["split"] = json!({ "cuts": [{ "id": "c1", "across": "X", "at": "0 mm" }] });
    let mut half = piece(1, &[("c1", Side::After)]);
    half["part"] = json!("deck_r_1");
    half["piece"]["of"] = json!("deck_r");
    let state = changed(
        &state,
        ChangeSet::default()
            .set_part("deck_r", image)
            .set_part("deck_r_1", half),
    );
    let kinds: Vec<Value> = features(&state, "deck_r_1")
        .iter()
        .map(|f| f["type"].clone())
        .collect();
    assert_eq!(kinds, ["sketch", "extrude", "mirror_image", "cut_piece"]);
    // An edit of the original goes through the image into its piece.
    let after = changed(
        &state,
        ChangeSet::default().set_part("deck", deck(&["cut_x"], &[hole("seat", "50 mm")])),
    );
    assert!(
        features(&after, "deck_r_1")
            .iter()
            .any(|f| f["id"] == "seat")
    );
    assert_eq!(pieces::source(&after, "deck_r_1"), "deck");
}

#[test]
fn a_cut_that_is_gone_says_so_and_the_piece_comes_back_with_it() {
    let state = in_two(&[]);
    let without = changed(
        &state,
        ChangeSet::default().set_part("deck", deck(&[], &[])),
    );
    let (field, message) = refused(&without, "deck_1");
    assert_eq!(field, "piece.of");
    assert!(message.contains("not cut there any more"), "{message}");
    let back = changed(
        &without,
        ChangeSet::default().set_part("deck", deck(&["cut_x"], &[])),
    );
    assert_eq!(back.part("deck_1"), state.part("deck_1"));
}

#[test]
fn a_piece_of_a_piece_is_none() {
    let state = in_two(&[]);
    let mut other = piece(3, &[("c1", Side::Before)]);
    other["piece"]["of"] = json!("deck_1");
    let state = changed(&state, ChangeSet::default().set_part("deck_3", other));
    assert_eq!(refused(&state, "deck_3").0, "piece.of");
}

#[test]
fn a_cut_names_the_parameter_it_uses() {
    let state = in_two(&[]);
    let after = changed(&state, ChangeSet::default().set_parameter("cut_x", "2"));
    let (field, _) = refused(&after, "deck_1");
    assert!(field.contains("at"), "{field}");
}
