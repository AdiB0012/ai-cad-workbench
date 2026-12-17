//! The names of a project's files and folders (spec section 5).

pub const PROJECT: &str = "project.toml";
pub const PARAMS: &str = "params.toml";
pub const TARGETS: &str = "targets.lock";
pub const INTENT: &str = "intent.jsonl";
pub const PRINTS: &str = "prints.jsonl";
pub const GITIGNORE: &str = ".gitignore";

pub const PARTS: &str = "parts";
pub const CHECKS: &str = "checks";
pub const AGENT_LOGS: &str = "logs/agent";
pub const EXPORTS: &str = "exports";
/// Journal and project lock. Not versioned.
pub const ACW: &str = ".acw";
/// Meshes, solids and renders. Safe to delete. Not versioned.
pub const CACHE: &str = ".cache";
/// Inside `.acw/`: copies of files taken before a migration rewrote them.
pub const BACKUP: &str = "backup";

/// The folders a new project gets, in the order they are made.
pub const FOLDERS: [&str; 6] = [PARTS, CHECKS, AGENT_LOGS, EXPORTS, ACW, CACHE];

/// What git must leave out: the caches and the journal (F-100).
pub const GITIGNORE_TEXT: &str = "\
# Written by AI CAD Workbench. Caches and the journal stay out of git.
/.cache/
/.acw/
";

/// The file that holds a part's feature graph: `parts/<part>.feat.json`.
pub fn part_file(part: &str) -> String {
    format!("{PARTS}/{part}.feat.json")
}

/// True for a part id: a lower-case letter, then lower-case letters, digits
/// and `_` (Appendix B, section 3).
pub fn is_part_id(id: &str) -> bool {
    is_name(id)
}

/// True for a name a file may hold as a key, such as a parameter name: a
/// lower-case letter, then lower-case letters, digits and `_`. The core
/// checks the rest of a parameter name's rules (F-102).
pub fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}
