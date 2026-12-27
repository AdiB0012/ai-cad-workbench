//! The golden projects with the real geometry worker behind them, for the
//! tests that need its Python in `ACW_PYTHON`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use acw_app::geometry::{WorkerGeometry, worker_spec};
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_store::session::load_state;
use acw_store::{Project, layout};
use acw_tools::{CommandPath, CoreExecutor, Executor, Registry};
use acw_workers::Supervisor;

pub fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../golden")
        .join(name)
        .join("project")
}

/// Opening a project writes its folders, so the test opens a copy.
pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The golden project `name` with the real worker behind its gate, which
/// writes meshes to the project's cache as the app's does.
pub fn open(name: &str, scratch: &Path) -> CommandPath {
    open_with(name, scratch, &ChangeSet::default())
}

/// [`open`], with `change` applied to the project first, such as a target
/// the golden project lacks (F-800).
pub fn open_with(name: &str, scratch: &Path, change: &ChangeSet) -> CommandPath {
    let root = scratch.join(name);
    copy_dir(&golden(name), &root);
    let mut state = load_state(&Project::open(&root).unwrap()).unwrap();
    state.apply(change).unwrap();
    worked_on(&root, state, Box::new(CoreExecutor))
}

/// `state`, the project in `root`, with the real worker behind its gate and
/// its tools run by `executor`.
pub fn worked_on(
    root: &Path,
    state: ProjectState,
    executor: Box<dyn Executor + Send>,
) -> CommandPath {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let runtime = tauri::async_runtime::handle().inner().clone();
    let supervisor = {
        let _entered = runtime.enter();
        let mut spec = worker_spec(PathBuf::from(python), None);
        // The first rebuild waits for the kernel to load.
        spec.call_limit = Duration::from_secs(180);
        Supervisor::new([spec])
    };
    CommandPath::new(
        Registry::new(),
        executor,
        Box::new(
            WorkerGeometry::new(Arc::new(supervisor), runtime)
                .with_meshes(&layout::mesh_dir(root))
                .with_exports(root),
        ),
        Transactions::new(state, 1),
    )
}
