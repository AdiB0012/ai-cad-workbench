//! The projects opened last through Tauri IPC, on Tauri's mock runtime
//! (ACW-96): the library in the app-data folder keeps them from one start
//! to the next, and a folder that does not answer holds up nothing.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use acw_app::commands::{Bench, FOLDER_WAIT};
use acw_app::recent::HasProject;
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_store::Project;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};
use tempfile::TempDir;

/// How long a change that comes from another thread may take to show.
const SOON: Duration = Duration::from_secs(5);

/// A PNG of one pixel, in base64.
const PIXEL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

struct Run {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
}

/// The app with its library in `data`. The mock runtime runs no setup, so
/// the test opens the library as the app's setup does.
fn start(data: &Path, has_project: Option<HasProject>) -> Run {
    let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let bench = app.state::<Bench>();
    if let Some(has_project) = has_project {
        bench.set_has_project(has_project);
    }
    bench.start_library(app.handle(), Some(data.to_path_buf()));
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let run = Run { app, window };
    run.until("the library is open", |s| {
        s["materials"]["editable"] == true
    });
    run
}

fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: cmd.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        }
        .parse()
        .unwrap(),
        body: InvokeBody::Json(args),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    get_ipc_response(window, request).map(|body| body.deserialize().unwrap())
}

impl Run {
    fn invoke(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        invoke(&self.window, cmd, args)
    }

    fn slices(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"].take()
    }

    fn items(&self) -> Vec<Value> {
        self.slices()["recent"]["items"].as_array().unwrap().clone()
    }

    fn names(&self) -> Vec<String> {
        let items = self.items();
        let name = |i: &Value| i["name"].as_str().unwrap().to_string();
        items.iter().map(name).collect()
    }

