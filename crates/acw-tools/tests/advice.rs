//! ACW-212 (F-201, F-214): a refused call tells a model what is right, so
//! that it does not send the same call again. One test for each mistake a
//! local 8B model made over and over in the evaluation run of 2026-12-25.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used)]

use acw_core::transaction::NoJournal;
use acw_core::{ProjectState, Transactions};
use acw_tools::{
    CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Event, Geometry, MemoryLog, Phase,
    Registry, ReplayPolicy, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-25T18:00:00Z";

/// A stand-in for the worker that builds whatever the core sends it.
struct Kernel;

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let bodies: serde_json::Map<String, Value> = request["features"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["type"] == "extrude")
            .map(|f| (f["id"].as_str().unwrap().to_string(), json!({})))
            .collect();
        Ok(json!({ "part": request["part"], "bodies": bodies, "references": [] }))
    }

    fn query(&mut self, _: &Value) -> Result<Value, ToolError> {
        Err(ToolError::new(ErrorCode::KernelFailed, "not asked here"))
    }
}

/// An empty project.
fn empty() -> CommandPath {
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel),
        Transactions::new(ProjectState::new(), 0),
    )
}

/// An empty project with a turn of the assistant open.
fn turn() -> (CommandPath, MemoryLog) {
    let mut path = empty();
    let mut log = MemoryLog::default();
    path.begin(&Context::agent(Phase::Act), 0, AT, &mut log)
        .unwrap();
    (path, log)
}

fn request<'a>(tool: &'a str, input: &'a Value) -> Request<'a> {
    Request {
        tool,
        input,
        confirmation: None,
        at: AT,
    }
}

fn act(turn: &mut (CommandPath, MemoryLog), tool: &str, input: &Value) -> Envelope {
    let ctx = Context::agent(Phase::Act);
    turn.0.call(&ctx, request(tool, input), &mut turn.1)
}

fn refused(envelope: Envelope) -> ToolError {
    assert!(!envelope.ok, "{envelope:?}");
    envelope.error.unwrap()
}

/// A turn whose project has the empty part `plate`.
fn with_a_part() -> (CommandPath, MemoryLog) {
    let mut turn = turn();
    let plate = json!({ "part": "plate" });
    let made = act(&mut turn, "create_part", &plate);
    assert!(made.ok, "{made:?}");
    turn
}

fn sketch(on: Value, entities: Value) -> Value {
    json!({ "part": "plate", "id": "outline", "on": on, "entities": entities,
            "intent": "The outline of the plate" })
}

fn rect() -> Value {
    json!({ "id": "o", "rect": { "centre_mm": [0, 0], "length_mm": 60, "width_mm": 40 } })
}

fn plan(assertions: Value) -> Value {
    json!({ "steps": ["A plate of 60 x 40 x 6 mm"], "assertions": assertions })
}

/// What `submit_plan` answers in the clarify phase.
fn planned(input: &Value) -> Envelope {
    let (mut path, mut log) = turn();
    let ctx = Context::agent(Phase::Clarify);
    path.call(&ctx, request("submit_plan", input), &mut log)
}

/// The refusal's right line, sent in the place of the refused one.
fn mended(input: &Value, at: usize, err: &ToolError) -> Value {
    let mut input = input.clone();
    input["assertions"][at] = err.example.clone().unwrap();
    input
}

#[test]
fn an_entity_without_an_id_says_where_and_shows_one() {
    let mut turn = with_a_part();
    let entities = json!([
        { "rect": { "centre_mm": [0, 0], "length_mm": 60, "width_mm": 40 } },
        { "id": "b", "circle": { "centre_mm": [-20, 0], "d_mm": 5 } },
        { "circle": { "centre_mm": [20, 0], "d_mm": 5 } }
    ]);
    let input = sketch(json!({ "plane": "XY" }), entities);
    let err = refused(act(&mut turn, "add_sketch", &input));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("entities[0].id"));
    // The sketch has an id, so the message says which id is missing, and
    // names every entity without one at once.
    assert_eq!(
        err.message,
        "missing field `id` in entities[0] and entities[2]: each entity has an id of its own, \
         beside the sketch's, that names the faces made from it"
    );
    // The model's own entity with an id, so that nothing else changes.
    assert_eq!(
        err.example,
        Some(json!({ "id": "rect_1",
                     "rect": { "centre_mm": [0, 0], "length_mm": 60, "width_mm": 40 } }))
    );

    let mut right = input.clone();
    right["entities"][0] = err.example.clone().unwrap();
    right["entities"][2]["id"] = json!("circle_3");
    let made = act(&mut turn, "add_sketch", &right);
    assert!(made.ok, "{made:?}");
}

