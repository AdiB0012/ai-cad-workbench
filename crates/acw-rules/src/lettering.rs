//! The app's lettering: text on a part, as outlines of lines and arcs
//! (ACW-99; Appendix B, 4.3).
//!
//! A text is cut into a face or raised on it. Which letters there are, how
//! they look and how far they stand apart come from here, so a project
//! rebuilds the same on every system, whatever fonts it has (AD-04, NF-09).
//! The core turns the outlines and lays them on the face; the geometry
//! worker gets them finished and knows no font.
//!
//! `data/lettering/letters.json` holds the letters of M PLUS Rounded 1c
//! Bold (SIL Open Font License 1.1), drawn as lines and arcs by
//! `tools/make_lettering.py`. A rounded font suits a round nozzle, and its
//! strokes are about as wide everywhere. Each letter comes with its thinnest
//! detail, a stroke or a hole such as that of an "e", which the check of the
//! text's size reads ([`crate::printability`]).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::error::Error;

/// The file, as it ships.
const TEXT: &str = include_str!("../data/lettering/letters.json");

/// The longest text one feature takes, in characters. A label, a number or
/// a name fits; every letter is a solid the kernel cuts, so a paragraph
/// would take its time.
pub const MAX_CHARS: usize = 60;

/// Whether a text is cut into its face or stands out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextStyle {
    /// Cut into the face.
    Engraved,
    /// Standing out of the face.
    Raised,
}

/// Which end of a text its point holds. Up and down it is always the middle
/// of a capital letter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

/// A point in the plane of a text, in mm.
pub type P = [f64; 2];

/// One curve of an outline, from where the last one stopped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    /// A straight line to a point.
    Line(P),
    /// An arc through the first point to the second.
    Arc(P, P),
}

impl Curve {
    fn end(self) -> P {
        match self {
            Self::Line(to) | Self::Arc(_, to) => to,
        }
    }

    fn moved(self, by: impl Fn(P) -> P) -> Self {
        match self {
            Self::Line(to) => Self::Line(by(to)),
            Self::Arc(through, to) => Self::Arc(by(through), by(to)),
        }
    }
}

/// A closed outline: its last curve ends where the first starts.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    pub from: P,
    pub curves: Vec<Curve>,
}

impl Outline {
    /// The outline with every point moved by `by`.
    pub fn moved(&self, by: impl Fn(P) -> P) -> Self {
        Self {
            from: by(self.from),
            curves: self.curves.iter().map(|c| c.moved(&by)).collect(),
        }
    }
}

/// One piece of a letter, such as the dot of an "i": its outline,
/// counter-clockwise, and the holes in it, clockwise.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub outline: Outline,
    pub holes: Vec<Outline>,
}

/// One letter of a text, where it stands. A space is none.
#[derive(Debug, Clone, PartialEq)]
pub struct Letter {
    pub char: char,
    pub pieces: Vec<Piece>,
}

/// A text laid out along its line, in mm. The point it is held by is
/// `[0, 0]`, the line runs along the first axis, and up is the second.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub letters: Vec<Letter>,
    /// From the left edge of its first letter to the right edge of its last.
    pub width_mm: f64,
    /// Its thinnest detail: the narrowest stroke or hole of its letters.
    pub detail_mm: f64,
}

/// A letter as the file holds it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Drawn {
    /// How far the next letter starts from this one.
    advance: f64,
    /// Left, bottom, right and top.
    #[serde(rename = "box")]
    extent: [f64; 4],
    /// Its thinnest detail.
    detail: f64,
    /// Each piece's outline, then its holes, in the words [`outline`] reads.
    pieces: Vec<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    source: String,
    /// The height of a capital letter, in the file's units.
    capital: f64,
    /// How far a space moves the next letter.
    space: f64,
    letters: BTreeMap<char, Drawn>,
}

/// A letter ready to be laid out, in the file's units.
#[derive(Debug)]
struct Glyph {
    advance: f64,
    left: f64,
    right: f64,
    detail: f64,
    pieces: Vec<Piece>,
}

/// The app's letters.
#[derive(Debug)]
pub struct Lettering {
    /// The font they come from, with its copyright and its licence.
    pub source: String,
    capital: f64,
    space: f64,
    glyphs: BTreeMap<char, Glyph>,
}

