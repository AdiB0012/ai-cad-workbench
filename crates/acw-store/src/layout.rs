//! The names of a project's files and folders (spec section 5).

pub const PROJECT: &str = "project.toml";
pub const PARAMS: &str = "params.toml";
pub const TARGETS: &str = "targets.lock";
pub const INTENT: &str = "intent.jsonl";
pub const PRINTS: &str = "prints.jsonl";
/// The shared planes, axes and points (F-117).
pub const SKELETON: &str = "skeleton.json";
/// Where each part stands (F-111).
pub const ASSEMBLY: &str = "assembly.json";
pub const GITIGNORE: &str = ".gitignore";

pub const PARTS: &str = "parts";
pub const CHECKS: &str = "checks";
pub const AGENT_LOGS: &str = "logs/agent";
/// Inside `logs/agent/`: the assistant's conversations, one file each.
pub const CHATS: &str = "logs/agent/chats";
pub const EXPORTS: &str = "exports";
/// Journal and project lock. Not versioned.
pub const ACW: &str = ".acw";
/// Meshes, solids and renders. Safe to delete. Not versioned.
pub const CACHE: &str = ".cache";
/// Inside `.cache/`: display meshes, each named after the SHA-256 of its
/// bytes (architecture, "Caches and meshes"; AD-05).
pub const MESH: &str = "mesh";
/// Inside `.cache/`: files the geometry worker exported, each named after
/// the SHA-256 of its bytes, before the core copies them to `exports/`
/// (F-702).
pub const EXPORT_CACHE: &str = "export";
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

/// The longest part id. It becomes a file name, and the whole path must stay
/// short enough for Windows.
pub const MAX_PART_ID_LEN: usize = 64;

/// Names Windows keeps for devices. A file named after one, with any
/// extension, cannot be written or checked out there.
const WINDOWS_RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// True for a part id: a lower-case letter, then lower-case letters, digits
/// and `_` (Appendix B, section 3). A part id is also a file name, so it is
/// at most [`MAX_PART_ID_LEN`] characters and not a name Windows reserves.
pub fn is_part_id(id: &str) -> bool {
    is_name(id) && id.len() <= MAX_PART_ID_LEN && !WINDOWS_RESERVED.contains(&id)
}

/// True for a name a file may hold as a key, such as a parameter name: a
/// lower-case letter, then lower-case letters, digits and `_`. The core
/// checks the rest of a parameter name's rules (F-102).
pub fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}