/// The same for the entities `edit_sketch` adds, and for the other ways a
/// model gets an entity wrong: the example is one the tool takes.
#[test]
fn a_wrong_entity_is_answered_with_a_right_one() {
    let mut turn = with_a_part();
    let made = act(
        &mut turn,
        "add_sketch",
        &sketch(json!({ "plane": "XY" }), json!([rect()])),
    );
    assert!(made.ok, "{made:?}");
    let wrong = [
        json!({ "circle": { "centre_mm": [0, 0], "d_mm": 9 } }),
        json!({ "id": "c", "circle": { "centre_mm": [0, 0], "r_mm": 4.5 } }),
        json!({ "id": "c", "type": "circle", "centre_mm": [0, 0], "d_mm": 9 }),
        json!({ "id": "c", "circle": "9 mm" }),
        json!({ "id": "C 1", "slot": { "from_mm": [0, 0], "to_mm": [10, 0] } }),
        json!({ "id": "c", "slot": {} }),
        json!({ "id": "c", "polygon": { "across_corners_mm": 12 } }),
        json!({ "id": "c", "arc": { "centre_mm": [0, 0] } }),
        json!({ "id": "c", "line": { "start": [0, 0] } }),
        json!({ "id": "c", "point": [0, 0] }),
        json!({ "id": "c", "rectangle": { "length_mm": 9 } }),
        json!("circle"),
    ];
    for entity in wrong {
        let input = json!({ "part": "plate", "id": "outline", "upsert": [entity],
                            "intent": "A hole" });
        let err = refused(act(&mut turn, "edit_sketch", &input));
        assert!(
            err.field.as_deref().unwrap().starts_with("upsert[0]"),
            "{err:?}"
        );
        let mut right = input.clone();
        right["upsert"][0] = err.example.clone().unwrap();
        // The input reads: what the core makes of the shape is another
        // question.
        let again = act(&mut turn, "edit_sketch", &right);
        let read = again.error.as_ref().is_none_or(|e| {
            e.code != ErrorCode::InvalidInput
                || !e.field.as_deref().unwrap_or("").starts_with("upsert")
        });
        assert!(read, "{entity} gave {right}: {again:?}");
    }
}

#[test]
fn the_first_sketch_of_a_part_goes_on_a_plane() {
    let mut turn = with_a_part();
    for face in ["bottom", "plate", "front", "plate.start"] {
        let input = sketch(json!({ "face": face }), json!([rect()]));
        let err = refused(act(&mut turn, "add_sketch", &input));
        assert_eq!(
            err.message,
            "part \"plate\" has no body yet, so it has no face to draw on: its first sketch \
             goes on a base plane, XY, XZ or YZ",
            "{face}"
        );
        assert_eq!(err.example, Some(json!({ "on": { "plane": "XY" } })));
        let mut right = input.clone();
        right["on"] = err.example.as_ref().unwrap()["on"].clone();
        assert!(act(&mut turn, "add_sketch", &right).ok);
        // The part has a sketch now and still no body.
        turn.0
            .step_back(&Context::agent(Phase::Act), AT, &mut turn.1)
            .unwrap();
    }
}