/// The lettering that ships with the app, read once. The file is part of
/// the app, and the tests read it, so an error here means a broken build.
pub fn builtin() -> Result<&'static Lettering, Error> {
    static LETTERING: OnceLock<Result<Lettering, Error>> = OnceLock::new();
    LETTERING
        .get_or_init(|| Lettering::parse(TEXT))
        .as_ref()
        .map_err(Clone::clone)
}

/// A space that moves the next letter: the usual one, and the one that
/// keeps two words on a line, which pasted text may hold.
fn is_space(char: char) -> bool {
    matches!(char, ' ' | '\u{a0}')
}

impl Lettering {
    fn parse(text: &str) -> Result<Self, Error> {
        let broken = |message: String| Error::Lettering { message };
        let file: File = serde_json::from_str(text)
            .map_err(|e| broken(format!("the letters do not parse: {e}")))?;
        let positive = |v: f64| v.is_finite() && v > 0.0;
        if !positive(file.capital) || !positive(file.space) {
            return Err(broken("a capital or a space has no size".into()));
        }
        let mut glyphs = BTreeMap::new();
        for (char, drawn) in file.letters {
            let bad = |what: &str| broken(format!("the letter {char:?} {what}"));
            let [left, bottom, right, top] = drawn.extent;
            if !positive(drawn.advance) || !positive(drawn.detail) {
                return Err(bad("has no width"));
            }
            if !(left < right && bottom < top) || drawn.pieces.is_empty() {
                return Err(bad("has nothing to draw"));
            }
            let mut pieces = Vec::with_capacity(drawn.pieces.len());
            for piece in &drawn.pieces {
                let mut loops = piece
                    .iter()
                    .map(|words| outline(words).ok_or_else(|| bad("has an outline that is none")));
                let outline = loops
                    .next()
                    .ok_or_else(|| bad("has a piece with no outline"))??;
                let holes = loops.collect::<Result<Vec<_>, _>>()?;
                pieces.push(Piece { outline, holes });
            }
            glyphs.insert(
                char,
                Glyph {
                    advance: drawn.advance,
                    left,
                    right,
                    detail: drawn.detail,
                    pieces,
                },
            );
        }
        Ok(Self {
            source: file.source,
            capital: file.capital,
            space: file.space,
            glyphs,
        })
    }

    /// Every character there is a letter for, a space not counted.
    pub fn chars(&self) -> impl Iterator<Item = char> {
        self.glyphs.keys().copied()
    }

    /// Whether `text` can be drawn: one line of up to [`MAX_CHARS`]
    /// characters the lettering has, one of them no space. The message says
    /// what is wrong and names the character. Nothing is left out or drawn
    /// as something else.
    pub fn check(&self, text: &str) -> Result<(), Error> {
        let refused = |message: String| Err(Error::Text { message });
        let count = text.chars().count();
        if count > MAX_CHARS {
            return refused(format!(
                "the text has {count} characters, and one text takes up to {MAX_CHARS}; put the \
                 rest in a second one"
            ));
        }
        for char in text.chars() {
            if matches!(char, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                return refused(
                    "a text is one line; put the next line in a text of its own".into(),
                );
            }
            if !is_space(char) && !self.glyphs.contains_key(&char) {
                return refused(format!(
                    "the lettering has no {char:?}; it has the Latin letters of Europe's \
                     languages, digits, the usual signs and the arrows \u{2190} \u{2191} \u{2192} \
                     \u{2193} and those between them"
                ));
            }
        }
        if text.chars().all(is_space) {
            return refused("the text is empty; it needs a letter, a digit or a sign".into());
        }
        Ok(())
    }

