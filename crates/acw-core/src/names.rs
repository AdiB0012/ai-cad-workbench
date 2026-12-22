//! Face names as Appendix B, section 5.1 writes them, such as `floor.end`,
//! `servo_inserts[front].wall` or `vents[2]/vent[a].wall`.
//!
//! The core parses a name to check what it points at before a rebuild
//! (Appendix B, section 6, rules 2 and 5). The worker gets the name as text.

use std::fmt;

/// A parsed face name: `feature [ "[" key "]" ] ( "." role | "/" name )`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceName {
    /// The feature that made the face.
    pub feature: String,
    /// A pattern copy's index, or a hole point's id.
    pub key: Option<Key>,
    pub tail: Tail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Index(u32),
    Id(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tail {
    /// `.role`: a face the feature made itself.
    Role(Role),
    /// `/name`: a pattern's or mirror's copy of another feature's face.
    Copy(Box<FaceName>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    Start,
    End,
    Side(String),
    Face,
    FaceOf(String),
    Inner(Box<FaceName>),
    Wall,
    Floor,
    Nut,
    Seat,
    /// A bearing seat's opening through its shoulder (F-503).
    Opening,
}

/// Whether `text` matches `[a-z][a-z0-9_]*` (Appendix B, section 3).
pub fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

impl FaceName {
    /// Parses a whole face name. The message says what is wrong.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut p = Parser { text, at: 0 };
        let name = p.name()?;
        if p.at < text.len() {
            return Err(p.fail("the name goes on after its end"));
        }
        Ok(name)
    }
}

struct Parser<'t> {
    text: &'t str,
    at: usize,
}

impl<'t> Parser<'t> {
    fn fail(&self, what: &str) -> String {
        format!(
            "{:?} is not a face name: {what} at character {}",
            self.text,
            self.at + 1
        )
    }

    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn eat(&mut self, token: &str) -> bool {
        if self.rest().starts_with(token) {
            self.at += token.len();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, token: &str) -> Result<(), String> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(self.fail(&format!("expected {token:?}")))
        }
    }

    fn word(&mut self, allowed: impl Fn(char) -> bool) -> &'t str {
        let start = self.at;
        let len = self
            .rest()
            .find(|c: char| !allowed(c))
            .unwrap_or(self.rest().len());
        self.at += len;
        &self.text[start..self.at]
    }

    fn identifier(&mut self) -> Result<String, String> {
        let start = self.at;
        let word = self.word(|c| c.is_ascii_alphanumeric() || c == '_');
        if is_identifier(word) {
            Ok(word.to_owned())
        } else {
            self.at = start;
            Err(self.fail("expected an id such as `floor` or `e_nose`"))
        }
    }

    fn name(&mut self) -> Result<FaceName, String> {
        let feature = self.identifier()?;
        let key = if self.eat("[") {
            let start = self.at;
            let word = self.word(|c| c.is_ascii_alphanumeric() || c == '_');
            let key = if !word.is_empty() && word.chars().all(|c| c.is_ascii_digit()) {
                match word.parse() {
                    Ok(index) => Key::Index(index),
                    Err(_) => {
                        self.at = start;
                        return Err(self.fail("the copy index is too large"));
                    }
                }
            } else if is_identifier(word) {
                Key::Id(word.to_owned())
            } else {
                self.at = start;
                return Err(self.fail("expected a copy index or a point id"));
            };
            self.expect("]")?;
            Some(key)
        } else {
            None
        };
        let tail = if self.eat("/") {
            Tail::Copy(Box::new(self.name()?))
        } else if self.eat(".") {
            Tail::Role(self.role()?)
        } else {
            return Err(self.fail("expected `.` and a role, or `/` and a copied name"));
        };
        Ok(FaceName { feature, key, tail })
    }

    fn role(&mut self) -> Result<Role, String> {
        let start = self.at;
        let word = self.word(|c| c.is_ascii_lowercase());
        let role = match word {
            "start" => Role::Start,
            "end" => Role::End,
            "wall" => Role::Wall,
            "floor" => Role::Floor,
            "nut" => Role::Nut,
            "seat" => Role::Seat,
            "opening" => Role::Opening,
            "side" => {
                self.expect("[")?;
                let id = self.identifier()?;
                self.expect("]")?;
                Role::Side(id)
            }
            "face" if self.eat("[") => {
                let id = self.identifier()?;
                self.expect("]")?;
                Role::FaceOf(id)
            }
            "face" => Role::Face,
            "inner" => {
                self.expect("[")?;
                let name = self.name()?;
                self.expect("]")?;
                Role::Inner(Box::new(name))
            }
            _ => {
                self.at = start;
                return Err(self.fail(
                    "expected a role: start, end, side[..], face, face[..], inner[..], wall, floor, nut, seat or opening",
                ));
            }
        };
        Ok(role)
    }
}

