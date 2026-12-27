use std::time::Instant;

use acw_gateway::testing::{Script, Scripted};
use acw_rules::component::reading::Sheet;
use serde_json::json;
use tauri::App;
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};

use super::*;
use crate::models::CapabilityValue;
use crate::settings::{AppSettings, ModelSettings, PriceSettings, ProviderKind};
use crate::startup::StartClock;
use crate::workbench::Workbench;
use crate::{Options, Shell};

/// The app without a geometry worker, with `model` to read datasheets.
fn app(model: Option<&Arc<Scripted>>) -> (App<MockRuntime>, Bench) {
    let mut shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    shell.provider = model.map(|model| Arc::clone(model) as Arc<dyn Provider>);
    let app = crate::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let bench = app.state::<Bench>().inner().clone();
    (app, bench)
}

fn view(bench: &Bench) -> ComponentFilesView {
    bench.snapshot().slices.component_files
}

fn change<T>(app: &App<MockRuntime>, bench: &Bench, op: impl FnOnce(&mut Workbench) -> T) -> T {
    bench
        .change_with(app.handle(), |wb, _| Ok(op(wb)))
        .unwrap()
        .0
}

/// Waits until the datasheet is in `state`.
fn wait(bench: &Bench, state: &str) -> DatasheetView {
    let started = Instant::now();
    loop {
        let sheet = view(bench).datasheet.unwrap();
        if sheet.state == state {
            return sheet;
        }
        assert!(started.elapsed() < Duration::from_secs(5), "{sheet:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn brought(kind: Kind) -> Brought {
    Brought {
        kind,
        name: format!("motor.{}", kind.extension()),
        bytes: Vec::new(),
    }
}

fn measured() -> Measured {
    let side = |d: f64| json!({ "body": { "shape": "cylinder", "diameter_mm": d, "length_mm": 30.0 }, "holes": [] });
    serde_json::from_value(json!({ "solids": 1, "faces": 9, "sides": [side(28.0), side(8.0)] }))
        .unwrap()
}

/// The form is open and holds an opened datasheet.
fn with_datasheet(app: &App<MockRuntime>, bench: &Bench) -> u64 {
    change(app, bench, |wb| {
        let files = wb.component_files();
        files.open(true);
        let id = files.take(&[brought(Kind::Pdf)], None)[0];
        files.opened(
            id,
            Ok((vec!["Body Ø28 x 30 mm\nWeight 78 g".into()], Vec::new())),
        );
        id
    })
}

fn propose(values: serde_json::Value) -> Script {
    Script::reply(&[]).calling("propose_values", json!({ "values": values, "done": true }))
}

fn weight(value: &str) -> serde_json::Value {
    json!({ "fact": "weight", "value": value, "unit": "g", "page": 1, "quote": "Weight 78 g" })
}

fn read_now(app: &App<MockRuntime>, bench: &Bench) -> Result<u64, Failure> {
    tauri::async_runtime::block_on(read(app.handle(), bench))
}

/// `field state value` of each field that is filled in.
fn fields(bench: &Bench) -> Vec<String> {
    let fields = view(bench).fields.into_iter();
    fields
        .map(|f| {
            let state = serde_json::to_value(f.state).unwrap();
            let offers: Vec<_> = f
                .offers
                .iter()
                .map(|o| json!(o.value).to_string())
                .collect();
            format!(
                "{} {} {}",
                f.name,
                state.as_str().unwrap(),
                offers.join("/")
            )
        })
        .collect()
}

#[test]
fn a_file_is_what_it_holds_and_not_what_it_is_called() {
    let step = b"ISO-10303-21;\nHEADER;".as_slice();
    for (bytes, is) in [
        (step, Some(Kind::Step)),
        (b"%PDF-1.7\n", Some(Kind::Pdf)),
        // Some programs put a few bytes before it.
        (b"\xef\xbb\xbf\n%PDF-1.4", Some(Kind::Pdf)),
        (b"\x89PNG\r\n\x1a\n", None),
        (b"", None),
    ] {
        assert_eq!(Kind::of(bytes).ok(), is);
    }
    let dir = tempfile::tempdir().unwrap();
    let put = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let paths = [
        put("a.pdf", step),
        put("b.txt", b"hello"),
        put("c.step", b"%PDF-1.7"),
        put("d.step", step),
        dir.path().join("gone.pdf"),
    ];
    let (brought, refused) = from_disk(&paths);
    let names: Vec<&str> = brought.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["c.step", "a.pdf"], "the datasheet goes first");
    let refused = refused.unwrap();
    assert_eq!(
        (refused.name.as_str(), refused.error.code),
        ("b.txt", "component_file_kind")
    );
    let (_, refused) = from_disk(&[paths[0].clone(), paths[3].clone()]);
    assert_eq!(refused.unwrap().error.code, "component_file_second");
    let (brought, refused) = from_disk(&paths[4..]);
    assert!(brought.is_empty());
    assert_eq!(refused.unwrap().error.code, "import_unreadable");
}

#[test]
fn both_files_fill_in_the_form_and_the_user_picks_the_side() {
    let (app, bench) = app(None);
    let id = change(&app, &bench, |wb| {
        let files = wb.component_files();
        files.open(true);
        files.take(&[brought(Kind::Step)], None)[0]
    });
    assert_eq!(view(&bench).step_file.unwrap().state, "reading");
    assert!(view(&bench).fields.is_empty());
    change(&app, &bench, |wb| {
        wb.component_files().measured(id, Ok(measured()))
    });
    let shown = view(&bench).step_file.unwrap();
    assert_eq!((shown.state, shown.sides.len(), shown.side), ("read", 2, 0));
    assert!(fields(&bench).contains(&"envelope.diameter_mm ready 28.0".to_string()));
    change(&app, &bench, |wb| wb.component_files().choose_side(1));
    assert!(fields(&bench).contains(&"envelope.diameter_mm ready 8.0".to_string()));
    change(&app, &bench, |wb| wb.component_files().choose_side(2));
    assert_eq!(view(&bench).step_file.unwrap().side, 1, "there is no third");

    // A file that takes its place, and what still comes in for the first.
    let second = change(&app, &bench, |wb| {
        wb.component_files().take(&[brought(Kind::Step)], None)[0]
    });
    change(&app, &bench, |wb| {
        wb.component_files().measured(id, Ok(measured()))
    });
    assert_eq!(view(&bench).step_file.unwrap().state, "reading");
    let broken = Failure::new("import_broken", "no");
    change(&app, &bench, |wb| {
        wb.component_files().measured(second, Err(broken.clone()))
    });
    let shown = view(&bench).step_file.unwrap();
    assert_eq!((shown.state, shown.error), ("failed", Some(broken)));
    assert!(view(&bench).fields.is_empty());
    change(&app, &bench, |wb| {
        wb.component_files().remove(Which::StepFile)
    });
    assert!(view(&bench).step_file.is_none());
}

#[test]
fn the_assistant_reads_the_datasheet_once_the_user_says_so() {
    let model = Arc::new(Scripted::new(
        "a-model",
        [
            Script::reply(&["Let me look."]).calling("read_pages", json!({ "pages": [1] })),
            propose(json!([weight("78")])),
            propose(json!([weight("78")])),
        ],
    ));
    let (app, bench) = app(Some(&model));
    with_datasheet(&app, &bench);
    let waiting = view(&bench).datasheet.unwrap();
    assert_eq!(
        (waiting.state, waiting.pages, waiting.found),
        ("waiting", 1, 0)
    );
    assert_eq!(model.requests().len(), 0, "nothing is sent before");

    read_now(&app, &bench).unwrap();
    let done = wait(&bench, "read");
    assert_eq!((done.found, done.read_by.as_deref()), (1, Some("a-model")));
    assert_eq!(fields(&bench), ["mass.g ready 78.0"]);
    // What the model writes is nowhere to be seen.
    let shown = serde_json::to_string(&bench.snapshot().slices).unwrap();
    assert!(!shown.contains("Let me look"));

    // It can be read again, from nothing.
    read_now(&app, &bench).unwrap();
    assert_eq!(wait(&bench, "read").found, 1);
    assert_eq!(model.requests().len(), 3);
}

/// A second reading takes nothing away before it has something better.
#[test]
fn a_second_reading_that_fails_keeps_what_the_first_one_found() {
    let mut files = Files::default();
    files.open(true);
    let id = files.take(&[brought(Kind::Pdf)], None)[0];
    files.opened(id, Ok((vec!["Weight 78 g".into()], Vec::new())));
    let found = |values: &str| {
        let sheet = Sheet::new(&["Weight 78 g".into()]);
        values
            .split_whitespace()
            .map(|value| {
                sheet
                    .check(&serde_json::from_value(weight(value)).unwrap())
                    .unwrap()
            })
            .collect::<Vec<_>>()
    };
    let told = |files: &Files| {
        let view = files.view();
        (view.fields.len(), view.datasheet.unwrap().found)
    };
    files.start("a-model").unwrap();
    files.found(id, found("78"));
    files.ended(id, End::Read);
    assert_eq!(told(&files), (1, 1));

    for end in [
        End::Failed(GatewayError::Network("gone".into())),
        End::Limit(Reached {
            limit: Limit::Time,
            allowed: 1.0,
            used: 1.0,
        }),
    ] {
        files.start("a-model").unwrap();
        assert_eq!(told(&files), (1, 0), "none of the new reading yet");
        files.found(id, Vec::new());
        files.ended(id, end);
        assert_eq!(told(&files), (1, 1));
    }
    files.start("a-model").unwrap();
    files.stop();
    assert_eq!(told(&files), (1, 1));

    // New values take the place of the old ones, and so does finding none.
    files.start("a-model").unwrap();
    files.found(id, found("78 78"));
    assert_eq!(told(&files), (1, 2));
    files.found(id, Vec::new());
    assert_eq!(told(&files), (0, 0), "the model took them back");
    files.ended(id, End::Read);
    files.start("a-model").unwrap();
    files.found(id, found("78"));
    files.ended(id, End::Read);
    files.start("a-model").unwrap();
    files.ended(id, End::Read);
    assert_eq!(told(&files), (0, 0));
}

/// The same row of the form is other holes on another side or in another
/// file, so it has another name there.
#[test]
fn a_row_of_holes_is_named_by_where_it_is_from() {
    let rows = |files: &Files| {
        let mut rows: Vec<String> = files
            .view()
            .fields
            .iter()
            .filter_map(|f| Some(f.name.strip_prefix("mount.")?.split_once('.')?.0.into()))
            .collect();
        rows.dedup();
        rows.join(" ")
    };
    let mut files = Files::default();
    files.open(true);
    let sheet = files.take(&[brought(Kind::Pdf)], None)[0];
    let pages = vec![
        "4 x M3 on a circle of 16 mm".to_string(),
        "Rear: 2 x M4 on a circle of 40 mm".to_string(),
    ];
    let read = Sheet::new(&pages);
    files.opened(sheet, Ok((pages, Vec::new())));
    let circle = |holes: u32, value: &str, quote: &str| {
        let claim = json!({ "fact": "holes_circle", "holes": holes, "value": value, "unit": "mm",
                            "page": holes, "quote": quote });
        read.check(&serde_json::from_value(claim).unwrap()).unwrap()
    };
    files.start("a-model").unwrap();
    files.found(
        sheet,
        vec![
            circle(1, "16", "circle of 16 mm"),
            circle(2, "40", "circle of 40 mm"),
        ],
    );
    files.ended(sheet, End::Read);
    assert_eq!(rows(&files), "d0 d1");

    let first = files.take(&[brought(Kind::Step)], None)[0];
    files.measured(first, Ok(motor()));
    assert_eq!(rows(&files), format!("s{first}-0-0 d1"));
    files.choose_side(1);
    assert_eq!(rows(&files), format!("s{first}-1-0 d1"));
    let second = files.take(&[brought(Kind::Step)], None)[0];
    files.measured(second, Ok(motor()));
    assert_eq!(rows(&files), format!("s{second}-0-0 d1"));
    // The rules engine counts them itself, for the sources on Save.
    let filled = files.filled().unwrap();
    assert!(
        filled
            .fields
            .iter()
            .any(|f| f.name == "mount.1.pitch_circle_mm")
    );
}

#[test]
fn a_stop_ends_the_reading_and_keeps_what_was_found() {
    let more = json!({ "values": [weight("78")], "done": false });
    let model = Arc::new(Scripted::new(
        "a-model",
        [
            Script::reply(&[]).calling("propose_values", more),
            Script::hang(&["Hm"]),
        ],
    ));
    let (app, bench) = app(Some(&model));
    with_datasheet(&app, &bench);
    read_now(&app, &bench).unwrap();
    let again = read_now(&app, &bench).unwrap_err();
    assert_eq!(again.code, "component_no_datasheet", "it is read already");
    let started = Instant::now();
    while view(&bench).datasheet.unwrap().found == 0 {
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    change(&app, &bench, |wb| wb.component_files().stop());
    let stopped = view(&bench).datasheet.unwrap();
    assert_eq!((stopped.state, stopped.found), ("stopped", 1));
    assert_eq!(fields(&bench), ["mass.g ready 78.0"]);
}

/// A form that closes, or a file that is taken out, stops the assistant. What
/// comes in afterwards changes nothing.
#[test]
fn a_closed_form_forgets_its_files() {
    let model = Arc::new(Scripted::new(
        "a-model",
        [Script::hang(&[]), Script::hang(&[])],
    ));
    let (app, bench) = app(Some(&model));
    let id = with_datasheet(&app, &bench);
    read_now(&app, &bench).unwrap();
    change(&app, &bench, |wb| wb.component_files().open(false));
    assert_eq!(view(&bench), ComponentFilesView::default());
    change(&app, &bench, |wb| {
        wb.component_files().found(id, Vec::new());
        wb.component_files().ended(id, End::Read);
    });
    assert_eq!(view(&bench), ComponentFilesView::default());

    let next = with_datasheet(&app, &bench);
    assert_ne!(next, id);
    read_now(&app, &bench).unwrap();
    change(&app, &bench, |wb| {
        wb.component_files().remove(Which::Datasheet)
    });
    assert!(view(&bench).datasheet.is_none());

    // A closed form takes no file, whether picked before or dropped now.
    change(&app, &bench, |wb| wb.component_files().open(false));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("motor.pdf");
    std::fs::write(&path, b"%PDF-1.7").unwrap();
    let looker = Looker::default();
    tauri::async_runtime::block_on(take(app.handle(), &bench, &looker, vec![path])).unwrap();
    assert_eq!(view(&bench), ComponentFilesView::default());
}

#[test]
fn why_the_assistant_cannot_read_is_said() {
    // No model at all.
    let (none, bench) = app(None);
    with_datasheet(&none, &bench);
    assert_eq!(read_now(&none, &bench).unwrap_err().code, "no_model");
    assert_eq!(view(&bench).datasheet.unwrap().state, "waiting");

    // Its server refuses.
    let refused = GatewayError::Setup("no API key".into());
    let model = Arc::new(Scripted::new("a-model", [Script::fail(&[], refused)]));
    let (failing, bench) = app(Some(&model));
    assert_eq!(
        read_now(&failing, &bench).unwrap_err().code,
        "component_no_datasheet"
    );
    with_datasheet(&failing, &bench);
    read_now(&failing, &bench).unwrap();
    assert_eq!(wait(&bench, "failed").error.unwrap().code, "model_setup");
}

/// The files are read on this computer without a model, and a worker that is
/// not there says so at the file.
#[test]
fn a_file_without_a_worker_says_why() {
    let (app, bench) = app(None);
    change(&app, &bench, |wb| wb.component_files().open(true));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("motor.pdf");
    std::fs::write(&path, b"%PDF-1.7").unwrap();
    let looker = Looker::default();
    looker.set_folder(dir.path().join("cache"));
    tauri::async_runtime::block_on(take(app.handle(), &bench, &looker, vec![path])).unwrap();
    let sheet = view(&bench).datasheet.unwrap();
    assert_eq!((sheet.name.as_str(), sheet.state), ("motor.pdf", "closed"));
    assert_eq!(sheet.error.unwrap().code, "no_geometry");
    // Nothing of it stays behind.
    let left = std::fs::read_dir(dir.path().join("cache/.cache/import")).unwrap();
    assert_eq!(left.count(), 0);
}

#[test]
fn files_held_over_the_window_show_only_in_the_form() {
    let mut files = Files::default();
    files.over(true);
    assert!(!files.view().over);
    files.open(true);
    files.over(true);
    assert!(files.view().over);
    files.take(&[], None);
    assert!(!files.view().over);
}

/// The reading goes by the rules of an AI turn: the model has to call tools,
/// the month's budget has to have room, and each reply's tokens go into the
/// ledger, also after a stop (F-209, F-302, F-305).
#[test]
fn the_reading_is_held_to_what_the_user_set() {
    const AT: &str = "2026-12-27T12:00:00Z";
    let dir = tempfile::tempdir().unwrap();
    let mut models = ModelSettings {
        provider: Some(ProviderKind::Anthropic),
        ..ModelSettings::default()
    };
    models.anthropic.model = "claude-sonnet-5-5".into();
    let settings = AppSettings {
        models,
        ..AppSettings::default()
    };
    let mut wb = Workbench::new();
    wb.set_net(None, Some(dir.path().join("config")), settings, None);
    wb.set_library(Ok(acw_store::Library::in_memory().unwrap()));
    wb.set_provider(Some(Arc::new(Scripted::new("claude-sonnet-5-5", []))));
    let price = PriceSettings {
        input_usd_per_mtok: 2.0,
        output_usd_per_mtok: 10.0,
    };
    wb.set_model_price("anthropic", "claude-sonnet-5-5", Some(price))
        .unwrap();
    wb.set_budget("anthropic", Some(1.0)).unwrap();
    wb.component_files().open(true);
    let id = wb.component_files().take(&[brought(Kind::Pdf)], None)[0];
    let opened = Ok((vec!["Weight 78 g".to_string()], Vec::new()));
    wb.component_files().opened(id, opened);

    wb.set_capability("anthropic", "tools", Some(CapabilityValue::Flag(false)))
        .unwrap();
    // Setting it connects the settings' model, which this test has none of.
    wb.set_provider(Some(Arc::new(Scripted::new("claude-sonnet-5-5", []))));
    assert_eq!(
        wb.datasheet_start(AT).err().unwrap().code,
        "component_no_tools"
    );
    wb.set_capability("anthropic", "tools", None).unwrap();
    wb.set_provider(Some(Arc::new(Scripted::new("claude-sonnet-5-5", []))));
    wb.set_model_price("anthropic", "claude-sonnet-5-5", Some(price))
        .unwrap();

    let start = wb.datasheet_start(AT).unwrap();
    assert_eq!(start.id, id);
    let budget = start.terms.budget.unwrap();
    assert_eq!((budget.allowed_usd, budget.used_usd), (1.0, 0.0));
    wb.component_files().stop();
    // A reply that ended as the stop came: it costs, and fills in nothing.
    let usage = acw_gateway::Usage {
        output_tokens: 100_000,
        ..Default::default()
    };
    let found = Sheet::new(&["Weight 78 g".into()])
        .check(&serde_json::from_value(weight("78")).unwrap())
        .unwrap();
    wb.datasheet_replied(id, &start.bill, usage, vec![found], AT);
    wb.publish();
    let slices = wb.snapshot().slices;
    assert_eq!(slices.component_files.datasheet.unwrap().found, 0);
    let costs = &slices.costs.providers[1];
    assert_eq!((costs.month.tokens, costs.month.cost_usd), (100_000, 1.0));
    assert_eq!(wb.datasheet_start(AT).err().unwrap().code, "budget_reached");
}

/// A motor measured from both of its sides, as the geometry worker does it for
/// `golden/datasheets/motor.step`.
fn motor() -> Measured {
    let body = json!({ "shape": "cylinder", "diameter_mm": 28.0, "length_mm": 30.0 });
    let shaft = |side: &str| {
        json!({ "diameter_mm": 4.0, "length_mm": 14.0, "side": side, "flat_mm": 3.5,
                "flat_length_mm": 10.0 })
    };
    let holes = |d: f64, circle: f64, count: u32| {
        json!({ "d_mm": d, "depth_mm": 5.0, "through": false, "pitch_circle_mm": circle,
                "count": count, "first_deg": 45.0 })
    };
    let front = json!({
        "body": body, "boss": { "diameter_mm": 8.0, "height_mm": 2.0 }, "shaft": shaft("mount"),
        "holes": [holes(2.5, 16.0, 4)],
    });
    let back = json!({
        "body": body, "shaft": shaft("away"), "holes": [holes(3.9, 19.0, 2)], "odd_holes": 1,
    });
    serde_json::from_value(json!({ "solids": 1, "faces": 24, "sides": [front, back] })).unwrap()
}

/// What an attentive model finds in the motor's datasheet, whose third page
/// is a picture.
fn motor_values() -> Vec<Found> {
    let pages = [
        "Musterwerk Datasheet, rev. B\nMW-2830 brushless motor\n3200 rpm/V\n2-3S LiPo\n78 g",
        "Body Ø28 x 30 mm\nWith cables 41 mm wide\nMounting holes 4 x M3, depth 5 mm\n\
         Pitch circle Ø16 mm\nShaft Ø4 x 12.5 mm",
        "",
    ];
    let mut sheet = Sheet::new(&pages.map(String::from));
    sheet.shown(3);
    let holes = "Mounting holes 4 x M3, depth 5 mm";
    [
        ("maker", "Musterwerk", "none", 1, "Musterwerk Datasheet"),
        ("model", "MW-2830", "none", 1, "MW-2830 brushless motor"),
        (
            "category",
            "motor_brushless",
            "none",
            1,
            "MW-2830 brushless motor",
        ),
        ("kv", "3200", "rpm/V", 1, "3200 rpm/V"),
        ("voltage_min", "2", "cells", 1, "2-3S LiPo"),
        ("voltage_max", "3", "cells", 1, "2-3S LiPo"),
        ("weight", "78", "g", 1, "78 g"),
        ("current", "32", "A", 3, "Continuous current 32 A"),
        ("body_diameter", "28", "mm", 2, "Body Ø28 x 30 mm"),
        ("body_length", "30", "mm", 2, "Body Ø28 x 30 mm"),
        ("body_width", "41", "mm", 2, "With cables 41 mm wide"),
        ("holes_thread", "M3", "none", 2, holes),
        ("holes_count", "4", "none", 2, holes),
        ("holes_depth", "5", "mm", 2, holes),
        ("holes_circle", "16", "mm", 2, "Pitch circle Ø16 mm"),
        ("shaft_diameter", "4", "mm", 2, "Shaft Ø4 x 12.5 mm"),
        ("shaft_length", "12.5", "mm", 2, "Shaft Ø4 x 12.5 mm"),
    ]
    .into_iter()
    .map(|(fact, value, unit, page, quote)| {
        let claim =
            json!({ "fact": fact, "value": value, "unit": unit, "page": page, "quote": quote });
        sheet
            .check(&serde_json::from_value(claim).unwrap())
            .unwrap_or_else(|why| panic!("{fact}: {why}"))
    })
    .collect()
}

/// The UI's mocked core fills in the form from a checked-in file with this
/// slice; run with `ACW_UPDATE_GOLDEN=1` to write it, then check the diff.
#[test]
fn the_ui_mock_shows_the_core_s_files() {
    let mut files = Files::default();
    files.open(true);
    let step = files.take(&[brought(Kind::Step)], None)[0];
    files.measured(step, Ok(motor()));
    let measured = files.view();
    files.choose_side(1);
    let back = files.view();
    files.choose_side(0);
    let sheet = files.take(&[brought(Kind::Pdf)], None)[0];
    let pages = vec!["Musterwerk Datasheet".to_string(); 3];
    files.opened(sheet, Ok((pages, Vec::new())));
    files.start("Claude Sonnet 5.5").unwrap();
    files.found(sheet, motor_values());
    files.ended(sheet, End::Read);
    let read = files.view();
    files.choose_side(1);
    let back_read = files.view();
    files.remove(Which::StepFile);
    let read_alone = files.view();
    let views = json!({
        "measured": measured, "back": back, "read": read, "back_read": back_read,
        "read_alone": read_alone,
    });
    let mut text = serde_json::to_string_pretty(&views).unwrap();
    text.push('\n');
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../ui/src/lib/core/mock-component-files.json");
    if std::env::var("ACW_UPDATE_GOLDEN").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let stored = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        stored == text,
        "{} is out of date: run with ACW_UPDATE_GOLDEN=1 and check the diff",
        path.display()
    );
}