    /// `text` laid out with capitals `height_mm` high, held by its `align`
    /// end. Digits are as high as capitals; a letter such as "Ä" or "g"
    /// reaches past them.
    pub fn lay_out(&self, text: &str, height_mm: f64, align: TextAlign) -> Result<Layout, Error> {
        self.check(text)?;
        if !(height_mm.is_finite() && height_mm > 0.0) {
            return Err(Error::Text {
                message: format!("a text {height_mm} mm high cannot be drawn"),
            });
        }
        // Where each letter starts, and the edges of what is drawn: the room
        // a letter keeps on its sides is not part of the text's width.
        let mut placed = Vec::new();
        let (mut at, mut left, mut right) = (0.0_f64, f64::INFINITY, f64::NEG_INFINITY);
        for char in text.chars() {
            let Some(glyph) = self.glyphs.get(&char) else {
                at += self.space;
                continue;
            };
            left = left.min(at + glyph.left);
            right = right.max(at + glyph.right);
            placed.push((char, at, glyph));
            at += glyph.advance;
        }
        let held = match align {
            TextAlign::Left => left,
            TextAlign::Center => (left + right) / 2.0,
            TextAlign::Right => right,
        };
        let mm = |units: f64| units * height_mm / self.capital;
        let letters = placed
            .iter()
            .map(|&(char, at, glyph)| {
                let by = |[x, y]: P| [mm(at + x - held), mm(y - self.capital / 2.0)];
                Letter {
                    char,
                    pieces: glyph
                        .pieces
                        .iter()
                        .map(|piece| Piece {
                            outline: piece.outline.moved(by),
                            holes: piece.holes.iter().map(|hole| hole.moved(by)).collect(),
                        })
                        .collect(),
                }
            })
            .collect();
        let detail = placed.iter().map(|(_, _, glyph)| glyph.detail);
        Ok(Layout {
            letters,
            width_mm: mm(right - left),
            detail_mm: mm(detail.fold(f64::INFINITY, f64::min)),
        })
    }
}

