//! The names of parts and features as people read them, beside their ids
//! (D-03; Appendix B, 4.1 and section 6, rule 16).
//!
//! An id is what references, files and the undo history use, and it never
//! changes. A name only says what the thing is called: no geometry comes
//! from it, so it is in no rebuild request and in no version (AD-14). A part
//! or feature without one is called after its id: `motor_mount` reads
//! "Motor mount".

use std::collections::BTreeMap;

use serde_json::Value;

use crate::names::is_device;
use crate::pieces::{PIECE, is_numbered, joint_of, whole_in};
use crate::state::ProjectState;

/// The most characters a name has.
pub const MAX_NAME_CHARS: usize = 60;

/// The most bytes of a name in the name of a file: what follows it, such as
/// the version, has to fit in the 255 bytes a file system takes.
const MAX_STEM_BYTES: usize = 160;

/// The name an id reads as: its words, the first with a capital.
pub fn from_id(id: &str) -> String {
    let words = id.split('_').filter(|word| !word.is_empty());
    let text = words.collect::<Vec<_>>().join(" ");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => id.to_string(),
    }
}

/// A name as it is kept: one line, with single spaces between its words. The
/// error says what is wrong with it.
pub fn tidy(text: &str) -> Result<String, String> {
    let name = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().all(joins) {
        return Err("a name needs at least one character".into());
    }
    if let Some(bad) = name.chars().find(|c| unseen(*c)) {
        return Err(format!(
            "a name is plain text, and U+{:04X} is a character nobody sees",
            u32::from(bad)
        ));
    }
    let chars = name.chars().count();
    if chars > MAX_NAME_CHARS {
        return Err(format!(
            "a name has at most {MAX_NAME_CHARS} characters, not {chars}"
        ));
    }
    Ok(name)
}

/// Joiners some scripts need inside a word. They show nothing themselves.
fn joins(c: char) -> bool {
    matches!(c, '\u{200C}' | '\u{200D}')
}

/// A control character, or one that shows nothing or turns the text around
/// it: two names could look the same with it, or one could read as another.
pub fn unseen(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}' | '\u{200E}' | '\u{200F}'
            | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}' | '\u{FFFE}' | '\u{FFFF}'
            | '\u{E0000}'..='\u{E0FFF}')
}

/// The name the file gives a part or a feature, when it is one the rules
/// allow. A hand-edited name that is not one stops nothing: the thing is
/// then called after its id.
pub fn given(node: &Value) -> Option<String> {
    tidy(node.get("name")?.as_str()?).ok()
}

/// What a feature of a graph is called.
pub fn of_feature(feature: &Value) -> String {
    let id = feature.get("id").and_then(Value::as_str);
    given(feature).unwrap_or_else(|| from_id(id.unwrap_or_default()))
}

/// What a part is called by itself. [`of_parts`] tells two parts with one
/// name apart.
fn own(model: &ProjectState, id: &str) -> Option<String> {
    let graph = model.part(id)?;
    let called = |id: &str| Some(given(model.part(id)?).unwrap_or_else(|| from_id(id)));
    // A piece of a split part without a name or an id of its own is called
    // after the part, with the number that is engraved on it (F-803).
    let piece = || {
        let whole = whole_in(graph).filter(|whole| is_numbered(whole, id))?;
        Some(format!("{} {}", called(whole)?, number(graph)?))
    };
    // So is a pin or key that joins two pieces, with both their numbers. Its
    // id says which of the two it is.
    let loose = || {
        let (_, kind) = id.rsplit_once('_')?;
        let (whole, joint) = joint_of(model, id)?;
        let [a, b] = joint.between.map(|id| number(model.part(&id)?));
        Some(format!("{} {kind} {}-{}", called(whole)?, a?, b?))
    };
    let name = given(graph).or_else(piece).or_else(loose);
    Some(name.unwrap_or_else(|| from_id(id)))
}

/// The number of the piece that `graph` is.
fn number(graph: &Value) -> Option<u64> {
    graph.get(PIECE)?.get("number")?.as_u64()
}

/// What each part of `model` is called, by its id. Two parts never share a
/// name: the tools refuse one that is taken, and where the files hold it
/// twice all the same, as two hand-edited parts may, each has its id behind
/// it.
pub fn of_parts(model: &ProjectState) -> BTreeMap<String, String> {
    let names: Vec<(&str, String)> = model
        .part_ids()
        .filter_map(|id| Some((id, own(model, id)?)))
        .collect();
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for (_, name) in &names {
        *count.entry(folded(name)).or_default() += 1;
    }
    names
        .into_iter()
        .map(|(id, name)| {
            let shared = count.get(&folded(&name)).is_some_and(|n| *n > 1);
            let name = if shared {
                format!("{name} ({id})")
            } else {
                name
            };
            (id.to_string(), name)
        })
        .collect()
}

/// What the part `id` of `model` is called.
pub fn of_part(model: &ProjectState, id: &str) -> String {
    of_parts(model).remove(id).unwrap_or_else(|| from_id(id))
}

/// The other part of `model` that is called `name` already, if there is one.
/// Capitals do not tell two names apart.
pub fn taken<'m>(model: &'m ProjectState, part: &str, name: &str) -> Option<&'m str> {
    let wanted = folded(name);
    model
        .part_ids()
        .filter(|id| *id != part)
        .find(|id| own(model, id).is_some_and(|name| folded(&name) == wanted))
}