#[test]
fn a_face_a_part_does_not_have_names_those_it_has() {
    let mut turn = with_a_part();
    let outline = sketch(json!({ "plane": "XY" }), json!([rect()]));
    assert!(act(&mut turn, "add_sketch", &outline).ok);
    let hole = json!({ "part": "plate", "id": "holes", "kind": "plain", "diameter_mm": 5,
                       "on": "top", "at": [{ "id": "a", "at_mm": [0, 0] }],
                       "depth_mm": "through", "intent": "Two holes" });
    // Before the part has a body, no name of a face is right.
    let err = refused(act(&mut turn, "add_hole", &hole));
    assert!(err.message.contains("make a body of it"), "{err:?}");
    let body = json!({ "part": "plate", "id": "base", "profile": "outline", "distance_mm": 6,
                       "operation": "new", "intent": "The plate" });
    let made = act(&mut turn, "add_extrude", &body);
    assert!(made.ok, "{made:?}");
    let err = refused(act(&mut turn, "add_hole", &hole));
    assert!(err.message.contains("base.end"), "{err:?}");
    assert!(err.message.contains("find_faces"), "{err:?}");
    // A name in the place of the object, and an object with a wrong name.
    assert!(
        err.message.starts_with(
            "invalid type: string \"top\", expected an object with a face's name, such as \
             {\"face\": \"base.end\"}"
        ),
        "{err:?}"
    );
    assert_eq!(err.example, Some(json!({ "on": { "face": "base.end" } })));
    let mut wrong = hole.clone();
    wrong["on"] = json!({ "face": "top" });
    let err = refused(act(&mut turn, "add_hole", &wrong));
    assert!(err.message.contains("neither an alias"), "{err:?}");
    wrong["on"] = err.example.as_ref().unwrap()["on"].clone();
    let made = act(&mut turn, "add_hole", &wrong);
    assert!(made.ok, "{made:?}");

    // A cut that runs through has no end, so the plate's end is still the
    // one to name. An end that is refused itself is not named again.
    let mut window = sketch(json!({ "face": "base.end" }), json!([rect()]));
    window["id"] = json!("window_outline");
    assert!(act(&mut turn, "add_sketch", &window).ok);
    let cut = json!({ "part": "plate", "id": "window", "profile": "window_outline",
                      "distance_mm": "through", "direction": "reverse", "operation": "cut",
                      "intent": "A window" });
    let made = act(&mut turn, "add_extrude", &cut);
    assert!(made.ok, "{made:?}");
    wrong["id"] = json!("more");
    wrong["on"] = json!({ "face": "top" });
    let err = refused(act(&mut turn, "add_hole", &wrong));
    assert_eq!(err.example, Some(json!({ "on": { "face": "base.end" } })));
    wrong["on"] = json!({ "face": "base.top" });
    let answer = act(&mut turn, "add_hole", &wrong);
    if let Some(err) = answer.error {
        assert_eq!(err.example, None, "{err:?}");
        assert!(err.message.contains("find_faces"), "{err:?}");
    }
}

#[test]
fn an_assertion_without_a_part_says_which_and_shows_one() {
    let input = plan(json!([
        { "id": "length", "kind": "size", "axis": "X", "min_mm": 59.9, "max_mm": 60.1 },
        { "id": "holes", "kind": "hole", "part": "bracket", "feature": "holes" },
        { "id": "width", "kind": "size", "axis": "Y", "min_mm": 39.9, "max_mm": 40.1 },
        { "id": "apart", "kind": "no_collisions" },
        { "id": "whole", "kind": "can_be_assembled" }
    ]));
    let err = refused(planned(&input));
    assert_eq!(err.field.as_deref(), Some("assertions[0].part"));
    assert_eq!(
        err.message,
        "assertions[0] and assertions[2] have no `part`: an assertion names the part it is \
         about, by the id that create_part will give it"
    );
    // The part the plan names elsewhere, and the rest as it was sent.
    assert_eq!(
        err.example,
        Some(
            json!({ "id": "length", "kind": "size", "part": "bracket", "axis": "X",
                     "min_mm": 59.9, "max_mm": 60.1 })
        )
    );
}

/// What the local model made of the refusal above: the part in the place of
/// the id.
#[test]
fn an_assertion_without_an_id_says_that_it_has_both() {
    let size = |axis: &str| json!({ "kind": "size", "part": "plate", "axis": axis, "min_mm": 5 });
    let input = plan(json!([size("X"), size("Y")]));
    let err = refused(planned(&input));
    assert_eq!(err.field.as_deref(), Some("assertions[0].id"));
    assert_eq!(
        err.message,
        "missing field `id` in assertions[0] and assertions[1]: each assertion has an id of \
         its own, beside its part"
    );
    assert_eq!(
        err.example,
        Some(json!({ "id": "size_1", "kind": "size", "part": "plate", "axis": "X", "min_mm": 5 }))
    );
}

