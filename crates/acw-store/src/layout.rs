//! The names of a project's files and folders (spec section 5).

pub const PROJECT: &str = "project.toml";
pub const PARAMS: &str = "params.toml";
pub const TARGETS: &str = "targets.lock";
/// The bought components the project uses, each with its whole spec (F-402).
pub const COMPONENTS: &str = "components.lock";
/// The files the project brought in: what each is, where it came from and
/// whether it may be passed on (F-700, F-709).
pub const REFERENCES_LOCK: &str = "references.lock";
pub const INTENT: &str = "intent.jsonl";
pub const PRINTS: &str = "prints.jsonl";
/// The shared planes, axes and points (F-117).
pub const SKELETON: &str = "skeleton.json";
/// What two parts share where they meet (F-118).
pub const INTERFACES: &str = "interfaces.json";
/// Where each part stands (F-111).
pub const ASSEMBLY: &str = "assembly.json";
/// The project plan: parts, tasks, their order and open questions (F-901).
pub const PLAN: &str = "plan.json";
pub const LAYOUT: &str = "layout.json";
/// The images laid on a plane at true scale (F-704).
pub const BLUEPRINTS: &str = "blueprints.json";
/// What the user decided for the whole project (F-212).
pub const DECISIONS: &str = "decisions.json";
/// What the things on the shopping list cost, typed in by hand (F-409).
pub const PRICES: &str = "prices.json";
/// Which part lies where on which build plate (F-511).
pub const PLATES: &str = "plates.json";
/// The project's variants, and which one is open (F-114).
pub const VARIANTS: &str = "variants.json";
/// The kept versions, one file each (F-114). A project gets the folder with
/// its first one.
pub const VERSIONS: &str = "versions";
/// Inside `versions/`: the feature graphs of the kept versions, each once,
/// named by the SHA-256 of its text.
pub const VERSION_PARTS: &str = "parts";
pub const GITIGNORE: &str = ".gitignore";
pub const GITATTRIBUTES: &str = ".gitattributes";

pub const PARTS: &str = "parts";
pub const CHECKS: &str = "checks";
pub const AGENT_LOGS: &str = "logs/agent";
/// Inside `logs/agent/`: the assistant's conversations, one file each.
pub const CHATS: &str = "logs/agent/chats";
pub const EXPORTS: &str = "exports";
/// The files the project brought in, each named by the SHA-256 of its bytes
/// (F-700). A project gets the folder with its first one.
pub const REFERENCES: &str = "references";
/// The journal, the project lock and the runs that wait for the user. Not
/// versioned.
pub const ACW: &str = ".acw";
/// Inside `.acw/`: what a run of the assistant has built and the user has not
/// decided on, one file for each conversation (F-215).
pub const RUNS: &str = "runs";
/// Meshes, solids and renders. Safe to delete. Not versioned.
pub const CACHE: &str = ".cache";
/// Inside `.cache/`: display meshes, each named after the SHA-256 of its
/// bytes (architecture, "Caches and meshes"; AD-05).
pub const MESH: &str = "mesh";
/// Inside `.cache/`: files the geometry worker exported, each named after
/// the SHA-256 of its bytes, before the core copies them to `exports/`
/// (F-702).
pub const EXPORT_CACHE: &str = "export";
/// Inside `.cache/`: files the user picked and has not brought in yet, named
/// as in `references/` (F-700).
pub const IMPORT_CACHE: &str = "import";
/// Inside the `.cache/` of the app's own cache folder: the pages of a
/// datasheet as pictures, until the core has read them (F-403).
pub const PAGE_CACHE: &str = "page";
/// Inside `.acw/`: copies of files taken before a migration rewrote them.
pub const BACKUP: &str = "backup";

/// The folders a new project gets, in the order they are made.
pub const FOLDERS: [&str; 6] = [PARTS, CHECKS, AGENT_LOGS, EXPORTS, ACW, CACHE];

/// What git must leave out: the caches, the journal, and a temporary file
/// a crash left in the middle of a save (F-100).
pub const GITIGNORE_TEXT: &str = "\
# Written by AI CAD Workbench. Caches, the journal and unfinished saves stay out of git.
/.cache/
/.acw/
*.acw-tmp
";

/// The file that holds a part's feature graph: `parts/<part>.feat.json`.
pub fn part_file(part: &str) -> String {
    format!("{PARTS}/{part}.feat.json")
}

/// The folder the geometry worker writes a project's meshes to.
pub fn mesh_dir(root: &std::path::Path) -> std::path::PathBuf {
    root.join(CACHE).join(MESH)
}

/// The folder the geometry worker writes a project's exported files to.
pub fn export_cache_dir(root: &std::path::Path) -> std::path::PathBuf {
    root.join(CACHE).join(EXPORT_CACHE)
}

/// The longest part id.
pub use acw_core::names::MAX_PART_ID_LEN;

/// True for a part id, which is also a file name
/// ([`acw_core::names::part_id_problem`]).
pub fn is_part_id(id: &str) -> bool {
    acw_core::names::part_id_problem(id).is_none()
}

/// True for a name a file may hold as a key, such as a parameter name: a
/// lower-case letter, then lower-case letters, digits and `_`. The core
/// checks the rest of a parameter name's rules (F-102).
pub fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}
