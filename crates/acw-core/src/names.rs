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
    /// The face swept from a sketch's curve: an entity's id, or a shape's
    /// side as `<entity>.<side>`, such as `plate.south`.
    Side(String),
    Face,
    FaceOf(String),
    /// A face of an imported file, by its place in the file, from 1 on
    /// (F-700). The file never changes, so the number is a name.
    FaceNumber(u32),
    Inner(Box<FaceName>),
    Wall,
    Floor,
    Nut,
    Seat,
    /// A bearing seat's opening through its shoulder (F-503).
    Opening,
    /// The flat sides that close a hole on its side (F-505).
    Roof,
    /// The inner side of the layer that closes a hole over a counterbore
    /// (F-505).
    Bridge,
    /// The faces of a standard part (F-401). A pin names its sides
    /// `outer` and its tip `top`, an alignment pin and its hole their
    /// chamfer `chamfer`, and a dovetail's tail its top `top` (F-503). A
    /// split part's joint names its faces the same way (F-507), and a raised
    /// text its letters' sides `outer` and their tops `top` (ACW-99).
    Top,
    Bottom,
    Outer,
    Bore,
    Flats,
    Chamfer,
    Head,
    Under,
    Shank,
    Socket,
    /// The sides of a gear's teeth, every one of them, with the gaps between
    /// them (F-410). Its two faces are `start` and `end`, the hole for its
    /// shaft `bore`.
    Teeth,
    /// The flat in the bore of a gear whose shaft has one (F-410).
    Flat,
}

/// The roles a name writes as one word, without a key.
const WORDS: [Role; 21] = [
    Role::Start,
    Role::End,
    Role::Wall,
    Role::Floor,
    Role::Nut,
    Role::Seat,
    Role::Opening,
    Role::Roof,
    Role::Bridge,
    Role::Top,
    Role::Bottom,
    Role::Outer,
    Role::Bore,
    Role::Flats,
    Role::Chamfer,
    Role::Head,
    Role::Under,
    Role::Shank,
    Role::Socket,
    Role::Teeth,
    Role::Flat,
];

impl Role {
    /// The role as a name writes it, without its key.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::End => "end",
            Self::Side(_) => "side",
            Self::Face | Self::FaceOf(_) | Self::FaceNumber(_) => "face",
            Self::Inner(_) => "inner",
            Self::Wall => "wall",
            Self::Floor => "floor",
            Self::Nut => "nut",
            Self::Seat => "seat",
            Self::Opening => "opening",
            Self::Roof => "roof",
            Self::Bridge => "bridge",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Outer => "outer",
            Self::Bore => "bore",
            Self::Flats => "flats",
            Self::Chamfer => "chamfer",
            Self::Head => "head",
            Self::Under => "under",
            Self::Shank => "shank",
            Self::Socket => "socket",
            Self::Teeth => "teeth",
            Self::Flat => "flat",
        }
    }
}

/// Whether `text` matches `[a-z][a-z0-9_]*` (Appendix B, section 3).
pub fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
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

/// Whether Windows keeps `name` for a device, whatever its capitals.
pub(crate) fn is_device(name: &str) -> bool {
    WINDOWS_RESERVED
        .iter()
        .any(|device| device.eq_ignore_ascii_case(name))
}

/// Why `id` cannot name a part, or `None` when it can. A part id is also a
/// file name (D-02), so it is an identifier of at most [`MAX_PART_ID_LEN`]
/// characters and not a name Windows reserves.
pub fn part_id_problem(id: &str) -> Option<&'static str> {
    if !is_identifier(id) {
        Some("a part id is a lower-case letter, then a-z, 0-9 or _")
    } else if id.len() > MAX_PART_ID_LEN {
        Some("the part's file takes its id, which has at most 64 characters")
    } else if WINDOWS_RESERVED.contains(&id) {
        Some("the part's file takes its id, and Windows keeps this name for a device")
    } else {
        None
    }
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

    /// A whole number from 1 on, written the one way there is.
    fn number(&mut self) -> Result<u32, String> {
        let start = self.at;
        let word = self.word(|c| c.is_ascii_digit());
        match word.parse::<u32>() {
            Ok(number) if number > 0 && !word.starts_with('0') => Ok(number),
            _ => {
                self.at = start;
                Err(self.fail("expected a face's number, from 1 on"))
            }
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
            "side" => {
                self.expect("[")?;
                let mut curve = self.identifier()?;
                if self.eat(".") {
                    curve = format!("{curve}.{}", self.identifier()?);
                }
                self.expect("]")?;
                Role::Side(curve)
            }
            "face" if self.eat("[") => {
                let role = if self.rest().starts_with(|c: char| c.is_ascii_digit()) {
                    Role::FaceNumber(self.number()?)
                } else {
                    Role::FaceOf(self.identifier()?)
                };
                self.expect("]")?;
                role
            }
            "face" => Role::Face,
            "inner" => {
                self.expect("[")?;
                let name = self.name()?;
                self.expect("]")?;
                Role::Inner(Box::new(name))
            }
            word => match WORDS.iter().find(|role| role.word() == word) {
                Some(role) => role.clone(),
                None => {
                    self.at = start;
                    return Err(self.fail(
                        "expected a role: start, end, side[..], face, face[..], inner[..], wall, \
                         floor, nut, seat, opening, roof or bridge; top, outer, chamfer, under or \
                         bottom, as pins, dovetails, snap fits, split joints and raised text name \
                         them; or a standard part's top, bottom, outer, bore, flats, chamfer, head, \
                         under, shank or socket",
                    ));
                }
            },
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
            Tail::Role(role) => {
                write!(f, ".{}", role.word())?;
                match role {
                    Role::Side(id) | Role::FaceOf(id) => write!(f, "[{id}]"),
                    Role::FaceNumber(number) => write!(f, "[{number}]"),
                    Role::Inner(name) => write!(f, "[{name}]"),
                    _ => Ok(()),
                }
            }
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
            "floor.side[plate.south_east]",
            "body_shell.inner[floor.side[plate.south]]",
            "servo_inserts[front].wall",
            "strap_holes[p_left].wall",
            "vents[2]/vent[a].wall",
            "axles[1]/axle_boss.side[c]",
            "rail_round.face[rail]",
            "rail_round.face",
            "axle_hole[left].roof",
            "nuts[a].bridge",
            "bore.side[rim.left]",
            "body_shell.inner[floor.side[e1]]",
            "seats[b1].seat",
            "nuts[n].nut",
            "bore[x].floor",
            "plate.start",
            "screws[a].top",
            "screws[a].head",
            "screws[a].under",
            "screws[a].shank",
            "screws[a].bottom",
            "screws[a].socket",
            "row[1]/nuts[a].flats",
            "wheel[b].outer",
            "wheel[b].bore",
            "wheel[b].chamfer",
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
            ("floor.lid", "expected a role"),
            ("floor.side", "expected \"[\""),
            ("floor.side[]", "expected an id"),
            ("floor.side[a", "expected \"]\""),
            ("floor.side[a.]", "expected an id"),
            ("floor.side[a.b.c]", "expected \"]\""),
            ("rim.face[a.b]", "expected \"]\""),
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