impl fmt::Display for FaceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.feature)?;
        match &self.key {
            Some(Key::Index(i)) => write!(f, "[{i}]")?,
            Some(Key::Id(id)) => write!(f, "[{id}]")?,
            None => {}
        }
        match &self.tail {
            Tail::Copy(name) => write!(f, "/{name}"),
            Tail::Role(role) => match role {
                Role::Start => write!(f, ".start"),
                Role::End => write!(f, ".end"),
                Role::Side(id) => write!(f, ".side[{id}]"),
                Role::Face => write!(f, ".face"),
                Role::FaceOf(id) => write!(f, ".face[{id}]"),
                Role::Inner(name) => write!(f, ".inner[{name}]"),
                Role::Wall => write!(f, ".wall"),
                Role::Floor => write!(f, ".floor"),
                Role::Nut => write!(f, ".nut"),
                Role::Seat => write!(f, ".seat"),
                Role::Opening => write!(f, ".opening"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_appendix_examples_parse_and_print_back() {
        for text in [
            "floor.end",
            "floor.side[e_nose]",
            "servo_inserts[front].wall",
            "strap_holes[p_left].wall",
            "vents[2]/vent[a].wall",
            "axles[1]/axle_boss.side[c]",
            "rail_round.face[rail]",
            "rail_round.face",
            "body_shell.inner[floor.side[e1]]",
            "seats[b1].seat",
            "nuts[n].nut",
            "bore[x].floor",
            "plate.start",
        ] {
            let name = FaceName::parse(text).unwrap();
            assert_eq!(name.to_string(), text);
        }
        let name = FaceName::parse("vents[2]/vent[a].wall").unwrap();
        assert_eq!(name.feature, "vents");
        assert_eq!(name.key, Some(Key::Index(2)));
        let Tail::Copy(inner) = name.tail else {
            panic!("not a copy")
        };
        assert_eq!(inner.key, Some(Key::Id("a".into())));
        assert_eq!(inner.tail, Tail::Role(Role::Wall));
    }

    #[test]
    fn broken_names_say_where() {
        for (text, says) in [
            ("top", "expected `.` and a role"),
            ("floor.", "expected a role"),
            ("floor.top", "expected a role"),
            ("floor.side", "expected \"[\""),
            ("floor.side[]", "expected an id"),
            ("floor.side[a", "expected \"]\""),
            ("Floor.end", "expected an id"),
            ("floor[].end", "expected a copy index"),
            ("floor.end ", "goes on after its end"),
            ("floor[99999999999].end", "too large"),
            ("", "expected an id"),
        ] {
            let err = FaceName::parse(text).unwrap_err();
            assert!(err.contains(says), "{text:?}: {err}");
        }
    }

    #[test]
    fn identifiers_follow_the_schema() {
        assert!(is_identifier("e_nose2"));
        for bad in ["", "2e", "_e", "E", "e-nose", "é"] {
            assert!(!is_identifier(bad), "{bad:?}");
        }
    }
}