/// The ids the local model sent once it had every other field right. Told
/// only what an id looks like, it sent `size_X` for `plate_size_X`.
#[test]
fn an_id_with_a_capital_letter_says_how_to_write_it() {
    let size = |id: &str, axis: &str| json!({ "id": id, "kind": "size", "part": "plate", "axis": axis, "min_mm": 5 });
    let input = plan(json!([
        size("plate_size_X", "X"),
        size("plate_size_Y", "Y"),
        size("height", "Z"),
        size("Breite außen", "Y")
    ]));
    let err = refused(planned(&input));
    assert_eq!(err.field.as_deref(), Some("assertions[0].id"));
    assert_eq!(
        err.message,
        "\"plate_size_X\" is not an id: a lower-case letter, then a-z, 0-9 or _. Write \
         \"plate_size_x\". The same rule is broken by the `id` of assertions[1] and assertions[3]"
    );
    assert_eq!(err.example, Some(size("plate_size_x", "X")));

    // A part that is named the same way, with every id right.
    let mut input = plan(json!([size("length", "X")]));
    input["assertions"][0]["part"] = json!("Motor Mount");
    let err = refused(planned(&input));
    assert!(
        err.message.ends_with("Write \"motor_mount\""),
        "{}",
        err.message
    );
    assert_eq!(err.example.as_ref().unwrap()["part"], "motor_mount");

    // The id it would be is taken: the example has a free one.
    let input = plan(json!([size("size_x", "X"), size("size_X", "X")]));
    let err = refused(planned(&input));
    assert!(err.message.ends_with("0-9 or _"), "{}", err.message);
    assert_eq!(err.example.as_ref().unwrap()["id"], "size_x_2");

    // So it is when two of them only differ in what they have wrong.
    let input = plan(json!([size("Size_x", "X"), size("size_X", "Y")]));
    let err = refused(planned(&input));
    assert!(
        err.message
            .ends_with("0-9 or _. The same rule is broken by the `id` of assertions[1]"),
        "{}",
        err.message
    );
    assert_eq!(err.example.as_ref().unwrap()["id"], "size_x_1");

    // What else names something keeps it too: without its point, the
    // assertion would be about every hole.
    let mut hole = json!({ "id": "bore", "kind": "hole", "part": "plate", "feature": "M3 Bores", "point": "A" });
    let err = refused(planned(&plan(json!([hole]))));
    assert!(
        err.message.ends_with("Write \"m3_bores\""),
        "{}",
        err.message
    );
    hole["feature"] = json!("m3_bores");
    hole["point"] = json!("a");
    assert_eq!(err.example, Some(hole));

    // One that starts with a digit has no spelling of its own.
    let input = plan(json!([size("60mm", "X")]));
    let err = refused(planned(&input));
    assert!(err.message.ends_with("0-9 or _"), "{}", err.message);
    assert_eq!(err.example.as_ref().unwrap()["id"], "size_1");
}

/// The same for the id of a sketch's entity, and for one that stands alone.
#[test]
fn every_id_says_how_to_write_it() {
    let mut turn = with_a_part();
    let mut outline = rect();
    outline["id"] = json!("Outline");
    let err = refused(act(
        &mut turn,
        "add_sketch",
        &sketch(json!({ "plane": "XY" }), json!([outline])),
    ));
    assert!(
        err.message.ends_with("Write \"outline\""),
        "{}",
        err.message
    );
    assert_eq!(err.example.as_ref().unwrap()["id"], "outline");
    let mut create = |part: &str| {
        refused(act(&mut turn, "create_part", &json!({ "part": part })))
            .message
            .clone()
    };
    let message = create("Seat Post");
    assert!(message.ends_with("Write \"seat_post\""), "{message}");
    // The part that is there is not the one to make.
    let message = create("Plate");
    assert!(message.ends_with("0-9 or _"), "{message}");
}