/// A name as two of them are compared.
pub fn folded(name: &str) -> String {
    let seen: String = name.chars().filter(|c| !joins(*c)).collect();
    seen.to_lowercase()
}

/// `name` as the start of a file's name on Windows and Linux, or `id` when
/// nothing of it is left.
pub fn file_stem(name: &str, id: &str) -> String {
    let mut stem: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c => c,
        })
        .collect();
    let mut end = stem.len().min(MAX_STEM_BYTES);
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    stem.truncate(end);
    // Linux hides a file that starts with a dot, and Windows takes a dot or
    // a space off the end.
    let stem = stem.trim_matches([' ', '.']);
    match stem.split_once('.') {
        _ if stem.is_empty() => id.to_string(),
        // Windows takes "Aux. bracket" for the device before its first dot.
        Some((first, rest)) if is_device(first.trim_end()) => format!("{first}-{rest}"),
        _ => stem.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChangeSet;
    use serde_json::json;

    fn model(parts: &[(&str, Value)]) -> ProjectState {
        let mut change = ChangeSet::default();
        for (id, graph) in parts {
            change = change.set_part(id, graph.clone());
        }
        let mut model = ProjectState::default();
        model.apply(&change).unwrap();
        model
    }

    #[test]
    fn an_id_reads_as_words() {
        for (id, name) in [
            ("motor_mount", "Motor mount"),
            ("m3_holes", "M3 holes"),
            ("lid", "Lid"),
            ("a__b_", "A b"),
            ("e2", "E2"),
        ] {
            assert_eq!(from_id(id), name);
        }
    }

    #[test]
    fn a_name_is_one_line_of_plain_text() {
        assert_eq!(tidy("  Vorderer \t Träger\n").unwrap(), "Vorderer Träger");
        assert_eq!(tidy(&"ä".repeat(60)).unwrap().chars().count(), 60);
        for (text, says) in [
            ("", "at least one character"),
            (" \n ", "at least one character"),
            ("\u{200D}", "at least one character"),
            ("a\u{0}b", "U+0000"),
            ("lid\u{200B}", "U+200B"),
            ("\u{202E}dil", "U+202E"),
            ("tag\u{E0041}", "U+E0041"),
        ] {
            let err = tidy(text).unwrap_err();
            assert!(err.contains(says), "{text:?}: {err}");
        }
        assert!(tidy(&"x".repeat(61)).unwrap_err().contains("not 61"));
        // Emoji and the joiners of some scripts are text people see.
        assert!(tidy("Lid 👨\u{200D}🔧").is_ok());
    }

    #[test]
    fn a_part_is_called_by_its_name_or_after_its_id() {
        let model = model(&[
            ("lid", json!({ "name": "Deckel" })),
            ("motor_mount", json!({})),
            ("plate", json!({ "name": "x".repeat(61) })),
            ("wing", json!({ "name": 5 })),
        ]);
        let names = of_parts(&model);
        assert_eq!(names["lid"], "Deckel");
        assert_eq!(names["motor_mount"], "Motor mount");
        assert_eq!(names["plate"], "Plate");
        assert_eq!(names["wing"], "Wing");
        assert_eq!(of_part(&model, "lid"), "Deckel");
        // A part that is gone is still called something.
        assert_eq!(of_part(&model, "old_part"), "Old part");
        assert_eq!(
            of_feature(&json!({ "id": "holes", "name": "M3 holes" })),
            "M3 holes"
        );
        assert_eq!(of_feature(&json!({ "id": "bolt_holes" })), "Bolt holes");
    }

    #[test]
    fn a_name_belongs_to_one_part() {
        let model = model(&[
            ("lid", json!({ "name": "Deckel" })),
            ("motor_mount", json!({})),
        ]);
        assert_eq!(taken(&model, "plate", "DECKEL"), Some("lid"));
        assert_eq!(taken(&model, "plate", "motor mount"), Some("motor_mount"));
        assert_eq!(taken(&model, "lid", "Deckel"), None);
        // `lid` is called something else, so its id's name is free.
        assert_eq!(taken(&model, "plate", "Lid"), None);
    }

    #[test]
    fn two_parts_the_files_call_the_same_show_their_ids() {
        let model = model(&[
            ("lid", json!({})),
            ("lid_2", json!({ "name": "lid" })),
            ("plate", json!({})),
        ]);
        let names = of_parts(&model);
        assert_eq!(names["lid"], "Lid (lid)");
        assert_eq!(names["lid_2"], "lid (lid_2)");
        assert_eq!(names["plate"], "Plate");
    }

    #[test]
    fn a_name_starts_a_file_name() {
        for (name, stem) in [
            ("Vorderer Träger", "Vorderer Träger"),
            ("Lid 1/2: \"left\"", "Lid 1-2- -left-"),
            ("..hidden. ", "hidden"),
            ("a\\b|c?d*e<f>g", "a-b-c-d-e-f-g"),
            ("...", "lid"),
            // Windows keeps these for devices, up to the first dot.
            ("Aux. bracket", "Aux- bracket"),
            ("con .v2.1", "con -v2.1"),
            ("Auxiliary. bracket", "Auxiliary. bracket"),
            ("Aux", "Aux"),
        ] {
            assert_eq!(file_stem(name, "lid"), stem);
        }
        let long = file_stem(&"🔧".repeat(60), "lid");
        assert_eq!(long.len(), 160);
    }
}