    fn until(&self, what: &str, holds: impl Fn(&Value) -> bool) {
        let asked = Instant::now();
        loop {
            let slices = self.slices();
            if holds(&slices) {
                return;
            }
            assert!(asked.elapsed() < SOON, "{what}: {}", slices["recent"]);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The app ends as when the user closes its window.
    fn end(self) {
        let bench = self.app.state::<Bench>();
        bench.close_for_good(self.app.handle()).unwrap();
    }
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Projects of these names, each in a folder of its name.
fn projects<const N: usize>(dir: &TempDir, names: [&str; N]) -> [PathBuf; N] {
    names.map(|name| {
        let folder = dir.path().join(name);
        Project::create(&folder, name).unwrap();
        folder
    })
}

/// ACW-96, "Done when": close the app with a project open, start it, click
/// the first entry, and the project is open.
#[test]
fn the_first_entry_opens_the_project_that_was_open_at_the_end() {
    let dir = TempDir::new().unwrap();
    let data = dir.path().join("data");
    let [wheel, wing] = projects(&dir, ["wheel", "wing"]);
    let run = start(&data, None);
    assert!(run.items().is_empty());
    for folder in [&wheel, &wing] {
        run.invoke("project_open", json!({ "folder": folder }))
            .unwrap();
    }
    run.invoke(
        "project_picture",
        json!({ "folder": wing, "picture": PIXEL }),
    )
    .unwrap();
    run.end();

    let run = start(&data, None);
    let first = run.items().remove(0);
    assert_eq!(first["folder"], text(&wing));
    assert_eq!(first["missing"], false);
    assert_eq!(first["picture"].as_str().unwrap().len(), 64);
    let picture = |folder: &Path| run.invoke("recent_picture", json!({ "folder": folder }));
    assert_eq!(picture(&wing).unwrap(), PIXEL);
    assert_eq!(picture(&wheel).unwrap(), Value::Null);
    run.invoke("recent_open", json!({ "folder": wing }))
        .unwrap();
    assert_eq!(run.slices()["project"]["folder"], text(&wing));
    assert_eq!(run.names(), ["wing", "wheel"]);

    // What is no small PNG is refused, and so is a project that is not
    // open: its model may be another by now.
    let svg = json!({ "folder": wing, "picture": "PHN2Zz4=" });
    for refused in [svg, json!({ "folder": wing, "picture": "no base64" })] {
        let err = run.invoke("project_picture", refused).unwrap_err();
        assert_eq!(err["code"], "bad_picture");
    }
    let closed = json!({ "folder": wheel, "picture": PIXEL });
    run.invoke("project_picture", closed).unwrap();
    assert_eq!(picture(&wheel).unwrap(), Value::Null);
    run.end();
}

#[test]
fn a_removed_entry_is_gone_for_good_and_its_folder_stays() {
    let dir = TempDir::new().unwrap();
    let data = dir.path().join("data");
    let [wheel, wing] = projects(&dir, ["wheel", "wing"]);
    let run = start(&data, None);
    for folder in [&wheel, &wing] {
        run.invoke("project_open", json!({ "folder": folder }))
            .unwrap();
    }
    run.invoke("recent_remove", json!({ "folder": wheel }))
        .unwrap();
    assert_eq!(run.names(), ["wing"]);
    for command in ["recent_remove", "recent_open", "recent_picture"] {
        let err = run.invoke(command, json!({ "folder": wheel })).unwrap_err();
        assert_eq!(err["code"], "no_recent", "{command}");
    }
    run.end();
    assert_eq!(start(&data, None).names(), ["wing"]);
    assert!(Project::is_in(&wheel));
}

#[test]
fn a_folder_that_is_gone_shows_as_missing_until_the_user_finds_it() {
    let dir = TempDir::new().unwrap();
    let data = dir.path().join("data");
    let [wing] = projects(&dir, ["wing"]);
    let run = start(&data, None);
    run.invoke("project_open", json!({ "folder": wing }))
        .unwrap();
    run.invoke(
        "project_picture",
        json!({ "folder": wing, "picture": PIXEL }),
    )
    .unwrap();
    run.invoke("project_close", json!({})).unwrap();

    let moved = dir.path().join("cars");
    std::fs::rename(&wing, &moved).unwrap();
    run.invoke("recent_look", json!({})).unwrap();
    run.until("the folder is missing", |s| {
        s["recent"]["items"][0]["missing"] == true
    });
    let err = run
        .invoke("recent_open", json!({ "folder": wing }))
        .unwrap_err();
    assert_eq!(err["code"], "recent_missing");

    // A folder that holds no project leaves the entry as it is.
    let err = run
        .invoke("recent_moved", json!({ "folder": wing, "to": dir.path() }))
        .unwrap_err();
    assert_eq!(err["code"], "not_a_project");
    assert_eq!(run.items()[0]["missing"], true);

    run.invoke("recent_moved", json!({ "folder": wing, "to": moved }))
        .unwrap();
    let items = run.items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["folder"], text(&moved));
    assert_eq!(items[0]["missing"], false);
    let picture = run.invoke("recent_picture", json!({ "folder": moved }));
    assert_eq!(picture.unwrap(), PIXEL);
    assert_eq!(run.slices()["project"]["folder"], text(&moved));
    run.end();

    // The start finds out by itself.
    std::fs::rename(&moved, &wing).unwrap();
    let run = start(&data, None);
    run.until("the folder is missing", |s| {
        s["recent"]["items"][0]["missing"] == true
    });
}

/// NF-05, NF-06: a drive that is not there may take long to say so. The
/// app starts and works meanwhile, and a click on its project ends.
#[test]
fn a_drive_that_does_not_answer_holds_up_nothing() {
    let dir = TempDir::new().unwrap();
    let data = dir.path().join("data");
    let [away, gone, wing] = projects(&dir, ["away", "gone", "wing"]);
    let run = start(&data, None);
    for folder in [&away, &gone, &wing] {
        run.invoke("project_open", json!({ "folder": folder }))
            .unwrap();
    }
    run.end();
    std::fs::remove_dir_all(&gone).unwrap();

    // The drive of `away` answers when the test lets it.
    let (answer, answers) = mpsc::channel::<()>();
    let (answers, asked) = (Mutex::new(answers), Arc::new(Mutex::new(0)));
    let (drive, count) = (away.clone(), Arc::clone(&asked));
    let run = start(
        &data,
        Some(Arc::new(move |folder: &Path| {
            if folder == drive {
                *count.lock().unwrap() += 1;
                let _ = answers.lock().unwrap().recv();
            }
            Project::is_in(folder)
        })),
    );
    // The others are looked at all the same.
    run.until("the other folder is missing", |s| {
        s["recent"]["items"][1]["missing"] == true
    });
    // Looking again waits for nothing, and keeps one thread at the drive.
    let began = Instant::now();
    for _ in 0..3 {
        run.invoke("recent_look", json!({})).unwrap();
    }
    run.invoke("recent_open", json!({ "folder": wing }))
        .unwrap();
    assert!(began.elapsed() < FOLDER_WAIT, "{:?}", began.elapsed());
    assert_eq!(*asked.lock().unwrap(), 1);
    assert_eq!(run.items()[2]["missing"], false);

    // A click on its project gives up after a while.
    let began = Instant::now();
    let err = run
        .invoke("recent_open", json!({ "folder": away }))
        .unwrap_err();
    assert_eq!(err["code"], "recent_missing");
    assert!(began.elapsed() < FOLDER_WAIT * 2, "{:?}", began.elapsed());
    assert_eq!(run.items()[2]["missing"], true);
    assert_eq!(run.slices()["project"]["folder"], text(&wing));
    // The drive wakes up: the project is there again.
    drop(answer);
    run.until("the drive answered", |s| {
        s["recent"]["items"][2]["missing"] == false
    });
    run.invoke("recent_open", json!({ "folder": away }))
        .unwrap();
    assert_eq!(run.slices()["project"]["folder"], text(&away));
    run.end();
}

/// A click on a project whose drive takes its time does not take the window
/// from the one the user opened, or closed, meanwhile.
#[test]
fn a_late_drive_does_not_replace_what_the_user_opened_meanwhile() {
    let dir = TempDir::new().unwrap();
    let data = dir.path().join("data");
    let [away, wing] = projects(&dir, ["away", "wing"]);
    let run = start(&data, None);
    run.invoke("project_open", json!({ "folder": away }))
        .unwrap();
    run.end();

    // The drive of `away` says when it is asked, and answers what the test
    // tells it to.
    let (answer, answers) = mpsc::channel::<bool>();
    let (ask, asked) = mpsc::channel::<()>();
    let (drive, answers) = (away.clone(), Mutex::new(answers));
    let run = start(
        &data,
        Some(Arc::new(move |folder: &Path| {
            if folder != drive {
                return Project::is_in(folder);
            }
            ask.send(()).unwrap();
            answers.lock().unwrap().recv().unwrap_or(false)
        })),
    );
    // The look at the start.
    asked.recv_timeout(SOON).unwrap();
    answer.send(true).unwrap();

    for (there, close) in [(true, false), (false, false), (true, true)] {
        let (window, args) = (run.window.clone(), json!({ "folder": away }));
        let click = std::thread::spawn(move || invoke(&window, "recent_open", args));
        asked.recv_timeout(SOON).unwrap();
        run.invoke("project_open", json!({ "folder": wing }))
            .unwrap();
        if close {
            run.invoke("project_close", json!({})).unwrap();
        }
        answer.send(there).unwrap();
        let late = click.join().unwrap();
        assert!(late.is_ok(), "{late:?}");
        let project = run.slices()["project"].take();
        if close {
            assert_eq!(project, Value::Null);
        } else {
            assert_eq!(project["folder"], text(&wing));
            run.invoke("project_close", json!({})).unwrap();
        }
    }
}