/// An entity the sketch has is not replaced by one whose id only looks like
/// its own.
#[test]
fn an_id_the_sketch_has_says_what_it_would_do() {
    let mut turn = with_a_part();
    let mut outline = rect();
    outline["id"] = json!("o");
    let made = act(
        &mut turn,
        "add_sketch",
        &sketch(json!({ "plane": "XY" }), json!([outline])),
    );
    assert!(made.ok, "{made:?}");
    let hole = json!({ "id": "O", "circle": { "centre_mm": [0, 0], "d_mm": 5 } });
    let input = json!({ "part": "plate", "id": "outline", "upsert": [hole], "intent": "A hole" });
    let err = refused(act(&mut turn, "edit_sketch", &input));
    assert!(
        err.message.ends_with(
            "0-9 or _. The sketch has \"o\" already: that id changes it, a new id adds one"
        ),
        "{}",
        err.message
    );
    assert_eq!(err.example.as_ref().unwrap()["id"], "circle_1");
    // A list of ids names the others as well.
    let input =
        json!({ "part": "plate", "id": "outline", "delete": ["O", "P", "q"], "intent": "None" });
    let err = refused(act(&mut turn, "edit_sketch", &input));
    assert!(
        err.message
            .ends_with("Write \"o\". The same rule is broken by delete[1]"),
        "{}",
        err.message
    );
}

#[test]
fn an_assertion_id_used_twice_names_all_that_have_it() {
    let size = |axis: &str| json!({ "id": "size", "kind": "size", "part": "plate", "axis": axis, "min_mm": 5 });
    let input = plan(json!([size("X"), size("Y"), size("Z")]));
    let err = refused(planned(&input));
    assert_eq!(err.field.as_deref(), Some("assertions[1].id"));
    assert_eq!(
        err.message,
        "assertions[0], assertions[1] and assertions[2] have the same id \"size\": each \
         assertion has an id of its own"
    );
    let mut right = json!({ "id": "size_2" });
    right.as_object_mut().unwrap().extend(
        size("Y")
            .as_object()
            .unwrap()
            .iter()
            .filter(|(name, _)| *name != "id")
            .map(|(name, value)| (name.clone(), value.clone())),
    );
    assert_eq!(err.example, Some(right));
}

#[test]
fn a_length_given_as_a_size_shows_its_range() {
    let line = |size: Value| {
        plan(
            json!([{ "id": "length", "kind": "size", "part": "plate", "axis": "X", "size": size }]),
        )
    };
    let right = json!({ "id": "length", "kind": "size", "part": "plate", "axis": "X",
                        "min_mm": 59.9, "max_mm": 60.1 });
    for size in [json!("60 mm"), json!("60mm"), json!("60"), json!(60)] {
        let input = line(size.clone());
        let err = refused(planned(&input));
        assert_eq!(err.example, Some(right.clone()), "{size}");
        assert!(planned(&mended(&input, 0, &err)).ok);
    }
    let err = refused(planned(&line(json!("60 mm"))));
    assert_eq!(err.field.as_deref(), Some("assertions[0].size"));
    assert_eq!(
        err.message,
        "`size` is the screw or bearing of a hole assertion, such as M3: a size assertion \
         gives its length in millimetres as min_mm and max_mm"
    );
    // A hole of 5 mm is a plain one.
    let input = plan(json!([
        { "id": "a", "kind": "hole", "part": "plate", "feature": "holes", "size": "5 mm" }
    ]));
    let err = refused(planned(&input));
    assert_eq!(
        err.example,
        Some(
            json!({ "id": "a", "kind": "hole", "part": "plate", "feature": "holes",
                     "hole_kind": "plain", "min_mm": 4.9, "max_mm": 5.1 })
        )
    );
}

/// A number or a name the call does not give is the model's to fill in: the
/// message says which of the example's are not its own.
#[test]
fn what_the_example_makes_up_is_named() {
    let answer = |line: Value| refused(planned(&plan(json!([line]))));
    let err = answer(json!({ "id": "a", "kind": "size", "part": "plate" }));
    assert!(
        err.message
            .ends_with("; in `example`, put your own axis, max_mm and min_mm"),
        "{}",
        err.message
    );
    // One the call has right is its own.
    let err = answer(json!({ "id": "a", "kind": "size", "part": "plate", "min_mm": 79.9 }));
    assert!(
        err.message.ends_with("; in `example`, put your own axis"),
        "{}",
        err.message
    );
    assert_eq!(err.example.as_ref().unwrap()["min_mm"], 79.9);
    assert_eq!(err.example.as_ref().unwrap().get("max_mm"), None);
    let err = answer(json!({ "id": "a", "kind": "hole", "hole_kind": "heat_insert" }));
    assert!(
        err.message
            .ends_with("; in `example`, put your own part and feature"),
        "{}",
        err.message
    );
    assert_eq!(
        err.example,
        Some(
            json!({ "id": "a", "kind": "hole", "part": "plate", "feature": "holes",
                     "hole_kind": "heat_insert" })
        )
    );
    // Nothing made up, nothing to say.
    let length =
        json!({ "id": "a", "kind": "size", "part": "plate", "axis": "X", "size": "80 mm" });
    assert!(!answer(length).message.contains("your own"));
}