/// An outline from its words: `M x y`, then `L x y` for a line and
/// `A mx my x y` for an arc through a point, in whole units and with no
/// space between the words. None when it does not read, or does not close.
fn outline(words: &str) -> Option<Outline> {
    let mut from = None;
    let mut curves = Vec::new();
    let mut rest = words;
    while !rest.is_empty() {
        let (kind, tail) = rest.split_at_checked(1)?;
        let until = tail.find(['M', 'L', 'A']).unwrap_or(tail.len());
        let numbers = tail[..until]
            .split_ascii_whitespace()
            .map(|n| n.parse::<i32>().ok().map(f64::from))
            .collect::<Option<Vec<_>>>()?;
        match (kind, numbers.as_slice()) {
            ("M", &[x, y]) if from.is_none() => from = Some([x, y]),
            ("L", &[x, y]) if from.is_some() => curves.push(Curve::Line([x, y])),
            ("A", &[mx, my, x, y]) if from.is_some() => {
                curves.push(Curve::Arc([mx, my], [x, y]));
            }
            _ => return None,
        }
        rest = &tail[until..];
    }
    let from = from?;
    let closed = curves.len() > 1 && curves.last()?.end() == from;
    closed.then_some(Outline { from, curves })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lettering() -> &'static Lettering {
        builtin().unwrap()
    }

    fn lay(text: &str, align: TextAlign) -> Layout {
        lettering().lay_out(text, 5.0, align).unwrap()
    }

    /// The ends of every curve of a layout.
    fn ends(layout: &Layout) -> Vec<P> {
        layout
            .letters
            .iter()
            .flat_map(|l| &l.pieces)
            .flat_map(|p| std::iter::once(&p.outline).chain(&p.holes))
            .flat_map(|o| o.curves.iter().map(|c| c.end()))
            .collect()
    }

    fn refused(text: &str) -> String {
        lettering().check(text).unwrap_err().to_string()
    }

    #[test]
    fn the_shipped_letters_read_and_name_their_font() {
        let lettering = lettering();
        assert!(lettering.source.contains("The Rounded M+ Project Authors"));
        assert!(lettering.source.contains("SIL Open Font License 1.1"));
        // Letters, digits, umlauts and the arrows for "front" and "up", as
        // the ticket asks, and the Romanian letters.
        for text in [
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
            "abcdefghijklmnopqrstuvwxyz",
            "0123456789 ÄÖÜäöüß",
            "←↑→↓↖↗↘↙↔↕ Ø⌀°±µ",
            "ăâîșț ĂÂÎȘȚ éèçñ",
            "M3 x 8 #2 (L) + R/F_1: 50% & \"A\"",
        ] {
            assert_eq!(lettering.check(text), Ok(()), "{text}");
        }
        assert!(lettering.chars().count() > 300);
    }

    /// Nothing is drawn as something else, and the message names what is
    /// missing.
    #[test]
    fn a_text_that_cannot_be_drawn_is_refused() {
        assert!(refused("").contains("the text is empty"));
        assert!(refused(" \u{a0} ").contains("the text is empty"));
        assert!(refused("FRONT\nLEFT").contains("a text is one line"));
        assert!(refused("a\tb").contains(r"no '\t'"));
        assert!(refused("前").contains("no '前'"));
        assert!(refused("ok 🏁").contains("no '🏁'"));
        let long = "x".repeat(MAX_CHARS);
        assert_eq!(lettering().check(&long), Ok(()));
        assert!(refused(&format!("{long}x")).contains("has 61 characters"));
        // Letters with their accents beside them count one by one.
        assert!(refused("a\u{308}").contains(r"no '\u{308}'"));
        for height in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let err = lettering().lay_out("L", height, TextAlign::Left);
            assert!(matches!(err, Err(Error::Text { .. })), "{height}");
        }
    }

    /// A capital is as high as the text, from half its height below the
    /// point to half above.
    #[test]
    fn a_capital_is_as_high_as_the_text() {
        let l = lay("L", TextAlign::Left);
        let ends = ends(&l);
        let low = ends.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let high = ends.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        assert_eq!((low, high), (-2.5, 2.5));
        assert!(l.width_mm > 2.5 && l.width_mm < 4.0, "{}", l.width_mm);
        // The stroke of a bold letter: about a sixth of its height.
        assert!((l.detail_mm - 0.79).abs() < 0.02, "{}", l.detail_mm);
    }

    #[test]
    fn a_text_is_held_by_the_end_it_names() {
        let edges = |align| {
            let layout = lay("L 2R", align);
            let xs: Vec<f64> = ends(&layout).iter().map(|p| p[0]).collect();
            let low = xs.iter().copied().fold(f64::INFINITY, f64::min);
            let high = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            (low, high, layout.width_mm)
        };
        // An arc bulges past its ends by less than a tenth here.
        let near = |a: f64, b: f64| (a - b).abs() < 0.1;
        let (low, high, width) = edges(TextAlign::Left);
        assert!(near(low, 0.0) && near(high, width), "{low} {high} {width}");
        let (low, high, width) = edges(TextAlign::Center);
        assert!(near(low, -width / 2.0) && near(high, width / 2.0));
        let (low, high, width) = edges(TextAlign::Right);
        assert!(near(low, -width) && near(high, 0.0));
        // Spaces round a text do not move it.
        assert_eq!(
            lay("  L ", TextAlign::Center).width_mm,
            lay("L", TextAlign::Center).width_mm
        );
        assert_eq!(
            ends(&lay("  L ", TextAlign::Right)),
            ends(&lay("L", TextAlign::Right))
        );
    }

    /// An accent reaches out of its letter on both sides, as in "ÎÎ". Two
    /// letters that met would be one solid with a wrong size, so each letter
    /// stays within its own room, whatever stands beside it, with the gap
    /// that all letters keep.
    #[test]
    fn no_two_letters_meet() {
        let lettering = lettering();
        for (char, glyph) in &lettering.glyphs {
            assert!(glyph.left >= 0.0, "{char:?} starts at {}", glyph.left);
            let gap = glyph.advance - glyph.right;
            assert!(
                gap >= 0.1 * lettering.capital,
                "{char:?} ends {gap} before the next"
            );
            // The box holds what is drawn, so the rooms are the outlines'.
            for piece in &glyph.pieces {
                for curve in &piece.outline.curves {
                    let [x, _] = curve.end();
                    assert!((glyph.left..=glyph.right).contains(&x), "{char:?} at {x}");
                }
            }
        }
    }

    /// The smallest hole or the thinnest stroke of any letter counts.
    #[test]
    fn the_thinnest_letter_gives_the_detail() {
        let detail = |text| lay(text, TextAlign::Center).detail_mm;
        assert!(detail("e") < detail("L"));
        assert_eq!(detail("Le"), detail("e"));
        // It grows with the text.
        let tall = lettering().lay_out("e", 10.0, TextAlign::Center).unwrap();
        assert!((tall.detail_mm - 2.0 * detail("e")).abs() < 1e-12);
    }

    #[test]
    fn an_outline_that_does_not_read_is_none() {
        assert!(outline("M0 0L10 0A12 5 10 10L0 0").is_some());
        for bad in [
            "",
            "M0 0",
            "M0 0L10 0L10 10",
            "L10 0L0 0",
            "M0 0L10L0 0",
            "M0 0L10 0M1 1L0 0",
            "M0 0Q1 1 2 2L0 0",
            "M0 0L1.5 0L0 0",
            "é0 0",
        ] {
            assert_eq!(outline(bad), None, "{bad}");
        }
    }
}