/// A value that no form can put right gets no example: the message alone
/// knows which one would do.
#[test]
fn a_refused_value_is_not_shown_as_right() {
    let mut turn = with_a_part();
    let mut corners = rect();
    corners["rect"]["corner_radius_mm"] = json!(30);
    let point = json!({ "id": "s", "slot": { "from_mm": [0, 0], "to_mm": [0, 0], "width_mm": 5 } });
    for entity in [corners, point] {
        let input = sketch(json!({ "plane": "XY" }), json!([entity]));
        let err = refused(act(&mut turn, "add_sketch", &input));
        assert!(err.field.as_deref().unwrap().starts_with("entities[0]"));
        assert_eq!(err.example, None, "{err:?}");
    }
    let input = plan(json!([
        { "id": "a", "kind": "hole", "part": "plate", "feature": "inserts",
          "hole_kind": "heat_insert", "size": "M3" },
        { "id": "b", "kind": "clearance", "part": "plate", "ref": "inserts[a].floor",
          "to": "base.start", "min_mm": 1, "max_mm": 2 }
    ]));
    let err = refused(planned(&input));
    assert_eq!(err.field.as_deref(), Some("assertions[1].max_mm"));
    assert_eq!(err.example, None, "{err:?}");
}

/// The id shown for a new entity is not one the sketch has: copied, it
/// would put a hole in the place of the plate's outline.
#[test]
fn a_new_entity_never_gets_an_id_the_sketch_has() {
    let mut turn = with_a_part();
    let mut outline = rect();
    outline["id"] = json!("rect_1");
    let made = act(
        &mut turn,
        "add_sketch",
        &sketch(json!({ "plane": "XY" }), json!([outline])),
    );
    assert!(made.ok, "{made:?}");
    let window = json!({ "rect": { "centre_mm": [0, 0], "length_mm": 9, "width_mm": 9 } });
    let input =
        json!({ "part": "plate", "id": "outline", "upsert": [window], "intent": "A window" });
    let err = refused(act(&mut turn, "edit_sketch", &input));
    assert_eq!(err.example.as_ref().unwrap()["id"], "rect_2");
    assert!(
        err.message
            .ends_with("The id of an entity the sketch has changes that one, a new id adds one"),
        "{}",
        err.message
    );
}

/// Whatever is wrong with an assertion, the line the refusal shows is one
/// that `submit_plan` takes, of the kind that was sent.
#[test]
fn every_line_a_refusal_shows_is_a_right_one() {
    let faces = json!({ "ref": "holes[a].wall", "to": "base.side[o.south]" });
    let wrong = [
        json!({}),
        json!("The plate is 60 mm long"),
        json!({ "kind": "size" }),
        json!({ "id": "A 1", "kind": "size", "part": "The Plate" }),
        json!({ "id": "a", "kind": "size", "part": "plate" }),
        json!({ "id": "a", "kind": "size", "part": "plate", "axis": "length", "min_mm": 60 }),
        json!({ "id": "a", "kind": "size", "part": "plate", "axis": "X", "value_mm": 60 }),
        json!({ "id": "a", "kind": "size", "part": "plate", "axis": "X", "min_mm": 61, "max_mm": 60 }),
        json!({ "id": "a", "kind": "size", "part": "plate", "axis": "X", "min_mm": "60" }),
        json!({ "id": "a", "kind": "width", "part": "plate", "min_mm": 40 }),
        json!({ "id": "a", "kind": "hole", "part": "plate" }),
        json!({ "id": "a", "kind": "hole", "part": "plate", "min_mm": 5, "max_mm": 5.2 }),
        json!({ "id": "a", "kind": "hole", "part": "plate", "feature": "holes", "hole_kind": "plain", "size": "5" }),
        json!({ "id": "a", "kind": "hole", "part": "plate", "feature": "holes", "size": 608 }),
        json!({ "id": "a", "kind": "hole", "part": "plate", "feature": "holes", "hole_kind": "clearance", "min_mm": 3.4 }),
        json!({ "id": "a", "kind": "hole", "part": "plate", "feature": "holes", "count": 2 }),
        json!({ "id": "a", "kind": "clearance", "part": "plate" }),
        json!({ "id": "a", "kind": "clearance", "part": "plate", "ref": "the hole", "to": "edge", "min_mm": 5 }),
        json!({ "id": "a", "kind": "axis_distance", "part": "plate", "ref": faces["ref"], "to": faces["to"] }),
        json!({ "id": "a", "kind": "axis_distance", "part": "plate", "value": "40 mm" }),
        json!({ "id": "a", "kind": "position", "part": "plate" }),
        json!({ "id": "a", "kind": "position", "part": "plate", "axis": "Y", "min_mm": 2, "max_mm": -2 }),
        json!({ "id": "a", "kind": "position", "part": "plate", "place": "Front Left", "axis": "X", "max_mm": 0 }),
        json!({ "id": "a", "kind": "checks_pass" }),
        json!({ "id": "a", "kind": "checks_pass", "part": "plate", "min_mm": 1 }),
        json!({ "id": "a", "kind": "fits_target", "part": "plate", "size": "M3" }),
        json!({ "id": "a", "kind": "no_collisions", "axis": "X" }),
        json!({ "id": "a", "kind": "no_collisions", "min_mm": -1 }),
        json!({ "id": "a", "kind": "can_be_assembled", "min_mm": 1 }),
        json!({ "id": "a", "kind": "can_be_assembled", "part": "plate", "axis": "X" }),
        json!({ "id": "a", "kind": "size", "part": "plate", "axis": "X", "size": "1e308" }),
        json!({ "id": "a", "kind": "size", "part": "plate", "axis": "X", "size": -4 }),
        json!({ "id": "é", "kind": "size", "part": "plate", "axis": "X", "size": "60" }),
        json!([[[]]]),
    ];
    for line in wrong {
        let input = plan(json!([line]));
        let err = refused(planned(&input));
        assert!(
            err.field.as_deref().unwrap().starts_with("assertions[0]"),
            "{line}: {err:?}"
        );
        let right = mended(&input, 0, &err);
        let sent = &line["kind"];
        let shown = &right["assertions"][0]["kind"];
        assert!(
            sent == shown || *sent == json!(null) || *sent == "width",
            "{line}"
        );
        let answer = planned(&right);
        assert!(answer.ok, "{line} gave {right}: {answer:?}");
    }
}

/// ACW-186: a part may stand at zero or on the negative side of an axis, so
/// the number a refused position gives stays, whatever its sign.
#[test]
fn a_position_keeps_its_number_on_either_side_of_zero() {
    for (value, min, max) in [
        (json!(-80), -80.1, -79.9),
        (json!("0 mm"), -0.1, 0.1),
        (json!(150), 149.9, 150.1),
    ] {
        let input = plan(json!([
            { "id": "left", "kind": "position", "part": "wheel", "place": "wheel_fl",
              "axis": "Y", "value_mm": value }
        ]));
        let err = refused(planned(&input));
        assert_eq!(
            mended(&input, 0, &err)["assertions"][0],
            json!({ "id": "left", "kind": "position", "part": "wheel", "place": "wheel_fl",
                    "axis": "Y", "min_mm": min, "max_mm": max })
        );
    }
}

#[test]
fn a_tool_that_builds_waits_for_a_plan_and_says_so() {
    let (mut path, mut log) = turn();
    let plate = json!({ "part": "plate" });
    for (phase, name) in [
        (Phase::Clarify, "the clarify phase"),
        (Phase::Plan, "the plan phase"),
    ] {
        let ctx = Context::agent(phase);
        let err = refused(path.call(&ctx, request("create_part", &plate), &mut log));
        assert_eq!(err.code, ErrorCode::Denied);
        // The name as the plan's `tools` take it, without a version.
        assert_eq!(
            err.message,
            format!(
                "create_part changes the model, and that takes a plan the user approved (F-204). \
                 This is {name}: send submit_plan now, with create_part among its `tools`. Once \
                 the user approves it, create_part runs"
            )
        );
    }
}

/// A result names its tool as `add_extrude@1`, so a small model writes that
/// into its plan.
#[test]
fn a_tool_named_with_its_version_is_the_tool() {
    let mut input = plan(json!([
        { "id": "a", "kind": "checks_pass", "part": "plate" }
    ]));
    let answer = |tools: Value, input: &mut Value| {
        input["tools"] = tools;
        planned(input)
    };
    let versions = answer(json!(["add_sketch@1", "add_extrude@1"]), &mut input);
    let names = answer(json!(["add_sketch", "add_extrude"]), &mut input);
    assert!(versions.ok, "{versions:?}");
    assert_eq!(versions.measure, names.measure);
    let err = refused(answer(json!(["add_box@1"]), &mut input));
    assert_eq!(err.field.as_deref(), Some("tools[0]"));
    assert!(
        refused(answer(json!(["add_hole@latest"]), &mut input))
            .message
            .contains("add_hole@latest")
    );
}

/// A field that lacks anywhere else is shown as the tool's own example has
/// it, beside what the call gave.
#[test]
fn any_other_missing_field_shows_one() {
    let mut turn = with_a_part();
    let mut input = sketch(json!({ "plane": "XY" }), json!([rect()]));
    input.as_object_mut().unwrap().remove("intent");
    let err = refused(act(&mut turn, "add_sketch", &input));
    assert_eq!(err.field.as_deref(), Some("intent"));
    assert_eq!(
        err.message,
        "missing field `intent`; in `example`, put your own intent"
    );
    let example = err.example.clone().unwrap();
    assert!(example["intent"].is_string(), "{example}");
    assert_eq!(example.as_object().unwrap().len(), 1);

    let hole = json!({ "part": "plate", "id": "holes", "kind": "plain", "diameter_mm": 5,
                       "on": "base.end", "at": [{ "id": "a", "at_mm": [0, 0] }, { "at_mm": [9, 0] }],
                       "depth_mm": "through", "intent": "Two holes" });
    let err = refused(act(&mut turn, "add_hole", &hole));
    assert_eq!(
        err.message, "missing field `id` in at[1]; in `example`, put your own id",
        "{err:?}"
    );
    assert_eq!(err.example.as_ref().unwrap()["at_mm"], json!([9, 0]));
    // An id of a point, not the feature's, and none another point has.
    let id = err.example.as_ref().unwrap()["id"].as_str().unwrap();
    assert!(id != "a" && id != "servo_inserts", "{id}");
}

/// The user's own edit is refused in the words of its form, and a replay
/// does not compare the example, as it does not compare the fixes.
#[test]
fn advice_is_for_a_model_alone_and_no_part_of_the_outcome() {
    let mut turn = with_a_part();
    let wrong = sketch(json!({ "face": "bottom" }), json!([rect()]));
    let by_agent = refused(act(&mut turn, "add_sketch", &wrong));
    assert!(by_agent.example.is_some());
    let (mut path, mut log) = turn;
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    path.accept(&Context::user(), "A plate", AT, &mut sinks)
        .unwrap();

    let mut events = log.events.clone();
    let shown = events.iter_mut().find_map(|event| match event {
        Event::Call { result, .. } => result.get_mut("error")?.as_object_mut()?.remove("example"),
        _ => None,
    });
    assert!(shown.is_some());
    let mut again = empty();
    let mut kept = MemoryLog::default();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut kept,
    };
    again
        .replay(&events, ReplayPolicy::default(), &mut sinks)
        .unwrap();
    assert_eq!(again.transactions().state(), path.transactions().state());

    let revision = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut kept,
    };
    let by_hand = path.hand(
        request("add_sketch", &wrong),
        "A sketch",
        revision,
        &mut sinks,
    );
    let by_hand = refused(by_hand);
    assert_eq!(by_hand.example, None);
    assert!(by_hand.message.contains("neither an alias nor a face name"));
}
